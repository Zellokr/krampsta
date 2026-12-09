//! Long pastes in the composer: a log or a file pasted whole folds into a chip ("Pasted text ·
//! 240 lines") instead of filling the field, as gentle-shell does. Pressing the chip unfolds
//! the text into the field; its × drops it. On send, each folded paste follows the typed text,
//! after a blank line.

use krampsta_core::SessionId;
use rune::TextEdit;

use crate::state::KrampstaApp;

/// A paste this many lines long or longer folds.
pub const FOLD_LINES: usize = 15;
/// A paste this many characters long or longer folds, however few its lines.
pub const FOLD_CHARS: usize = 1500;

/// Whether pasting `text` folds it into a chip.
pub fn folds(text: &str) -> bool {
    text.lines().count() >= FOLD_LINES || text.chars().count() >= FOLD_CHARS
}

/// What a chip says about its paste.
pub fn label(text: &str) -> String {
    match text.lines().count() {
        1 => format!("Pasted text · {} characters", text.chars().count()),
        lines => format!("Pasted text · {lines} lines"),
    }
}

impl KrampstaApp {
    /// Folds `text`, pasted into `session`'s composer, into a chip.
    pub(crate) fn fold_paste(&mut self, session: SessionId, text: &str) {
        self.view_mut(session).pasted.push(text.to_owned());
        self.notice = None;
    }

    /// `session`'s folded pastes, in the order they came.
    pub fn pasted(&self, session: SessionId) -> &[String] {
        self.views.get(&session).map_or(&[], |v| &v.pasted)
    }

    /// Puts a folded paste's text into the field, after what is typed there.
    pub fn unfold_paste(&mut self, session: SessionId, index: usize) {
        let view = self.view_mut(session);
        if index >= view.pasted.len() {
            return;
        }
        let pasted = view.pasted.remove(index);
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
        let mut out = String::with_capacity(typed.len() + pasted.iter().map(|p| p.len() + 2).sum::<usize>());
        out.push_str(typed);
        for paste in pasted {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(paste.trim_end());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{FOLD_CHARS, FOLD_LINES, folds, label};

    #[test]
    fn long_pastes_fold_and_short_ones_do_not() {
        assert!(!folds("cargo test\nexit code 101"));
        assert!(folds(&"a line\n".repeat(FOLD_LINES)));
        assert!(folds(&"x".repeat(FOLD_CHARS)));
    }

    #[test]
    fn a_chip_says_how_long_its_paste_is() {
        assert_eq!(label(&"a line\n".repeat(240)), "Pasted text · 240 lines");
        assert_eq!(label(&"x".repeat(2000)), "Pasted text · 2000 characters");
    }
}
