//! The user's shells as the right panel's "Terminal" view keeps them: the tabs (each a shell from
//! the [`Terminals`] the app hands over), the one shown, and its screen as last read. A screen is
//! read only when the version moves (in `pump`, woken by the shells), never per frame, and only
//! the shown tab's. The grid follows the size the view is laid out at (`on_layout`). The view is
//! drawn by `views/terminal.rs`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use krampsta_agent::{Notifier, TermKey, TermPoint, TermScreen, TermSelect, TerminalId, Terminals};
use rune::{Key, KeyEvent, Phase, Tx};

use crate::files::Inspector;
use crate::state::KrampstaApp;

/// The size a shell starts at before the view is laid out.
const FIRST_GRID: (u16, u16) = (80, 24);

/// One shell the view shows.
#[derive(Clone, Debug)]
pub struct TermTab {
    pub id: TerminalId,
    /// The folder it started in.
    pub folder: PathBuf,
    /// Its screen, as last read.
    pub screen: Option<Arc<TermScreen>>,
}

impl TermTab {
    /// What its tab says: the title the shell set, else the folder's name.
    pub fn name(&self) -> String {
        let title = self.screen.as_ref().map(|s| s.title.trim()).unwrap_or_default();
        if !title.is_empty() {
            // PowerShell sets its own path as the title: the file name says enough.
            return Path::new(title).file_name().map_or(title, |n| n.to_str().unwrap_or(title)).to_owned();
        }
        self.folder.file_name().and_then(|n| n.to_str()).unwrap_or("Terminal").to_owned()
    }
}

/// The shells, as the window last read them.
#[derive(Default)]
pub struct TerminalPanel {
    pub(crate) source: Option<Arc<dyn Terminals>>,
    pub tabs: Vec<TermTab>,
    pub active: usize,
    seen: u64,
    /// Columns and rows the view has room for, once laid out.
    pub(crate) grid: Option<(u16, u16)>,
    /// Draw with the theme's mono only (scenes: the stills mustn't depend on installed fonts).
    pub(crate) theme_font: bool,
    /// Why the last shell didn't start.
    pub problem: Option<String>,
    /// A shell was asked for (by the view showing, or the user): the view never opens one by
    /// itself again, so closing the last tab leaves none.
    asked: bool,
    /// Where the main button went down, until the pointer moves (a click alone selects nothing).
    pressed: Option<TermPoint>,
    /// The button is down over the screen.
    dragging: bool,
}

impl TerminalPanel {
    pub fn shown(&self) -> Option<&TermTab> {
        self.tabs.get(self.active)
    }
}

impl KrampstaApp {
    /// Lets the "Terminal" view start shells from `terminals`.
    pub fn with_terminals(mut self, terminals: Arc<dyn Terminals>) -> Self {
        self.show_terminals(terminals);
        self
    }

    pub(crate) fn show_terminals(&mut self, terminals: Arc<dyn Terminals>) {
        self.terminal.seen = terminals.version();
        self.terminal.source = Some(terminals);
    }

    pub(crate) fn set_terminal_notifier(&self, notify: Notifier) {
        if let Some(source) = &self.terminal.source {
            source.set_notifier(notify);
        }
    }

    /// Opens the first shell when the view first shows, and reads the shown screen again if it
    /// changed. True if something visible changed.
    pub(crate) fn land_terminal(&mut self) -> bool {
        let Some(source) = self.terminal.source.clone() else { return false };
        let showing = self.changes.is_open() && self.inspector == Inspector::Terminal;
        let mut changed = false;
        if showing && !self.terminal.asked {
            self.new_terminal();
            changed = true;
        }
        let version = source.version();
        if version == self.terminal.seen {
            return changed;
        }
        self.terminal.seen = version;
        self.read_shown_screen();
        true
    }

    fn read_shown_screen(&mut self) {
        let Some(source) = &self.terminal.source else { return };
        let active = self.terminal.active;
        if let Some(tab) = self.terminal.tabs.get_mut(active) {
            tab.screen = source.screen(tab.id);
        }
    }

