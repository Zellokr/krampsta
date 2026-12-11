//! Keeping the conversation readable as the window narrows: side panes close (the one the user
//! opened last closes last) and reopen once there is room again.

use rune_kit::PaneState;

use crate::state::KrampstaApp;

impl KrampstaApp {
    /// Shows or hides the changes panel, then refits the window (the sidebar may make room).
    pub fn toggle_changes(&mut self) {
        self.changes.toggle();
        self.auto_hidden.changes = false;
        self.keep = if self.changes.is_open() { Pane::Changes } else { Pane::Sidebar };
        if let Some(w) = self.window_width {
            self.fit_width(w);
        }
    }

    /// Fits the panes to the window again after the conversation area changed (a split).
    pub(crate) fn refit(&mut self) {
        if let Some(w) = self.window_width {
            self.fit_width(w);
        }
    }

    /// Keeps the conversation readable as the window narrows: side panes close (the one the
    /// user opened last closes last) and reopen once there is room again. Runs whenever the
    /// window's width changes.
    pub fn fit_width(&mut self, width: f32) {
        self.window_width = Some(width);
        // Two conversations side by side need more room than one (each a little under one).
        let panes = if self.split.is_some() { SPLIT_ROOM } else { 1.0 };
        let needed_for = move |main: f32, side: Option<f32>, changes: Option<f32>| {
            // A folded sidebar still takes its bar of icons.
            main * panes + PANE_SLACK + side.unwrap_or(crate::views::rail::WIDTH) + changes.unwrap_or(0.0)
        };
        let needed = |side: Option<f32>, changes: Option<f32>| needed_for(MIN_MAIN, side, changes);
        let shown = |p: &PaneState| p.is_open().then(|| p.width());

        // Reopen what we hid, when it fits with a little hysteresis.
        if self.auto_hidden.sidebar && needed(Some(self.sidebar.width()), shown(&self.changes)) + 40.0 <= width {
            self.sidebar.set_open(true);
            self.auto_hidden.sidebar = false;
        }
        if self.auto_hidden.changes && needed(shown(&self.sidebar), Some(self.changes.width())) + 40.0 <= width {
            self.changes.set_open(true);
            self.auto_hidden.changes = false;
        }

        let order = match self.keep {
            Pane::Changes => [Pane::Sidebar, Pane::Changes],
            Pane::Sidebar => [Pane::Changes, Pane::Sidebar],
        };
        for pane in order {
            // The pane the user opened last only gives way below a harder floor.
            let main = if pane == self.keep { MIN_MAIN_HARD } else { MIN_MAIN };
            if needed_for(main, shown(&self.sidebar), shown(&self.changes)) <= width {
                continue;
            }
            let (state, flag) = match pane {
                Pane::Sidebar => (&mut self.sidebar, &mut self.auto_hidden.sidebar),
                Pane::Changes => (&mut self.changes, &mut self.auto_hidden.changes),
            };
            if state.is_open() {
                state.set_open(false);
                *flag = true;
            }
        }
    }
}

/// The narrowest the conversation column may get before side panes close.
pub const MIN_MAIN: f32 = 440.0;
/// The floor for the pane the user opened most recently.
pub const MIN_MAIN_HARD: f32 = 320.0;
/// How many single conversations' worth of room a split takes.
pub const SPLIT_ROOM: f32 = 1.6;
/// Frame insets and pane padding around the panes' own widths.
const PANE_SLACK: f32 = 40.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Sidebar,
    Changes,
}

/// Panes [`KrampstaApp::fit_width`] closed for lack of room (and will reopen).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AutoHidden {
    sidebar: bool,
    changes: bool,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use crate::state::KrampstaApp;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    #[test]
    fn narrow_windows_close_side_panes_and_wide_ones_reopen_them() {
        let mut app = app();
        app.fit_width(1200.0);
        assert!(app.sidebar.is_open() && app.changes.is_open(), "everything fits at 1200");
        app.fit_width(900.0);
        assert!(app.sidebar.is_open() && !app.changes.is_open(), "changes go first");
        app.fit_width(600.0);
        assert!(!app.sidebar.is_open(), "then the sidebar");
        app.fit_width(1300.0);
        assert!(app.sidebar.is_open() && app.changes.is_open(), "both come back");
    }

    #[test]
    fn opening_changes_in_a_narrow_window_makes_room_from_the_sidebar() {
        let mut app = app();
        app.fit_width(900.0);
        assert!(!app.changes.is_open());
        app.toggle_changes();
        assert!(app.changes.is_open(), "the user's choice wins");
        assert!(!app.sidebar.is_open(), "the sidebar makes room");
    }
}
