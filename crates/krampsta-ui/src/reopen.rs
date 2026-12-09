//! What was closed last opens again (Ctrl+Shift+T, as in a browser): a tab, or a workspace's
//! folder. Closing either remembers it; reopening takes the newest one that can still open,
//! skipping a session deleted since or a folder open again already.

use std::path::PathBuf;

use krampsta_core::SessionId;

use crate::state::KrampstaApp;

/// How many closed things are remembered; the oldest go first.
const KEPT: usize = 20;

/// Something the user closed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closed {
    Tab(SessionId),
    Workspace(PathBuf),
}

impl KrampstaApp {
    /// Remembers what was just closed, for [`reopen_closed`](Self::reopen_closed).
    pub(crate) fn closed(&mut self, what: Closed) {
        self.closed.retain(|c| *c != what);
        self.closed.push(what);
        if self.closed.len() > KEPT {
            self.closed.remove(0);
        }
    }

    /// Whether something closed can open again.
    pub fn can_reopen(&self) -> bool {
        self.closed.iter().any(|c| self.reopens(c))
    }

    fn reopens(&self, what: &Closed) -> bool {
        match what {
            Closed::Tab(id) => self.session(*id).is_some() && !self.tabs.contains(id),
            Closed::Workspace(root) => !self.is_open(root),
        }
    }

    /// Opens the last thing closed again: a tab comes back active; a folder opens as a workspace
    /// on screen (in the background, as when it is chosen). False when nothing can.
    pub fn reopen_closed(&mut self) -> bool {
        while let Some(what) = self.closed.pop() {
            if !self.reopens(&what) {
                continue;
            }
            match what {
                Closed::Tab(id) => self.select(id),
                Closed::Workspace(root) => self.open_project(root),
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions()
    }

    #[test]
    fn closed_tabs_come_back_newest_first() {
        let mut app = app();
        let (a, b) = (app.sessions[0].id, app.sessions[1].id);
        let c = app.new_session();
        app.select(b);
        assert!(!app.can_reopen());
        app.close_tab(c);
        app.close_tab(b);
        assert_eq!(app.tabs, [a]);
        assert!(app.reopen_closed());
        assert_eq!((app.tabs.as_slice(), app.selected), ([a, b].as_slice(), b), "the last closed, active");
        assert!(app.reopen_closed());
        assert_eq!(app.selected, c);
        assert!(!app.reopen_closed(), "nothing left");
    }

    #[test]
    fn a_deleted_session_or_a_tab_open_again_is_skipped() {
        let mut app = app();
        let (a, b) = (app.sessions[0].id, app.sessions[1].id);
        let c = app.new_session();
        app.select(b);
        app.close_tab(b);
        app.close_tab(c);
        app.ask_delete(c);
        app.confirm_delete();
        app.select(b);
        assert!(!app.can_reopen(), "c is gone, b is open");
        assert!(!app.reopen_closed());
        assert_eq!(app.tabs, [a, b]);
    }

    #[test]
    fn the_last_tab_staying_is_not_remembered() {
        let mut app = app();
        let a = app.sessions[0].id;
        app.close_tab(a);
        assert_eq!(app.tabs, [a]);
        assert!(!app.can_reopen());
    }
}