    /// Starts a shell in the project's folder (the home folder with no project) and shows it.
    pub fn new_terminal(&mut self) {
        let Some(source) = self.terminal.source.clone() else { return };
        let folder = self.project.as_ref().map(|p| p.root.clone()).unwrap_or_default();
        let (cols, rows) = self.terminal.grid.unwrap_or(FIRST_GRID);
        self.terminal.asked = true;
        match source.open(&folder, cols, rows) {
            Ok(id) => {
                self.terminal.problem = None;
                self.terminal.tabs.push(TermTab { id, folder, screen: source.screen(id) });
                self.terminal.active = self.terminal.tabs.len() - 1;
            }
            Err(why) => self.terminal.problem = Some(why),
        }
    }

    pub fn show_terminal_tab(&mut self, index: usize) {
        if index < self.terminal.tabs.len() {
            self.terminal.active = index;
            if let (Some(source), Some(tab), Some((cols, rows))) =
                (&self.terminal.source, self.terminal.tabs.get(index), self.terminal.grid)
            {
                source.resize(tab.id, cols, rows);
            }
            self.read_shown_screen();
        }
    }

    /// Ends the shell of tab `index` and forgets it.
    pub fn close_terminal(&mut self, index: usize) {
        if index >= self.terminal.tabs.len() {
            return;
        }
        let tab = self.terminal.tabs.remove(index);
        if let Some(source) = &self.terminal.source {
            source.close(tab.id);
        }
        let panel = &mut self.terminal;
        if panel.active > index || panel.active >= panel.tabs.len() {
            panel.active = panel.active.saturating_sub(1);
        }
        self.read_shown_screen();
    }

    /// The view was laid out `w` by `h` points with cells `cell` big: the shells fit it.
    pub(crate) fn fit_terminal(&mut self, w: f32, h: f32, cell: [f32; 2]) {
        if cell[0] <= 0.0 || cell[1] <= 0.0 || w <= 0.0 || h <= 0.0 {
            return;
        }
        let grid = ((w / cell[0]).floor().clamp(2.0, 1000.0) as u16, (h / cell[1]).floor().clamp(1.0, 500.0) as u16);
        if self.terminal.grid == Some(grid) {
            return;
        }
        self.terminal.grid = Some(grid);
        if let (Some(source), Some(tab)) = (&self.terminal.source, self.terminal.shown()) {
            source.resize(tab.id, grid.0, grid.1);
        }
    }

    /// The wheel over the screen: Rune moves content down by `dy`, which is scrolling back.
    pub(crate) fn terminal_wheel(&mut self, dy: f32, line: f32) -> bool {
        let (Some(source), Some(tab)) = (&self.terminal.source, self.terminal.shown()) else { return false };
        let lines = (dy / line.max(1.0)).round() as i32;
        if lines != 0 {
            source.scroll(tab.id, lines);
        }
        true
    }

    fn terminal_send(&self, key: TermKey) {
        if let (Some(source), Some(tab)) = (&self.terminal.source, self.terminal.shown()) {
            source.key(tab.id, key);
        }
    }

    /// The main button over the screen, at `x`, `y` from its corner, past `pad` points of room,
    /// with cells `cell` big: a drag selects (from the cell pressed), a double click a word, a
    /// triple click a line; a click alone drops the selection.
    pub(crate) fn terminal_pointer(&mut self, phase: Phase, [x, y]: [f32; 2], clicks: u32, pad: f32, cell: [f32; 2]) {
        let Some(id) = self.terminal.shown().map(|t| t.id) else { return };
        let Some(source) = self.terminal.source.clone() else { return };
        let col = ((x - pad) / cell[0].max(1.0)).max(0.0);
        let row = ((y - pad) / cell[1].max(1.0)).max(0.0);
        let at = TermPoint { row: row as u16, col: col as u16, right: col.fract() > 0.5 };
        let panel = &mut self.terminal;
        match phase {
            Phase::Down => {
                panel.dragging = true;
                if clicks >= 2 {
                    panel.pressed = None;
                    source.select(id, at, TermSelect::Start { clicks });
                } else {
                    panel.pressed = Some(at);
                    source.clear_selection(id);
                }
            }
            Phase::Move if panel.dragging => {
                if let Some(from) = panel.pressed.take() {
                    source.select(id, from, TermSelect::Start { clicks: 1 });
                }
                source.select(id, at, TermSelect::Extend);
            }
            Phase::Move => {}
            Phase::Up => {
                panel.dragging = false;
                panel.pressed = None;
            }
        }
    }

