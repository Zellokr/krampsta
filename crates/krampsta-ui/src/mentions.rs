//! Mentioning a project file by typing `@` in the composer: the word being typed after an `@`
//! filters the project's files (the list the Files view shows, `files.rs`), a list over the
//! composer offers the best matches, and picking one (Enter, Tab or a click) puts its path in
//! place of the `@word`, as dropping the file or opening it in the Files view does. ↑/↓ move
//! through the list and Escape closes it for that `@`.
//!
//! The matches are worked out when the draft changes (and when the file list lands), never in
//! `view`.

use krampsta_core::SessionId;
use rune::{Key, KeyEvent};

use crate::files::Listing;
use crate::state::KrampstaApp;

/// How many matches the list shows.
pub const SHOWN: usize = 8;

/// The `@word` being typed in a session's composer and what it matches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mention {
    /// Where its `@` is in the draft (a byte offset).
    pub at: usize,
    /// What follows the `@`, up to the caret.
    pub query: String,
    /// The best matching paths, best first (empty while the file list is read).
    pub matches: Vec<String>,
    /// The match Enter would pick.
    pub active: usize,
}

/// The `@word` that ends at `caret` in `text`: where its `@` is and what follows it. The `@`
/// starts the text or follows a space, so an e-mail address isn't one.
pub fn token(text: &str, caret: usize) -> Option<(usize, &str)> {
    let before = text.get(..caret)?;
    let start = before.char_indices().rev().find(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8());
    let word = &before[start..];
    let query = word.strip_prefix('@')?;
    Some((start, query))
}

/// How well `path` matches `query` (lower case): lower is better, `None` is no match. The file's
/// name starting with it first, then its name holding it, its path holding it, and last its
/// letters appearing in the path in order (`smain` finds `src/main.rs`).
fn score(path: &str, query: &str) -> Option<u8> {
    if query.is_empty() {
        return Some(0);
    }
    let path = path.to_lowercase();
    let name = path.rsplit('/').next().unwrap_or(&path);
    if name.starts_with(query) {
        Some(0)
    } else if name.contains(query) {
        Some(1)
    } else if path.contains(query) {
        Some(2)
    } else {
        let mut letters = path.chars();
        query.chars().all(|q| letters.any(|c| c == q)).then_some(3)
    }
}

/// The [`SHOWN`] paths that match `query` best; at equal score, the shorter path, then by name.
/// Matches by letters in order only count when no path holds the text itself.
pub fn rank(paths: &[String], query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    let mut found: Vec<(u8, &String)> = paths.iter().filter_map(|p| score(p, &query).map(|s| (s, p))).collect();
    // Letters in order are a last resort: beside a real match they only crowd the list.
    if found.iter().any(|(s, _)| *s < 3) {
        found.retain(|(s, _)| *s < 3);
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())).then(a.1.cmp(b.1)));
    found.into_iter().take(SHOWN).map(|(_, p)| p.clone()).collect()
}

impl KrampstaApp {
    /// The `@word` open in `session`'s composer, if its list shows.
    pub fn mention(&self, session: SessionId) -> Option<&Mention> {
        self.views.get(&session)?.mention.as_ref()
    }

    /// Whether `session` works in the open workspace, whose files the list knows.
    fn mentions_files(&self, session: SessionId) -> bool {
        let root = self.session(session).and_then(|x| x.project.as_deref());
        root.is_some() && root == self.project.as_ref().map(|p| p.root.as_path())
    }

    /// The draft changed (or the file list did): works out the `@word` at the caret and its
    /// matches, asking for the file list if nobody has yet.
    pub(crate) fn update_mention(&mut self, session: SessionId) {
        let found = self.views.get(&session).and_then(|view| {
            let (start, end) = view.draft.range();
            let (at, query) = (start == end).then(|| token(&view.draft.text, end)).flatten()?;
            (view.mention_closed != Some(at)).then(|| (at, query.to_owned()))
        });
        let Some((at, query)) = found.filter(|_| self.mentions_files(session)) else {
            if let Some(view) = self.views.get_mut(&session) {
                view.mention = None;
            }
            return;
        };
        if self.files.listing == Listing::Stale {
            self.refresh_files();
        }
        let matches = if self.files.listing == Listing::Ready { rank(&self.files.paths, &query) } else { Vec::new() };
        let view = self.view_mut(session);
        let active = match &view.mention {
            Some(m) if m.at == at && m.query == query => m.active.min(matches.len().saturating_sub(1)),
            _ => 0,
        };
        view.mention = Some(Mention { at, query, matches, active });
    }

