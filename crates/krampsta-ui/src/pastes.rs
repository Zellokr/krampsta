//! Long pastes in the composer: a log or a file pasted whole folds into a chip ("Pasted text ·
//! 240 lines") instead of filling the field, as gentle-shell does. Pressing the chip unfolds
//! the text into the field; its × drops it. On send, each folded paste follows the typed text,
//! after a blank line.
//!
//! A text file attached by its path (dropped, or picked with the composer's +) is a chip too,
//! named after the file ("notes.txt · 40 lines"): it goes as its path and its contents in a
//! fenced block, so the agent reads a file its tools can't reach (`attach.rs`).

use krampsta_core::SessionId;
use rune::TextEdit;

use crate::state::KrampstaApp;

/// A paste this many lines long or longer folds.
pub const FOLD_LINES: usize = 15;
/// A paste this many characters long or longer folds, however few its lines.
pub const FOLD_CHARS: usize = 1500;

/// A chip in the composer: what it sends, and the file it came from, if one did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paste {
    pub text: String,
    /// The file's name, for the chip.
    pub file: Option<String>,
}

/// Whether pasting `text` folds it into a chip.
pub fn folds(text: &str) -> bool {
    text.lines().count() >= FOLD_LINES || text.chars().count() >= FOLD_CHARS
}

/// What a chip says about its paste.
pub fn label(paste: &Paste) -> String {
    let what = paste.file.as_deref().unwrap_or("Pasted text");
    match paste.text.lines().count() {
        1 => format!("{what} · {} characters", paste.text.chars().count()),
        lines => format!("{what} · {lines} lines"),
    }
}

impl KrampstaApp {
    /// Folds `text`, pasted into `session`'s composer, into a chip.
    pub(crate) fn fold_paste(&mut self, session: SessionId, text: &str) {
        self.view_mut(session).pasted.push(Paste { text: text.to_owned(), file: None });
        self.notice = None;
    }

    /// `session`'s folded pastes, in the order they came.
    pub fn pasted(&self, session: SessionId) -> &[Paste] {
        self.views.get(&session).map_or(&[], |v| &v.pasted)
    }

    /// Puts a folded paste's text into the field, after what is typed there.
    pub fn unfold_paste(&mut self, session: SessionId, index: usize) {
        let view = self.view_mut(session);
        if index >= view.pasted.len() {
            return;
        }
        let pasted = view.pasted.remove(index).text;
        let typed = view.draft.text.trim_end();
        let joined = if typed.is_empty() { pasted } else { format!("{typed}\n{pasted}") };
        view.draft = TextEdit::new(&joined);
        self.focus_composer(session);
    }

    /// Drops a folded paste (its × button).
    pub fn remove_paste(&mut self, session: SessionId, index: usize) {
        let view = self.view_mut(session);
        if index < view.pasted.len() {
            view.pasted.remove(index);
        }
        self.focus_composer(session);
    }

    /// The message `session`'s composer sends: its text, then each folded paste.
    pub(crate) fn draft_message(&self, session: SessionId) -> String {
        let typed = self.draft_of(session).text.trim_end();
        let pasted = self.pasted(session);
        let mut out = String::with_capacity(typed.len() + pasted.iter().map(|p| p.text.len() + 2).sum::<usize>());
        out.push_str(typed);
        for paste in pasted {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(paste.text.trim_end());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{FOLD_CHARS, FOLD_LINES, Paste, folds, label};

    #[test]
    fn long_pastes_fold_and_short_ones_do_not() {
        assert!(!folds("cargo test\nexit code 101"));
        assert!(folds(&"a line\n".repeat(FOLD_LINES)));
        assert!(folds(&"x".repeat(FOLD_CHARS)));
    }

    #[test]
    fn a_chip_says_how_long_its_paste_is_and_names_its_file() {
        let pasted = |text: String| Paste { text, file: None };
        assert_eq!(label(&pasted("a line\n".repeat(240))), "Pasted text · 240 lines");
        assert_eq!(label(&pasted("x".repeat(2000))), "Pasted text · 2000 characters");
        let file = Paste { text: "a\nb\n".into(), file: Some("notes.txt".into()) };
        assert_eq!(label(&file), "notes.txt · 2 lines");
    }
}