    /// A key while the screen has focus; true if the shell took it. Ctrl+C copies the selection
    /// when there is one (and drops it), as Windows Terminal does, else it is the shell's
    /// interrupt; Ctrl+Shift+C only copies. Ctrl+V (and Ctrl+Shift+V) paste the system clipboard.
    pub fn terminal_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.is_command('c')
            && let (Some(source), Some(tab)) = (&self.terminal.source, self.terminal.shown())
        {
            match source.selection(tab.id) {
                Some(text) => {
                    tx.copy(text);
                    source.clear_selection(tab.id);
                    return true;
                }
                None if ev.mods.shift => return true,
                None => {}
            }
        }
        if ev.is_command('v') {
            tx.read_clipboard(|s: &mut KrampstaApp, content, _| {
                let text = content.text();
                if !text.is_empty() {
                    s.terminal_send(TermKey::Paste(text.to_owned()));
                }
            });
            return true;
        }
        let Some(key) = term_key(ev) else { return false };
        self.terminal_send(key);
        true
    }
}

/// The shell's name for a key, if it takes it.
pub(crate) fn term_key(ev: &KeyEvent) -> Option<TermKey> {
    let mods = ev.mods;
    Some(match &ev.key {
        // Ctrl with a letter: off macOS it arrives as a command; on macOS Ctrl is its own key.
        Key::Command(c) if mods.ctrl || !cfg!(target_os = "macos") => TermKey::Ctrl(*c),
        Key::Text(text) if mods.ctrl && !mods.alt => TermKey::Ctrl(text.chars().next()?),
        // Alt (Option) with a key: the key after Escape, as shells read Meta.
        Key::Text(text) if mods.alt && !mods.ctrl => TermKey::Text(format!("\x1b{text}")),
        Key::Text(text) => TermKey::Text(text.clone()),
        Key::Enter => TermKey::Enter,
        Key::Backspace => TermKey::Backspace,
        Key::Delete => TermKey::Delete,
        Key::Tab if mods.shift => TermKey::BackTab,
        Key::Tab => TermKey::Tab,
        Key::Escape => TermKey::Escape,
        Key::Left => TermKey::Left,
        Key::Right => TermKey::Right,
        Key::Up => TermKey::Up,
        Key::Down => TermKey::Down,
        Key::Home => TermKey::Home,
        Key::End => TermKey::End,
        Key::PageUp => TermKey::PageUp,
        Key::PageDown => TermKey::PageDown,
        Key::Insert => TermKey::Insert,
        _ => return None,
    })
}

/// A screen for the scenes: a prompt, a coloured build, and the cursor at a new prompt.
pub(crate) fn sample_screen() -> krampsta_agent::TermScreen {
    use krampsta_agent::{TermColor, TermRun};
    let plain = |text: &str| TermRun { text: text.into(), ..TermRun::default() };
    let colored = |text: &str, ansi: u8, bold: bool| TermRun {
        text: text.into(),
        fg: TermColor::Ansi(ansi),
        bold,
        ..TermRun::default()
    };
    let prompt = || vec![colored("PS ", 2, false), plain("C:\\code\\acme> ")];
    let mut first = prompt();
    first.push(plain("cargo test"));
    let lines = vec![
        first,
        vec![colored("   Compiling", 2, true), plain(" acme v0.3.0 (C:\\code\\acme)")],
        vec![colored("    Finished", 2, true), plain(" `test` profile [unoptimized + debuginfo] in 2.41s")],
        vec![colored("     Running", 2, true), plain(" unittests src\\lib.rs")],
        vec![],
        vec![plain("running 3 tests")],
        vec![plain("test totals::adds_taxes ... "), colored("ok", 2, false)],
        vec![plain("test totals::rounds_cents ... "), colored("ok", 2, false)],
        vec![
            plain("test "),
            TermRun { text: "export::writes_csv".into(), selected: true, ..TermRun::default() },
            plain(" ... "),
            colored("FAILED", 1, true),
        ],
        vec![],
        vec![plain("test result: "), colored("FAILED", 1, true), plain(". 2 passed; 1 failed")],
        vec![],
        prompt(),
    ];
    krampsta_agent::TermScreen {
        lines,
        cursor: Some((12, 17)),
        cols: 90,
        rows: 30,
        title: String::new(),
        scrolled: 0,
        ended: None,
    }
}

