//! Long messages of the user's, folded in the transcript: past [`FOLD_LINES`] lines or
//! [`FOLD_CHARS`] characters the bubble shows its first [`SHOWN_LINES`] lines (at most
//! [`SHOWN_CHARS`]) and a button that unfolds the rest ("N more lines"), as gentle-shell does.
//! Which ones are open is kept per session (`SessionView::unfolded`) until the window closes.

use krampsta_core::{MessageId, SessionId};

use crate::state::KrampstaApp;

/// A message longer than this, in lines…
pub const FOLD_LINES: usize = 12;
/// …or in characters, folds.
pub const FOLD_CHARS: usize = 1_500;
/// How much of a folded message shows.
pub const SHOWN_LINES: usize = 8;
pub const SHOWN_CHARS: usize = 800;

/// Where a folded message is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fold {
    /// The byte the shown text ends at.
    pub end: usize,
    /// The lines the fold hides (0: only the end of a long line).
    pub hidden_lines: usize,
}

impl Fold {
    /// The button's words while folded.
    pub fn label(self) -> String {
        match self.hidden_lines {
            0 => "Show more".to_owned(),
            1 => "1 more line".to_owned(),
            n => format!("{n} more lines"),
        }
    }
}

/// Where `text` folds, or `None` if it is short enough to show whole. Scans it once, without
/// allocating: it runs in the view.
pub fn fold(text: &str) -> Option<Fold> {
    let mut lines = 0usize;
    let mut chars = 0usize;
    let mut end_lines = None;
    let mut end_chars = None;
    for (at, c) in text.char_indices() {
        if chars == SHOWN_CHARS && end_chars.is_none() {
            end_chars = Some(at);
        }
        chars += 1;
        if c == '\n' {
            lines += 1;
            if lines == SHOWN_LINES {
                end_lines = Some(at);
            }
        }
    }
    let total_lines = lines + usize::from(!text.ends_with('\n') && !text.is_empty());
    if total_lines <= FOLD_LINES && chars <= FOLD_CHARS {
        return None;
    }
    let end = match (end_lines, end_chars) {
        (Some(l), Some(c)) => l.min(c),
        (l, c) => l.or(c).unwrap_or(text.len()),
    };
    let end = text[..end].trim_end().len();
    let shown_lines = text[..end].lines().count();
    Some(Fold { end, hidden_lines: total_lines.saturating_sub(shown_lines) })
}

impl KrampstaApp {
    /// Whether the user unfolded message `id` of `session`.
    pub fn is_unfolded(&self, session: SessionId, id: MessageId) -> bool {
        self.views.get(&session).is_some_and(|v| v.unfolded.contains(&id))
    }

    /// Unfolds message `id` of `session`, or folds it again.
    pub fn toggle_fold(&mut self, session: SessionId, id: MessageId) {
        let unfolded = &mut self.view_mut(session).unfolded;
        if !unfolded.remove(&id) {
            unfolded.insert(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_messages_show_whole_and_long_ones_fold_after_their_first_lines() {
        assert_eq!(fold("one line"), None);
        let twelve = "line\n".repeat(FOLD_LINES);
        assert_eq!(fold(&twelve), None, "{FOLD_LINES} lines still show whole");

        let thirty = (1..=30).map(|n| format!("line {n}")).collect::<Vec<_>>().join("\n");
        let f = fold(&thirty).unwrap();
        assert!(thirty[..f.end].ends_with("line 8"), "{:?}", &thirty[..f.end]);
        assert_eq!(f.hidden_lines, 22);
        assert_eq!(f.label(), "22 more lines");
    }

    #[test]
    fn one_long_line_folds_by_characters() {
        let long = "ñ".repeat(FOLD_CHARS + 1);
        let f = fold(&long).unwrap();
        assert_eq!(long[..f.end].chars().count(), SHOWN_CHARS);
        assert_eq!((f.hidden_lines, f.label().as_str()), (0, "Show more"));
    }
}
