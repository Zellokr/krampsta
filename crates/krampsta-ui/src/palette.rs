//! The command palette (Ctrl+K): a field that finds a command or a session by name, and runs
//! or opens it. Up and Down move, Return runs, Escape closes. The list (at most [`MAX_SHOWN`]
//! rows) is worked out when the palette opens and as the query changes, never per frame; the
//! view (`views/palette.rs`) only draws it.

use krampsta_core::SessionId;
use rune::{TextEdit, Tx};

use crate::keymap::Command;
use crate::state::KrampstaApp;

/// The most rows the palette shows: the best matches.
pub const MAX_SHOWN: usize = 12;

/// What a row does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Run(Command),
    Session(SessionId),
}

/// One row: what it does, its name, and what it shows on the right (a shortcut, a project).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub action: Action,
    pub label: String,
    pub detail: String,
}

/// What the palette finds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// Commands and sessions (Ctrl+K).
    #[default]
    Everything,
    /// Sessions only, from every project, with where and when they ran (Ctrl+Shift+O).
    Sessions,
}

/// The most rows the sessions list shows; they scroll.
pub const MAX_SESSIONS: usize = 200;

/// The palette's state.
#[derive(Default)]
pub struct Palette {
    pub open: bool,
    pub scope: Scope,
    pub query: TextEdit,
    /// The rows shown, best first.
    pub entries: Vec<Entry>,
    /// The row Return runs.
    pub active: usize,
}

impl KrampstaApp {
    /// Opens the palette (or closes it, if open), with the caret in its field.
    pub fn toggle_palette(&mut self) {
        self.open_palette(Scope::Everything);
    }

    /// Opens the sessions list (or closes it, if open).
    pub fn open_sessions(&mut self) {
        self.open_palette(Scope::Sessions);
    }

    fn open_palette(&mut self, scope: Scope) {
        if self.palette.open {
            let same = self.palette.scope == scope;
            self.close_palette();
            if same {
                return;
            }
        }
        self.menu = None;
        for view in self.views.values_mut() {
            view.draft.focused = false;
        }
        self.palette = Palette { open: true, scope, ..Palette::default() };
        self.palette.query.focused = true;
        self.refresh_palette();
    }

    pub fn close_palette(&mut self) {
        if !self.palette.open {
            return;
        }
        self.palette = Palette::default();
        self.focus_composer(self.selected);
    }

    /// Works the rows out again for the query as it stands.
    pub fn refresh_palette(&mut self) {
        let query = self.palette.query.text.trim().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut found: Vec<(u8, Entry)> = self
            .palette_candidates()
            .into_iter()
            .filter_map(|entry| {
                let haystack = format!("{} {}", entry.label, entry.detail).to_lowercase();
                if !words.iter().all(|w| haystack.contains(w)) {
                    return None;
                }
                // A name that starts with the query first, then one with a word that does.
                let label = entry.label.to_lowercase();
                let rank = if query.is_empty() || label.starts_with(&query) {
                    0
                } else if label.split_whitespace().any(|w| w.starts_with(words[0])) {
                    1
                } else {
                    2
                };
                Some((rank, entry))
            })
            .collect();
        // Stable: commands keep their order, then sessions newest first.
        found.sort_by_key(|(rank, _)| *rank);
        let most = if self.palette.scope == Scope::Sessions { MAX_SESSIONS } else { MAX_SHOWN };
        self.palette.entries = found.into_iter().map(|(_, e)| e).take(most).collect();
        self.palette.active = 0;
    }

    /// Every command, then every session (only the sessions, newest first, with where and when
    /// they last ran, in the sessions list).
    fn palette_candidates(&self) -> Vec<Entry> {
        if self.palette.scope == Scope::Sessions {
            let today = self.today();
            // The last to run first; those that never ran (or before days were kept) after.
            let mut sessions: Vec<_> = self.sessions.iter().filter(|s| !krampsta_agent::is_remote(s.id)).collect();
            sessions.sort_by_key(|s| std::cmp::Reverse(s.by_day.iter().map(|d| d.day).max()));
            return sessions
                .into_iter()
                .map(|s| {
                    let project =
                        s.project.as_deref().map_or_else(|| "No folder".to_owned(), krampsta_agent::project_name);
                    let messages = s
                        .messages
                        .iter()
                        .filter(|m| {
                            matches!(m.role, krampsta_core::MessageRole::User | krampsta_core::MessageRole::Assistant)
                        })
                        .count();
                    let mut detail = project;
                    if let Some(day) = s.by_day.iter().map(|d| d.day).max() {
                        detail.push_str(" · ");
                        detail.push_str(&crate::stats::day_label(day, today));
                    }
                    detail.push_str(&match messages {
                        1 => " · 1 message".to_owned(),
                        n => format!(" · {n} messages"),
                    });
                    Entry { action: Action::Session(s.id), label: s.title.clone(), detail }
                })
                .collect();
        }
        // Every command but the palette itself, with the shortcut `keymap.json` gives it.
        let mut all: Vec<Entry> = Command::ALL
            .into_iter()
            .filter(|c| *c != Command::Palette)
            .map(|c| Entry { action: Action::Run(c), label: c.label().to_owned(), detail: self.keymap.shortcut(c) })
            .collect();
        all.extend(self.sessions.iter().filter(|s| !krampsta_agent::is_remote(s.id)).map(|s| Entry {
            action: Action::Session(s.id),
            label: s.title.clone(),
            detail: s.project.as_deref().map_or_else(|| "Session".to_owned(), krampsta_agent::project_name),
        }));
        all
    }

