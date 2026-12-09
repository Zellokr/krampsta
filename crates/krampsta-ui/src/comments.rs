//! Comments on the changes under review: the "+" by a line of the diff (or a selection of lines)
//! opens a box under them; a saved comment stays there, and "Send to agent" sends them all, with
//! the lines they're about, as one message to the session that proposed the first one (into its
//! queue while it runs). They live with the review (`Changes::comments`), so each workspace keeps
//! its own, and leave with their file: one accepted or rejected, or changed so the lines are gone.

use krampsta_core::SessionId;
use rune::{TextEdit, Tx};
use rune_kit::diff::{Annotation, LineRange, LineRef, Side};

use crate::state::{KrampstaApp, Source};

/// A comment on lines of a proposed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comment {
    pub path: String,
    pub start: LineRef,
    pub end: LineRef,
    /// The lines it is about, as they read when it was written.
    pub quote: String,
    pub text: String,
}

/// The box being written: on which lines, and its text.
#[derive(Clone, Debug)]
pub struct Draft {
    pub path: String,
    pub start: LineRef,
    pub end: LineRef,
    pub quote: String,
    pub text: TextEdit,
}

#[derive(Clone, Debug, Default)]
pub struct Comments {
    pub saved: Vec<Comment>,
    pub draft: Option<Draft>,
}

/// The id of a saved comment's annotation, and of the box being written.
pub(crate) fn comment_id(index: usize) -> String {
    format!("comment-{index}")
}
pub(crate) const DRAFT_ID: &str = "comment-draft";

/// What an annotation's id names, if it's a comment's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CommentNote {
    Saved(usize),
    Draft,
}

pub(crate) fn parse_comment_id(id: &str) -> Option<CommentNote> {
    if id == DRAFT_ID {
        return Some(CommentNote::Draft);
    }
    id.strip_prefix("comment-")?.parse().ok().map(CommentNote::Saved)
}

/// "line 12" or "lines 12–14", on the side the lines are on ("old" for removed ones).
fn where_(start: LineRef, end: LineRef) -> String {
    let side = |s: Side| if s == Side::Old { " (before the change)" } else { "" };
    let (a, b) = if start.line <= end.line { (start, end) } else { (end, start) };
    if a == b {
        format!("line {}{}", a.line, side(a.side))
    } else if a.side == b.side {
        format!("lines {}–{}{}", a.line, b.line, side(a.side))
    } else {
        format!("lines {}–{}", a.line, b.line)
    }
}

/// The message the comments make, for the agent.
pub(crate) fn message(comments: &[Comment]) -> String {
    let mut out = String::from("Review comments on the changes you proposed:\n");
    for c in comments {
        out.push_str(&format!("\n{}, {}:\n", c.path, where_(c.start, c.end)));
        if !c.quote.is_empty() {
            out.push_str("```\n");
            out.push_str(&c.quote);
            if !c.quote.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("```\n");
        }
        out.push_str(c.text.trim());
        out.push('\n');
    }
    out.push_str("\nPlease address them and propose the changes again.");
    out
}

impl KrampstaApp {
    /// The "+" by `lines`: opens a box under them, in place of one being written.
    pub fn start_comment(&mut self, lines: LineRange) {
        let Some(path) = self.diff.files().get(lines.file).and_then(|f| f.new_path.clone().or(f.old_path.clone()))
        else {
            return;
        };
        let quote = self.quote(lines.file, lines.start, lines.end);
        let mut text = TextEdit::new("");
        text.focused = true;
        self.review.comments.draft = Some(Draft { path, start: lines.start, end: lines.end, quote, text });
        self.diff.set_selection(None);
        self.refresh_diff();
    }

    /// The text of the lines from `start` to `end` (on one side, or both when they cross).
    fn quote(&self, file: usize, start: LineRef, end: LineRef) -> String {
        let (a, b) = if start.line <= end.line { (start, end) } else { (end, start) };
        let mut out = String::new();
        // Across sides only the ends are sure to exist; between, each side's own lines.
        let sides: &[Side] = if a.side == b.side { std::slice::from_ref(&a.side) } else { &[Side::Old, Side::New] };
        for &side in sides {
            for line in a.line..=b.line {
                if let Some(text) = self.diff.line_text(file, LineRef::new(side, line)) {
                    out.push_str(if side == Side::Old && a.side != b.side { "- " } else { "" });
                    out.push_str(text.trim_end_matches(['\n', '\r']));
                    out.push('\n');
                }
            }
        }
        out
    }

    /// The box being written, for it to edit.
    pub fn comment_draft(&mut self) -> &mut TextEdit {
        // Only ever edited while it is open; an empty one stands in otherwise (and is dropped on
        // the next refresh: it names no file).
        let blank = || Draft {
            path: String::new(),
            start: LineRef::new(Side::New, 0),
            end: LineRef::new(Side::New, 0),
            quote: String::new(),
            text: TextEdit::new(""),
        };
        &mut self.review.comments.draft.get_or_insert_with(blank).text
    }

