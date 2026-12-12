//! Forking a session (`Session::fork`): "Fork from here" in the menu of one of the user's
//! messages opens a new session with the conversation before it and that message in its
//! composer, to send it another way; `/fork` copies the whole conversation. The original and
//! the files stay as they are.

use krampsta_core::{MessageId, SessionId};
use rune::TextEdit;

use crate::state::KrampstaApp;

impl KrampstaApp {
    /// Opens a fork of `session` before the user message `turn`, or of all of it with `None`;
    /// `draft` goes in its composer when forked whole.
    pub fn fork_session(&mut self, session: SessionId, turn: Option<MessageId>, draft: &str) {
        let text = if turn.is_some() { None } else { Some(draft) };
        self.fork_into(session, turn, text);
    }

    /// Opens a fork of `session` before `turn` (all of it with `None`), with `text` in its
    /// composer, or the forked message with its images when `None`.
    pub(crate) fn fork_into(&mut self, session: SessionId, turn: Option<MessageId>, text: Option<&str>) {
        if self.here_only(session) {
            return;
        }
        self.menu = None;
        let id = SessionId(self.ids.next());
        let Some(forked) = self.session(session).map(|x| x.fork(id, turn)) else { return };
        let forked = match forked {
            Ok(forked) => forked,
            Err(e) => {
                self.notice = Some(format!("Can't fork: {e}."));
                return;
            }
        };
        // It shows, so the search goes and its project's sessions unfold.
        self.clear_search();
        self.collapsed_groups.remove(&forked.session.project);
        self.sessions.insert(0, forked.session);
        self.select(id);
        let its_own = text.is_none();
        let text = text.map_or(forked.text, str::to_owned);
        let view = self.view_mut(id);
        view.draft = TextEdit::new(&text);
        view.draft.set_caret(text.len());
        if its_own && !forked.images.is_empty() {
            // The images stay in the conversation they were sent in: say so rather than drop them
            // quietly.
            self.notice = Some("The forked message's images aren't attached again: paste them to send them.".into());
        }
        self.focus_composer(id);
        self.persist(id);
        self.sessions_changed();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    #[test]
    fn a_fork_opens_a_new_session_with_the_message_in_its_composer() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        app.new_session();
        let original = app.selected;
        app.set_draft("first question");
        app.send().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.current().is_some_and(|s| s.status.is_running()) {
            assert!(std::time::Instant::now() < deadline, "the run never finished");
            app.pump();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let turn = app.session(original).unwrap().messages[0].id;

        app.fork_session(original, Some(turn), "");
        let forked = app.selected;
        assert_ne!(forked, original);
        assert!(app.session(forked).unwrap().messages.is_empty());
        assert_eq!(app.draft().text, "first question");
        assert_eq!(app.session(original).unwrap().messages.len(), 2, "the original stays");

        app.fork_session(original, None, "and now?");
        let whole = app.selected;
        assert_eq!(app.session(whole).unwrap().messages.len(), 2);
        assert_eq!(app.draft().text, "and now?");
        assert_eq!(app.sessions[0].id, whole, "the newest fork leads the list");
    }
}