    /// The file list landed: the open lists show its matches.
    pub(crate) fn refresh_mentions(&mut self) {
        let open: Vec<SessionId> = self.views.iter().filter(|(_, v)| v.mention.is_some()).map(|(id, _)| *id).collect();
        for session in open {
            self.update_mention(session);
        }
    }

    /// ↑/↓, Enter, Tab and Escape while the list shows. True if the key was the list's.
    pub(crate) fn mention_key(&mut self, session: SessionId, ev: &KeyEvent) -> bool {
        let m = ev.mods;
        if m.shift || m.cmd || m.alt || m.ctrl || m.logo {
            return false;
        }
        let Some(mention) = self.views.get_mut(&session).and_then(|v| v.mention.as_mut()) else { return false };
        let count = mention.matches.len();
        match ev.key {
            Key::Up | Key::Down if count > 0 => {
                mention.active =
                    if ev.key == Key::Up { (mention.active + count - 1) % count } else { (mention.active + 1) % count };
                true
            }
            Key::Enter | Key::Tab if count > 0 => {
                let active = mention.active;
                self.pick_mention(session, active);
                true
            }
            Key::Escape => {
                let view = self.view_mut(session);
                view.mention_closed = view.mention.take().map(|m| m.at);
                true
            }
            _ => false,
        }
    }

    /// Puts the `index`th match's path in place of the `@word`, followed by a space.
    pub fn pick_mention(&mut self, session: SessionId, index: usize) {
        let Some(view) = self.views.get_mut(&session) else { return };
        let Some(mention) = view.mention.take() else { return };
        let Some(path) = mention.matches.get(index) else { return };
        let (_, caret) = view.draft.range();
        view.draft.set_selection(mention.at, caret);
        view.draft.insert(path);
        view.draft.insert(" ");
        self.focus_composer(session);
    }
}

/// The `mention` scene: the example project's files listed and `@net` typed in a new
/// session's composer, its list open on the second match.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::files::scene(s);
    let id = s.new_session();
    let text = "Explain the retry in @net";
    s.set_draft(text);
    s.draft_mut().set_caret(text.len());
    s.focus_composer(id);
    s.update_mention(id);
    if let Some(mention) = s.view_mut(id).mention.as_mut() {
        mention.active = 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: &[&str]) -> Vec<String> {
        list.iter().map(|p| (*p).to_owned()).collect()
    }

    #[test]
    fn the_word_at_the_caret_is_a_mention_only_when_it_starts_with_an_at() {
        assert_eq!(token("@", 1), Some((0, "")));
        assert_eq!(token("look at @src/ma", 15), Some((8, "src/ma")));
        assert_eq!(token("look at @src/ma", 12), Some((8, "src")));
        assert_eq!(token("mail me@home.org", 16), None, "an e-mail address isn't a mention");
        assert_eq!(token("@main and more", 14), None);
        assert_eq!(token("año\n@ñu", 9), Some((5, "ñu")));
    }

    #[test]
    fn matches_rank_the_name_first_then_the_path_then_letters_in_order() {
        let files =
            paths(&["docs/main-loop.md", "src/main.rs", "src/domain.rs", "tests/remain/x.rs", "src/net/mod.rs"]);
        assert_eq!(rank(&files, "MAIN"), ["src/main.rs", "docs/main-loop.md", "src/domain.rs", "tests/remain/x.rs"]);
        assert_eq!(rank(&files, "snm")[0], "src/net/mod.rs", "letters in order");
        assert_eq!(rank(&files, "net"), ["src/net/mod.rs"], "letters in order only without a better match");
        assert!(rank(&files, "zzz").is_empty());
        let many: Vec<String> = (0..20).map(|i| format!("f{i}.rs")).collect();
        assert_eq!(rank(&many, "").len(), SHOWN);
    }
}