/// The Terminal view with a shell that ran the tests.
pub(crate) fn scene(s: &mut KrampstaApp) {
    s.terminal.theme_font = true;
    s.show_terminals(krampsta_agent::FixedTerminals::new(sample_screen()));
    s.show_inspector(Inspector::Terminal);
    s.land_terminal();
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use krampsta_agent::FixedTerminals;
    use rune::Mods;

    fn app(terminals: Arc<FixedTerminals>) -> KrampstaApp {
        KrampstaApp::with_mock().with_terminals(terminals)
    }

    #[test]
    fn the_first_shell_opens_when_the_view_first_shows() {
        let terminals = FixedTerminals::new(sample_screen());
        let mut app = app(terminals.clone());
        app.land_terminal();
        assert!(app.terminal.tabs.is_empty(), "another view is on screen");
        app.show_inspector(Inspector::Terminal);
        assert!(app.land_terminal());
        assert_eq!(app.terminal.tabs.len(), 1);
        assert!(app.terminal.shown().unwrap().screen.is_some());
        assert!(!app.land_terminal(), "nothing moved");
    }

    #[test]
    fn tabs_open_switch_and_close() {
        let terminals = FixedTerminals::new(sample_screen());
        let mut app = app(terminals.clone());
        app.new_terminal();
        app.new_terminal();
        assert_eq!((app.terminal.tabs.len(), app.terminal.active), (2, 1));
        app.show_terminal_tab(0);
        assert_eq!(app.terminal.active, 0);
        app.close_terminal(0);
        assert_eq!((app.terminal.tabs.len(), app.terminal.active), (1, 0));
        app.close_terminal(0);
        assert!(app.terminal.tabs.is_empty());
        app.show_inspector(Inspector::Terminal);
        app.land_terminal();
        assert!(app.terminal.tabs.is_empty(), "closing the last one doesn't reopen it");
        app.new_terminal();
        assert_eq!(app.terminal.tabs.len(), 1);
    }

    #[test]
    fn the_grid_follows_the_layout_once() {
        let terminals = FixedTerminals::new(sample_screen());
        let mut app = app(terminals.clone());
        app.new_terminal();
        app.fit_terminal(800.0, 360.0, [8.0, 18.0]);
        app.fit_terminal(805.0, 365.0, [8.0, 18.0]);
        assert_eq!(terminals.sizes(), [(1, 100, 20)]);
    }

    #[test]
    fn keys_become_what_a_shell_reads() {
        let key = |key: Key, mods: Mods| term_key(&KeyEvent { key, mods });
        let ctrl = Mods { ctrl: true, cmd: !cfg!(target_os = "macos"), ..Mods::default() };
        let command = if cfg!(target_os = "macos") { Key::Text("c".into()) } else { Key::Command('c') };
        assert_eq!(key(command, ctrl), Some(TermKey::Ctrl('c')));
        assert_eq!(key(Key::Tab, Mods { shift: true, ..Mods::default() }), Some(TermKey::BackTab));
        assert_eq!(
            key(Key::Text("b".into()), Mods { alt: true, ..Mods::default() }),
            Some(TermKey::Text("\x1bb".into()))
        );
        assert_eq!(key(Key::Text("é".into()), Mods::default()), Some(TermKey::Text("é".into())));
        let terminals = FixedTerminals::new(sample_screen());
        let mut app = app(terminals.clone());
        app.new_terminal();
        app.terminal_send(TermKey::Enter);
        assert_eq!(terminals.keys(), [(1, TermKey::Enter)]);
    }
}
