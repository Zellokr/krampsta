//! Earlier prompts back in the composer with ↑, as a shell gives back its commands.
//!
//! ↑ in an empty composer puts back the session's last prompt; again, the one before, and so on.
//! ↓ goes the other way, and past the newest empties the composer again. The arrows only browse
//! while the composer holds the prompt they put there: once it is edited it is a draft like any
//! other, and the arrows move the caret. A prompt of several lines first takes the caret to its
//! first (↑) or last (↓) line.

use krampsta_core::{MessageRole, SessionId};
use rune::{Key, KeyEvent};

use crate::KrampstaApp;

impl KrampstaApp {
    /// `composer_key`: ↑ or ↓ in `session`'s composer. True when it changed the draft.
    pub(crate) fn recall_key(&mut self, session: SessionId, ev: &KeyEvent) -> bool {
        let m = ev.mods;
        let up = match ev.key {
            Key::Up => true,
            Key::Down => false,
            _ => return false,
        };
        // An open picker or palette has its own use for the arrows.
        if m.shift || m.cmd || m.alt || m.ctrl || m.logo || self.engine.open.is_some() || self.palette.open {
            return false;
        }
        let Some(prompts) = self.sessions.iter().find(|s| s.id == session).map(|s| prompts(&s.messages)) else {
            return false;
        };
        let Some(view) = self.views.get_mut(&session) else { return false };
        let draft = &view.draft;
        // How far back the composer is: 0 when it holds a draft of its own.
        let back = match view.recall {
            Some(back) if prompts.len() >= back && prompts[prompts.len() - back] == draft.text => back,
            _ if draft.text.is_empty() => 0,
            _ => {
                view.recall = None;
                return false;
            }
        };
        let (caret, _) = draft.range();
        let line = draft.line_of_byte(caret);
        let at_edge = if up { line == 0 } else { line == draft.line_of_byte(draft.text.len()) };
        if !at_edge {
            return false;
        }
        let next = if up { back + 1 } else { back.saturating_sub(1) };
        if next == back || next > prompts.len() {
            // Nothing older (or newer): the arrow does nothing, rather than move the caret.
            return back > 0 || (up && draft.text.is_empty());
        }
        let text = if next == 0 { "" } else { prompts[prompts.len() - next] };
        view.draft.replace_text_recorded(text.to_owned());
        view.recall = (next > 0).then_some(next);
        true
    }
}

/// The prompts the user sent in a session, oldest first, each once in a row.
fn prompts(messages: &[krampsta_core::Message]) -> Vec<&str> {
    let mut prompts: Vec<&str> = Vec::new();
    for m in messages.iter().filter(|m| m.role == MessageRole::User && !m.content.trim().is_empty()) {
        if prompts.last() != Some(&m.content.as_str()) {
            prompts.push(&m.content);
        }
    }
    prompts
}

#[cfg(test)]
mod tests {
    use krampsta_core::{Message, MessageId};

    use super::*;

    #[test]
    fn prompts_skip_replies_blanks_and_repeats() {
        let messages = [
            Message::user(MessageId(1), "build it"),
            Message::new(MessageId(2), MessageRole::Assistant, "done"),
            Message::user(MessageId(3), "build it"),
            Message::user(MessageId(4), "  "),
            Message::user(MessageId(5), "test it"),
        ];
        assert_eq!(prompts(&messages), ["build it", "test it"]);
    }
}