    /// Moves the active row by `by`, wrapping around.
    pub fn palette_move(&mut self, by: isize) {
        let n = self.palette.entries.len();
        if n == 0 {
            return;
        }
        self.palette.active = (self.palette.active as isize + by).rem_euclid(n as isize) as usize;
    }

    /// Runs row `index` and closes the palette.
    pub fn run_palette(&mut self, index: usize, tx: &mut Tx) {
        let Some(action) = self.palette.entries.get(index).map(|e| e.action) else { return };
        self.close_palette();
        match action {
            Action::Run(command) => self.run_command(command, tx),
            Action::Session(id) => self.open_session(id),
        }
    }
}

impl KrampstaApp {
    /// Shows session `id`: at once, or once its folder, closed now, opens as a workspace.
    pub fn open_session(&mut self, id: SessionId) {
        match self.root_of(id) {
            Some(root) if !self.is_open(&root) => {
                self.session_waiting = Some(id);
                self.open_project(root);
            }
            _ => self.select(id),
        }
    }

    /// A folder opened: the session waiting for it (`open_session`) shows.
    pub(crate) fn show_waiting_session(&mut self, root: &std::path::Path) {
        let Some(id) = self.session_waiting.take() else { return };
        if self.root_of(id).as_deref() == Some(root) {
            self.select(id);
        } else {
            self.session_waiting = Some(id);
        }
    }
}

/// The `palette` scene: the palette open, "s" typed: commands and a session that match.
pub(crate) fn scene(s: &mut KrampstaApp) {
    s.toggle_palette();
    s.palette.query = TextEdit::new("s");
    s.palette.query.focused = true;
    s.refresh_palette();
    s.palette.active = 1;
}

/// The `sessions` scene: the sessions list (Ctrl+Shift+O) over sessions of two projects, with
/// the day each last ran.
pub(crate) fn sessions_scene(s: &mut KrampstaApp) {
    use krampsta_core::{Day, DayUsage, MessageRole, Usage};

    let today = Day::from_ymd(2026, 12, 9);
    s.set_today(Some(today));
    let ran = |x: &mut krampsta_core::Session, days_ago: i32, prompts: usize| {
        for n in 0..prompts {
            x.push_message(MessageRole::User, format!("Step {n}"));
        }
        x.by_day.push(DayUsage { day: today.plus(-days_ago), model: None, usage: Usage::new(10, 10) });
    };
    for (title, root, days_ago, prompts) in [
        ("Paginate the orders endpoint", Some("/code/api"), 1, 4),
        ("Fix the flaky login test", Some("/code/web"), 3, 2),
        ("Draft the release notes", None, 9, 1),
    ] {
        let id = s.new_session();
        let Some(x) = s.session_mut(id) else { continue };
        x.title = title.into();
        x.project = root.map(std::path::PathBuf::from);
        ran(x, days_ago, prompts);
    }
    // The sample sessions ran today.
    for x in s.sessions.iter_mut().filter(|x| x.by_day.is_empty() && !x.messages.is_empty()) {
        ran(x, 0, 0);
    }
    s.open_sessions();
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;
    use crate::theme::ThemeChoice;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions()
    }

    fn query(app: &mut KrampstaApp, text: &str) {
        app.palette.query = TextEdit::new(text);
        app.refresh_palette();
    }

    fn labels(app: &KrampstaApp) -> Vec<&str> {
        app.palette.entries.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn it_opens_with_the_commands_and_finds_by_any_words() {
        let mut app = app();
        app.toggle_palette();
        assert!(app.palette.open && app.palette.query.focused);
        assert_eq!(app.palette.entries.len(), MAX_SHOWN, "the first rows, capped");
        assert_eq!(app.palette.entries[0].label, "New session");

        query(&mut app, "theme li");
        assert_eq!(labels(&app), ["Theme: light"]);
        query(&mut app, "git");
        assert_eq!(app.palette.entries[0].action, Action::Run(Command::ShowGit));
        query(&mut app, "jitter");
        assert!(matches!(app.palette.entries[0].action, Action::Session(_)), "sessions by title");
        query(&mut app, "zzz nothing");
        assert!(app.palette.entries.is_empty());
    }

    #[test]
    fn a_name_that_starts_with_the_query_comes_first() {
        let mut app = app();
        app.toggle_palette();
        query(&mut app, "s");
        // "Search sessions", "Split…", "Show…" start with it; "New session" only holds it.
        let first = &app.palette.entries[0].label;
        assert!(first.to_lowercase().starts_with('s'), "{first}");
    }

    #[test]
    fn up_and_down_wrap_and_return_runs_the_row() {
        let mut app = app();
        app.toggle_palette();
        query(&mut app, "theme");
        assert_eq!(app.palette.entries.len(), 3);
        app.palette_move(-1);
        assert_eq!(app.palette.active, 2, "up from the first wraps to the last");
        app.palette_move(1);
        assert_eq!(app.palette.active, 0);
        app.palette_move(1);
        // A runtime hands the row its `Tx`, as a press or Return does.
        let mut rt = rune::Runtime::new(app, crate::app::view, (1200.0, 800.0), rune::Env::new(true, 1.0));
        rt.update(|s, tx| {
            let active = s.palette.active;
            s.run_palette(active, tx);
        });
        assert_eq!(rt.state.theme, ThemeChoice::Light);
        assert!(!rt.state.palette.open, "running closes it");
        assert!(rt.state.draft_of(rt.state.selected).focused, "the caret goes back to the composer");
    }
}
