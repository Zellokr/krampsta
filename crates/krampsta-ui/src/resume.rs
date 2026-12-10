//! Opening where the person left off: the app starts on an empty session, so something is
//! ready before the history is read; once it lands, the session that was on screen when the app
//! closed takes that empty one's place, unless the person has started on it.

use krampsta_core::SessionId;

use crate::state::KrampstaApp;

/// The session to open on, until the history lands.
#[derive(Debug, Default)]
pub(crate) struct Resume {
    /// The history hasn't landed yet: true from `with_store` until it does.
    pub(crate) waiting: bool,
    /// The session on screen when the app last closed (the settings' `session`).
    pub(crate) last: Option<SessionId>,
}

impl KrampstaApp {
    /// The session the settings should remember: the one on screen if it holds a conversation,
    /// else, until the history lands, the one they remembered already.
    pub(crate) fn session_to_resume(&self) -> Option<SessionId> {
        match self.session(self.selected) {
            Some(s) if !s.messages.is_empty() => Some(s.id),
            _ if self.resume.waiting => self.resume.last,
            _ => None,
        }
    }

    /// `land_history`: the saved sessions are listed; if the launch's empty session is still on
    /// screen untouched, the one left open last (or else the newest in the workspace on screen)
    /// takes its place. True when it did.
    pub(crate) fn resume_last(&mut self) -> bool {
        if !std::mem::take(&mut self.resume.waiting) {
            return false;
        }
        let blank = self.selected;
        if !self.untouched(blank) {
            return false;
        }
        let shown = self.project.as_ref().map(|p| p.root.clone());
        let can_open = |s: &krampsta_core::Session| {
            s.id != blank && !s.messages.is_empty() && s.project.as_deref().is_none_or(|r| self.is_open(r))
        };
        let last = self.resume.last.and_then(|id| self.session(id)).filter(|s| can_open(s)).map(|s| s.id);
        let newest =
            || self.sessions.iter().filter(|s| can_open(s) && s.project == shown).max_by_key(|s| s.id).map(|s| s.id);
        let Some(target) = last.or_else(newest) else { return false };
        self.select(target);
        self.sessions.retain(|s| s.id != blank);
        self.views.remove(&blank);
        self.drop_tab(blank);
        true
    }

    /// Nothing done in `id` yet: no messages, nothing typed or attached, the only tab.
    fn untouched(&self, id: SessionId) -> bool {
        let empty = self.session(id).is_some_and(|s| s.messages.is_empty() && !s.status.is_running());
        let draft = self.views.get(&id).is_none_or(|v| {
            v.draft.text.trim().is_empty() && v.attachments.is_empty() && v.pasted.is_empty() && v.attaching == 0
        });
        empty && draft && self.tabs == [id] && self.split.is_none()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MemoryStore, MockCatalog, MockConfig};
    use krampsta_core::{AgentStatus, MessageRole, Session, SessionId};

    use crate::prefs::Prefs;
    use crate::state::KrampstaApp;

    fn saved(id: u64, title: &str) -> Session {
        let mut s = Session::with_title(SessionId(id), title);
        s.push_message(MessageRole::User, "Where is the parser?");
        s.push_message(MessageRole::Assistant, "In `src/parse.rs`.");
        s.status = AgentStatus::Completed;
        s
    }

    const OLDER: u64 = 1_700_000_000_000;
    const NEWER: u64 = 1_700_000_000_500;

    /// A launch with two saved sessions and `prefs`, before the history is read.
    fn launch(prefs: Prefs) -> KrampstaApp {
        let store = Arc::new(MemoryStore::with_sessions(vec![saved(NEWER, "Newer"), saved(OLDER, "Older")]));
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_store(store).with_prefs(prefs, true)
    }

    fn land(app: &mut KrampstaApp) {
        app.load_history(Arc::new(|| {}));
        assert!(app.pump(), "the history lands");
    }

    #[test]
    fn the_session_left_on_screen_takes_the_empty_ones_place() {
        let mut app = launch(Prefs { session: Some(OLDER), ..Prefs::default() });
        let blank = app.selected;
        assert_eq!(app.prefs_now().session, Some(OLDER), "remembered until the history lands");
        land(&mut app);
        assert_eq!(app.selected, SessionId(OLDER));
        assert_eq!(app.tabs, [SessionId(OLDER)]);
        assert!(app.session(blank).is_none(), "the empty session went");
        assert_eq!(app.prefs_now().session, Some(OLDER));
    }

    #[test]
    fn with_none_remembered_the_newest_opens() {
        let mut app = launch(Prefs::default());
        land(&mut app);
        assert_eq!(app.selected, SessionId(NEWER));
        assert_eq!(app.sessions.len(), 2);
    }

    #[test]
    fn a_remembered_session_since_deleted_falls_back_to_the_newest() {
        let mut app = launch(Prefs { session: Some(42), ..Prefs::default() });
        land(&mut app);
        assert_eq!(app.selected, SessionId(NEWER));
    }

    #[test]
    fn the_empty_session_stays_once_something_is_typed_in_it() {
        let mut app = launch(Prefs { session: Some(OLDER), ..Prefs::default() });
        let blank = app.selected;
        app.set_draft("Hello");
        land(&mut app);
        assert_eq!(app.selected, blank);
        assert_eq!(app.sessions.len(), 3);
        assert_eq!(app.prefs_now().session, None, "an empty session on screen leaves nothing to reopen");
    }

    #[test]
    fn with_no_history_the_empty_session_stays() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
            .with_store(Arc::new(MemoryStore::new()))
            .with_prefs(Prefs::default(), true);
        let blank = app.selected;
        app.load_history(Arc::new(|| {}));
        app.pump();
        assert_eq!(app.selected, blank);
        assert_eq!(app.sessions.len(), 1);
    }
}