    /// Saves the box being written (an empty one just closes).
    pub fn save_comment(&mut self) {
        let Some(draft) = self.review.comments.draft.take() else { return };
        let text = draft.text.text.trim().to_owned();
        if !text.is_empty() && !draft.path.is_empty() {
            let Draft { path, start, end, quote, .. } = draft;
            self.review.comments.saved.push(Comment { path, start, end, quote, text });
        }
        self.refresh_diff();
    }

    pub fn cancel_comment(&mut self) {
        self.review.comments.draft = None;
        self.refresh_diff();
    }

    pub fn delete_comment(&mut self, index: usize) {
        if index < self.review.comments.saved.len() {
            self.review.comments.saved.remove(index);
            self.refresh_diff();
        }
    }

    /// Who the comments go to: the session that proposed the first commented file, else the
    /// one selected.
    pub(crate) fn comments_target(&self) -> Option<SessionId> {
        let first = self.review.comments.saved.first()?;
        let file = self.review.proposals().iter().position(|c| c.path == first.path);
        file.and_then(|f| self.review.proposer(f)).or_else(|| self.current().map(|s| s.id))
    }

    /// Sends the saved comments to the agent, as one message: now, or after the run going on.
    pub fn send_comments(&mut self, tx: &mut Tx) {
        let Some(session) = self.comments_target() else { return };
        let text = message(&self.review.comments.saved);
        let running = self.session(session).is_some_and(|s| s.status.is_running());
        if running {
            self.view_mut(session).queued.push(text);
        } else if let Err(e) = self.start_run(session, &text, Source::Queue) {
            self.notice = Some(e.to_string());
            return;
        }
        self.review.comments.saved.clear();
        self.review.comments.draft = None;
        self.refresh_diff();
        self.focus_session(session);
        tx.scroll_into_view(crate::keys::composer_field(session));
    }

    /// Drops the comments whose lines left the review (their file accepted, rejected or changed),
    /// and gives back where each one still left shows: its annotation.
    pub(crate) fn comment_notes(&mut self) -> Vec<Annotation> {
        let files = self.diff.files();
        let index =
            |path: &str| files.iter().position(|f| f.new_path.as_deref().or(f.old_path.as_deref()) == Some(path));
        let shows = |path: &str, at: LineRef| index(path).filter(|&f| self.diff.line_text(f, at).is_some());
        let comments = &mut self.review.comments;
        comments.saved.retain(|c| shows(&c.path, c.end).is_some());
        if comments.draft.as_ref().is_some_and(|d| shows(&d.path, d.end).is_none()) {
            comments.draft = None;
        }
        let mut notes: Vec<Annotation> = comments
            .saved
            .iter()
            .enumerate()
            .filter_map(|(i, c)| Some(Annotation::new(index(&c.path)?, c.end, comment_id(i))))
            .collect();
        if let Some(d) = &comments.draft
            && let Some(f) = index(&d.path)
        {
            notes.push(Annotation::new(f, d.end, DRAFT_ID));
        }
        notes
    }
}

/// The `review-comments` scene: one comment saved on the proposed backoff and another being written.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::touched::scene(s);
    let Some(file) = s.diff.file_index("src/net/backoff.rs") else { return };
    s.start_comment(LineRange::line(file, LineRef::new(Side::New, 13)));
    *s.comment_draft() = TextEdit::new("Make the jitter a setting instead of a constant: 0.2 is a guess.");
    s.save_comment();
    s.start_comment(LineRange::line(file, LineRef::new(Side::New, 8)));
    *s.comment_draft() = TextEdit::new("Why f32? The rest of the struct counts in Duration.");
    s.comment_draft().focused = true;
    if let Some(x) = s.current().map(|x| x.id) {
        s.view_mut(x).touched.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(line: u32) -> LineRef {
        LineRef::new(Side::New, line)
    }

    #[test]
    fn ids_round_trip() {
        assert_eq!(parse_comment_id(&comment_id(4)), Some(CommentNote::Saved(4)));
        assert_eq!(parse_comment_id(DRAFT_ID), Some(CommentNote::Draft));
        assert_eq!(parse_comment_id("block-1-2"), None);
    }

    #[test]
    fn the_message_quotes_the_lines_and_says_where() {
        let comments = [
            Comment {
                path: "a.rs".into(),
                start: at(3),
                end: at(3),
                quote: "let x = 1;\n".into(),
                text: " Why 1? ".into(),
            },
            Comment {
                path: "b.rs".into(),
                start: LineRef::new(Side::Old, 9),
                end: LineRef::new(Side::Old, 7),
                quote: String::new(),
                text: "Keep these.".into(),
            },
        ];
        let text = message(&comments);
        assert!(text.contains("a.rs, line 3:\n```\nlet x = 1;\n```\nWhy 1?\n"), "{text}");
        assert!(text.contains("b.rs, lines 7–9 (before the change):\nKeep these.\n"), "{text}");
    }
}
