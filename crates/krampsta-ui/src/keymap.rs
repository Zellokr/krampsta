//! Keyboard shortcuts the user can change, in `keymap.json` next to `settings.json`: a key
//! combination (`Ctrl+Shift+T`) or a leader sequence (`leader t`: the leader key, `Ctrl+Space`
//! by default and `⌥Space` on macOS, then that key) runs a [`Command`]. The file only lists
//! what differs from the defaults; a key mapped to `null` does nothing.
//!
//! ```json
//! {
//!   "leader": "Ctrl+Space",
//!   "bindings": { "Ctrl+P": "palette", "leader x": "close_tab", "Ctrl+J": null }
//! }
//! ```
//!
//! `Ctrl` is the platform's shortcut modifier: ⌘ on macOS. A combination runs when no field
//! takes it first; the leader is caught before any control, so the key after it never types.

use std::collections::BTreeMap;
use std::fmt;

use rune::{Key, KeyEvent, Tx};
use serde::Deserialize;

use crate::files::Inspector;
use crate::state::{KrampstaApp, Screen};
use crate::theme::ThemeChoice;

/// Something a shortcut does. Its name is how `keymap.json` calls it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    NewSession,
    OpenFolder,
    /// Another machine to follow, by its ssh address (`machines.rs`).
    AddMachine,
    Palette,
    Sessions,
    SearchSessions,
    ToggleSidebar,
    TogglePanel,
    ShowChanges,
    ShowGit,
    ShowFiles,
    ShowTerminal,
    ShowBrowser,
    Split,
    Agents,
    /// The next agent asking for permission or waiting for an answer.
    NextWaiting,
    /// The project's files as rectangles by size, in the middle.
    RepoMap,
    CloseTab,
    Reopen,
    Settings,
    ThemeDark,
    ThemeLight,
    ThemeSystem,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

impl Command {
    /// Every command, in the order the palette lists them.
    pub const ALL: [Command; 26] = [
        Command::NewSession,
        Command::OpenFolder,
        Command::AddMachine,
        Command::Palette,
        Command::Sessions,
        Command::SearchSessions,
        Command::ToggleSidebar,
        Command::TogglePanel,
        Command::ShowChanges,
        Command::ShowGit,
        Command::ShowFiles,
        Command::ShowTerminal,
        Command::ShowBrowser,
        Command::Split,
        Command::Agents,
        Command::NextWaiting,
        Command::RepoMap,
        Command::CloseTab,
        Command::Reopen,
        Command::Settings,
        Command::ThemeDark,
        Command::ThemeLight,
        Command::ThemeSystem,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::ZoomReset,
    ];

    /// Its name in `keymap.json`.
    pub fn name(self) -> &'static str {
        match self {
            Command::NewSession => "new_session",
            Command::OpenFolder => "open_folder",
            Command::AddMachine => "add_machine",
            Command::Palette => "palette",
            Command::Sessions => "sessions",
            Command::SearchSessions => "search_sessions",
            Command::ToggleSidebar => "toggle_sidebar",
            Command::TogglePanel => "toggle_panel",
            Command::ShowChanges => "show_changes",
            Command::ShowGit => "show_git",
            Command::ShowFiles => "show_files",
            Command::ShowBrowser => "show_browser",
            Command::ShowTerminal => "show_terminal",
            Command::Split => "split",
            Command::Agents => "agents",
            Command::NextWaiting => "next_waiting",
            Command::RepoMap => "repo_map",
            Command::CloseTab => "close_tab",
            Command::Reopen => "reopen",
            Command::Settings => "settings",
            Command::ThemeDark => "theme_dark",
            Command::ThemeLight => "theme_light",
            Command::ThemeSystem => "theme_system",
            Command::ZoomIn => "zoom_in",
            Command::ZoomOut => "zoom_out",
            Command::ZoomReset => "zoom_reset",
        }
    }

    /// What it does, as the palette and the leader's hint name it.
    pub fn label(self) -> &'static str {
        match self {
            Command::NewSession => "New session",
            Command::OpenFolder => "Open folder…",
            Command::AddMachine => "Add a machine…",
            Command::Palette => "Command palette",
            Command::Sessions => "Open a session, from any project",
            Command::SearchSessions => "Search sessions",
            Command::ToggleSidebar => "Show or hide the sidebar",
            Command::TogglePanel => "Show or hide the right panel",
            Command::ShowChanges => "Show the proposed changes",
            Command::ShowGit => "Show what differs from the last commit (Git)",
            Command::ShowFiles => "Show the project's files",
            Command::ShowBrowser => "Show the agent's browser",
            Command::ShowTerminal => "Show the terminal",
            Command::Split => "Split the conversation",
            Command::Agents => "Show every agent at work",
            Command::NextWaiting => "Go to the next agent waiting for you",
            Command::RepoMap => "Show the repository map",
            Command::CloseTab => "Close the tab",
            Command::Reopen => "Reopen the last closed tab or folder",
            Command::Settings => "Open settings",
            Command::ThemeDark => "Theme: dark",
            Command::ThemeLight => "Theme: light",
            Command::ThemeSystem => "Theme: as the system",
            Command::ZoomIn => "Make the interface bigger",
            Command::ZoomOut => "Make the interface smaller",
            Command::ZoomReset => "Interface back to its usual size",
        }
    }

    fn named(name: &str) -> Option<Command> {
        Command::ALL.into_iter().find(|c| c.name() == name)
    }

    /// Whether it only makes sense with a conversation on screen (not from the settings).
    fn needs_chat(self) -> bool {
        matches!(self, Command::CloseTab | Command::Reopen)
    }
}

/// A key a shortcut names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyName {
    /// A letter (lower case), digit or sign.
    Char(char),
    Space,
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

const NAMED: [(KeyName, &str); 14] = [
    (KeyName::Space, "Space"),
    (KeyName::Enter, "Enter"),
    (KeyName::Tab, "Tab"),
    (KeyName::Escape, "Esc"),
    (KeyName::Backspace, "Backspace"),
    (KeyName::Delete, "Delete"),
    (KeyName::Up, "Up"),
    (KeyName::Down, "Down"),
    (KeyName::Left, "Left"),
    (KeyName::Right, "Right"),
    (KeyName::Home, "Home"),
    (KeyName::End, "End"),
    (KeyName::PageUp, "PageUp"),
    (KeyName::PageDown, "PageDown"),
];

impl KeyName {
    fn parse(text: &str) -> Option<KeyName> {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return (!c.is_whitespace() && !c.is_control()).then(|| KeyName::Char(c.to_ascii_lowercase()));
        }
        let lower = text.to_ascii_lowercase();
        match lower.as_str() {
            "escape" => return Some(KeyName::Escape),
            "return" => return Some(KeyName::Enter),
            "plus" => return Some(KeyName::Char('+')),
            _ => {}
        }
        if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n)) {
            return Some(KeyName::F(n));
        }
        NAMED.iter().find(|(_, name)| name.eq_ignore_ascii_case(text)).map(|(key, _)| *key)
    }

    fn of(key: &Key) -> Option<KeyName> {
        Some(match key {
            Key::Command(c) => KeyName::Char(c.to_ascii_lowercase()),
            Key::Text(t) if t == " " => KeyName::Space,
            Key::Text(t) => {
                let mut chars = t.chars();
                let (Some(c), None) = (chars.next(), chars.next()) else { return None };
                KeyName::Char(c.to_ascii_lowercase())
            }
            Key::Enter => KeyName::Enter,
            Key::Tab => KeyName::Tab,
            Key::Escape => KeyName::Escape,
            Key::Backspace => KeyName::Backspace,
            Key::Delete => KeyName::Delete,
            Key::Up => KeyName::Up,
            Key::Down => KeyName::Down,
            Key::Left => KeyName::Left,
            Key::Right => KeyName::Right,
            Key::Home => KeyName::Home,
            Key::End => KeyName::End,
            Key::PageUp => KeyName::PageUp,
            Key::PageDown => KeyName::PageDown,
            Key::Function(n) => KeyName::F(*n),
            _ => return None,
        })
    }
}

impl fmt::Display for KeyName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyName::Char(c) => write!(f, "{}", c.to_ascii_uppercase()),
            KeyName::F(n) => write!(f, "F{n}"),
            key => {
                let name = NAMED.iter().find(|(k, _)| k == key).map_or("?", |(_, name)| name);
                f.write_str(name)
            }
        }
    }
}

/// A key with the modifiers held: `Ctrl+Shift+T`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    key: KeyName,
    /// The platform's shortcut modifier: ⌘ on macOS, Ctrl elsewhere.
    ctrl: bool,
    shift: bool,
    alt: bool,
}

impl Chord {
    /// `Ctrl+Shift+T`, `Alt+Enter`, `n`, `,`: modifiers and key joined by `+`, in any case.
    pub fn parse(text: &str) -> Result<Chord, String> {
        let text = text.trim();
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let (last, mods) = parts.split_last().ok_or_else(|| format!("\"{text}\" names no key"))?;
        let key = KeyName::parse(last).ok_or_else(|| format!("\"{last}\" isn't a key Krampsta knows"))?;
        let mut chord = Chord { key, ctrl: false, shift: false, alt: false };
        for m in mods {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" | "mod" | "⌘" => chord.ctrl = true,
                "shift" | "⇧" => chord.shift = true,
                "alt" | "option" | "opt" | "⌥" => chord.alt = true,
                _ => return Err(format!("\"{m}\" in \"{text}\" isn't Ctrl, Shift or Alt")),
            }
        }
        Ok(chord)
    }

    const fn ctrl(c: char) -> Chord {
        Chord { key: KeyName::Char(c), ctrl: true, shift: false, alt: false }
    }

    const fn ctrl_shift(c: char) -> Chord {
        Chord { key: KeyName::Char(c), ctrl: true, shift: true, alt: false }
    }

    const fn plain(c: char) -> Chord {
        Chord { key: KeyName::Char(c), ctrl: false, shift: false, alt: false }
    }

    /// Whether `ev` is this key with exactly these modifiers.
    pub fn matches(&self, ev: &KeyEvent) -> bool {
        let m = ev.mods;
        KeyName::of(&ev.key) == Some(self.key) && m.cmd == self.ctrl && m.shift == self.shift && m.alt == self.alt
    }
}

/// `Ctrl+Shift+T`, or `⇧⌘T` on macOS.
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if cfg!(target_os = "macos") {
            let alt = if self.alt { "⌥" } else { "" };
            let shift = if self.shift { "⇧" } else { "" };
            let cmd = if self.ctrl { "⌘" } else { "" };
            write!(f, "{alt}{shift}{cmd}{}", self.key)
        } else {
            let ctrl = if self.ctrl { "Ctrl+" } else { "" };
            let shift = if self.shift { "Shift+" } else { "" };
            let alt = if self.alt { "Alt+" } else { "" };
            write!(f, "{ctrl}{shift}{alt}{}", self.key)
        }
    }
}

/// What sets a command off: a combination, or the leader then a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    Chord(Chord),
    Leader(Chord),
}

impl Trigger {
    /// `Ctrl+W`, or `leader w`.
    fn parse(text: &str) -> Result<Trigger, String> {
        let text = text.trim();
        match text.split_once(char::is_whitespace) {
            Some((first, rest)) if first.eq_ignore_ascii_case("leader") => Chord::parse(rest).map(Trigger::Leader),
            _ => Chord::parse(text).map(Trigger::Chord),
        }
    }
}

/// The shortcuts in force: the defaults, changed by `keymap.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    pub leader: Chord,
    bindings: Vec<(Trigger, Command)>,
}

impl Default for Keymap {
    fn default() -> Self {
        use Command as C;
        let chords = [
            (Chord::ctrl('n'), C::NewSession),
            (Chord::ctrl('o'), C::OpenFolder),
            (Chord::ctrl('k'), C::Palette),
            (Chord::ctrl_shift('f'), C::SearchSessions),
            (Chord::ctrl_shift('o'), C::Sessions),
            (Chord::ctrl_shift('b'), C::ToggleSidebar),
            (Chord::ctrl('j'), C::TogglePanel),
            (Chord::ctrl('\\'), C::Split),
            (Chord::ctrl_shift('a'), C::Agents),
            (Chord::ctrl_shift('j'), C::NextWaiting),
            (Chord::ctrl_shift('m'), C::RepoMap),
            (Chord::ctrl('w'), C::CloseTab),
            (Chord::ctrl_shift('t'), C::Reopen),
            (Chord::ctrl('`'), C::ShowTerminal),
            (Chord::ctrl(','), C::Settings),
            // "+" is a key of its own on some layouts and Shift+= on others: both, with or
            // without Shift, make it bigger.
            (Chord::ctrl('='), C::ZoomIn),
            (Chord::ctrl('+'), C::ZoomIn),
            (Chord::ctrl_shift('='), C::ZoomIn),
            (Chord::ctrl_shift('+'), C::ZoomIn),
            (Chord::ctrl('-'), C::ZoomOut),
            (Chord::ctrl('0'), C::ZoomReset),
        ];
        let leader = [
            ('n', C::NewSession),
            ('o', C::OpenFolder),
            ('p', C::Palette),
            ('f', C::SearchSessions),
            ('r', C::Sessions),
            ('b', C::ToggleSidebar),
            ('j', C::TogglePanel),
            ('c', C::ShowChanges),
            ('g', C::ShowGit),
            ('e', C::ShowFiles),
            ('u', C::ShowBrowser),
            ('x', C::ShowTerminal),
            ('s', C::Split),
            ('a', C::Agents),
            ('y', C::NextWaiting),
            ('m', C::RepoMap),
            ('w', C::CloseTab),
            ('t', C::Reopen),
            (',', C::Settings),
        ];
        let chords = chords.into_iter().map(|(chord, c)| (Trigger::Chord(chord), c));
        let leader_keys = leader.into_iter().map(|(key, c)| (Trigger::Leader(Chord::plain(key)), c));
        Keymap {
            // ⌘Space is Spotlight's on macOS: there the leader is ⌥Space.
            leader: Chord {
                key: KeyName::Space,
                ctrl: !cfg!(target_os = "macos"),
                shift: false,
                alt: cfg!(target_os = "macos"),
            },
            bindings: chords.chain(leader_keys).collect(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    leader: Option<String>,
    #[serde(default)]
    bindings: BTreeMap<String, Option<String>>,
}

impl Keymap {
    /// The defaults changed by `keymap.json`'s `text`, and what in it was left out and why.
    /// Err: the file isn't a keymap at all (the defaults then stay whole).
    pub fn from_json(text: &str) -> Result<(Keymap, Vec<String>), String> {
        let file: File = serde_json::from_str(text).map_err(|e| format!("keymap.json can't be read: {e}"))?;
        let mut keymap = Keymap::default();
        let mut problems = Vec::new();
        if let Some(leader) = file.leader {
            match Chord::parse(&leader) {
                Ok(chord) => keymap.leader = chord,
                Err(why) => problems.push(format!("leader: {why}")),
            }
        }
        for (trigger, command) in file.bindings {
            let parsed = Trigger::parse(&trigger);
            let command = command.map(|name| Command::named(&name).ok_or(name)).transpose();
            match (parsed, command) {
                (Ok(t), Ok(command)) => {
                    keymap.bindings.retain(|(old, _)| *old != t);
                    if let Some(command) = command {
                        keymap.bindings.push((t, command));
                    }
                }
                (Err(why), _) => problems.push(why),
                (_, Err(name)) => problems.push(format!("\"{trigger}\": no command is called \"{name}\"")),
            }
        }
        Ok((keymap, problems))
    }

    /// The command a key combination runs.
    pub fn command_for(&self, ev: &KeyEvent) -> Option<Command> {
        self.find(ev, |t| match t {
            Trigger::Chord(c) => Some(c),
            Trigger::Leader(_) => None,
        })
    }

    /// The command a key runs after the leader.
    pub fn after_leader(&self, ev: &KeyEvent) -> Option<Command> {
        self.find(ev, |t| match t {
            Trigger::Leader(c) => Some(c),
            Trigger::Chord(_) => None,
        })
    }

    fn find(&self, ev: &KeyEvent, chord: impl Fn(&Trigger) -> Option<&Chord>) -> Option<Command> {
        self.bindings.iter().find(|(t, _)| chord(t).is_some_and(|c| c.matches(ev))).map(|(_, c)| *c)
    }

    /// The keys after the leader and what they run, in the order they were bound.
    pub fn leader_keys(&self) -> impl Iterator<Item = (Chord, Command)> + '_ {
        self.bindings.iter().filter_map(|(t, c)| match t {
            Trigger::Leader(chord) => Some((*chord, *c)),
            Trigger::Chord(_) => None,
        })
    }

    /// How `command` is reached, as the palette shows it: its combination, else the leader
    /// sequence, else nothing.
    pub fn shortcut(&self, command: Command) -> String {
        let of = |leader: bool| {
            self.bindings.iter().find_map(|(t, c)| match t {
                Trigger::Chord(chord) if *c == command && !leader => Some(chord.to_string()),
                Trigger::Leader(chord) if *c == command && leader => Some(format!("{} {chord}", self.leader)),
                _ => None,
            })
        };
        of(false).or_else(|| of(true)).unwrap_or_default()
    }
}

impl KrampstaApp {
    /// Runs `command`, from a shortcut or the palette.
    pub fn run_command(&mut self, command: Command, tx: &mut Tx) {
        match command {
            Command::NewSession => {
                self.new_session_without_project();
            }
            Command::OpenFolder => self.choose_project(tx),
            Command::AddMachine => self.open_add_machine(),
            Command::Palette => self.toggle_palette(),
            Command::Sessions => self.open_sessions(),
            Command::SearchSessions => {
                if !self.sidebar.is_open() {
                    self.sidebar.toggle();
                }
                self.focus_search();
            }
            Command::ToggleSidebar => self.sidebar.toggle(),
            Command::TogglePanel => self.toggle_changes(),
            Command::ShowChanges => self.show_inspector(Inspector::Changes),
            Command::ShowGit => self.show_inspector(Inspector::Git),
            Command::ShowFiles => self.show_inspector(Inspector::Files),
            Command::ShowBrowser => self.show_inspector(Inspector::Browser),
            Command::ShowTerminal => self.show_inspector(Inspector::Terminal),
            Command::Split => {
                self.screen = Screen::Chat;
                self.toggle_split();
            }
            Command::Agents => {
                self.screen = Screen::Chat;
                self.toggle_agents();
            }
            Command::NextWaiting => self.jump_to_waiting(tx),
            Command::RepoMap => {
                self.screen = Screen::Chat;
                self.toggle_repo_map();
            }
            Command::CloseTab => self.close_tab(self.selected),
            Command::Reopen => {
                self.reopen_closed();
            }
            Command::Settings => self.open_settings(),
            Command::ThemeDark => self.theme = ThemeChoice::Dark,
            Command::ThemeLight => self.theme = ThemeChoice::Light,
            Command::ThemeSystem => self.theme = ThemeChoice::System,
            Command::ZoomIn => self.zoom_by(1),
            Command::ZoomOut => self.zoom_by(-1),
            Command::ZoomReset => self.zoom_reset(),
        }
    }

    /// Runs the command a key combination is bound to, if any can run now.
    pub(crate) fn run_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(command) = self.keymap.command_for(ev) else { return false };
        if command.needs_chat() && self.screen != Screen::Chat {
            return false;
        }
        self.run_command(command, tx);
        true
    }

    /// Replaces the shortcuts (`keymap.json`, read at start).
    pub fn with_keymap(mut self, keymap: Keymap) -> Self {
        self.keymap = keymap;
        self
    }

    /// Whether the leader was pressed and the next key picks the command.
    pub fn leader_pending(&self) -> bool {
        self.leader_pending
    }
}

/// `App::on_key_capture`: the leader, before any control sees a key. The leader waits for the
/// next key, which runs its command and is never typed; Escape or a key bound to nothing only
/// ends the wait.
pub fn on_key_capture(s: &mut KrampstaApp, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.leader_pending {
        s.leader_pending = false;
        if let Some(command) = s.keymap.after_leader(ev).filter(|c| !c.needs_chat() || s.screen == Screen::Chat) {
            s.run_command(command, tx);
        }
        return true;
    }
    if s.keymap.leader.matches(ev) {
        s.leader_pending = true;
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    fn press(key: Key, ctrl: bool, shift: bool) -> KeyEvent {
        KeyEvent { key, mods: Mods { cmd: ctrl, ctrl, shift, ..Mods::default() } }
    }

    #[test]
    fn chords_read_and_show_as_written() {
        assert_eq!(Chord::parse("Ctrl+Shift+T").unwrap(), Chord::ctrl_shift('t'));
        assert_eq!(Chord::parse(" cmd + k ").unwrap(), Chord::ctrl('k'));
        assert_eq!(Chord::parse("Ctrl+Plus").unwrap(), Chord::ctrl('+'));
        assert_eq!(Chord::parse("n").unwrap(), Chord::plain('n'));
        assert_eq!(Chord::parse("Alt+F5").unwrap(), Chord { key: KeyName::F(5), ctrl: false, shift: false, alt: true });
        assert!(Chord::parse("Hyper+K").is_err());
        assert!(Chord::parse("Ctrl+Banana").is_err());
        assert!(Chord::parse("").is_err());
        if !cfg!(target_os = "macos") {
            assert_eq!(Chord::parse("shift+ctrl+t").unwrap().to_string(), "Ctrl+Shift+T");
            assert_eq!(Keymap::default().leader.to_string(), "Ctrl+Space");
        }
    }

    #[test]
    fn a_chord_matches_its_key_with_exactly_its_modifiers() {
        let reopen = Chord::ctrl_shift('t');
        assert!(reopen.matches(&press(Key::Command('t'), true, true)));
        assert!(reopen.matches(&press(Key::Command('T'), true, true)));
        assert!(!reopen.matches(&press(Key::Command('t'), true, false)), "no Shift");
        let leader = Keymap::default().leader;
        // Ctrl+Space, or ⌥Space on macOS (⌘Space is Spotlight's).
        let mods = Mods { cmd: leader.ctrl, ctrl: leader.ctrl, alt: leader.alt, ..Mods::default() };
        assert!(leader.matches(&KeyEvent { key: Key::Text(" ".into()), mods }));
        assert!(!leader.matches(&press(Key::Text(" ".into()), !leader.ctrl, false)), "the other modifier isn't it");
        assert!(!leader.matches(&press(Key::Text(" ".into()), false, false)), "a plain space types");
        assert!(Chord::plain('n').matches(&press(Key::Text("n".into()), false, false)));
        assert!(!Chord::plain('n').matches(&press(Key::Text("N".into()), false, true)), "Shift+N is another key");
    }

    #[test]
    fn the_defaults_run_the_shortcuts_krampsta_always_had() {
        let keymap = Keymap::default();
        assert_eq!(keymap.command_for(&press(Key::Command('w'), true, false)), Some(Command::CloseTab));
        assert_eq!(keymap.command_for(&press(Key::Command('t'), true, true)), Some(Command::Reopen));
        assert_eq!(keymap.command_for(&press(Key::Command('n'), true, true)), None, "Ctrl+Shift+N isn't bound");
        assert_eq!(keymap.after_leader(&press(Key::Text("t".into()), false, false)), Some(Command::Reopen));
        assert_eq!(keymap.command_for(&press(Key::Text("t".into()), false, false)), None, "t alone types");
        if !cfg!(target_os = "macos") {
            assert_eq!(keymap.shortcut(Command::Reopen), "Ctrl+Shift+T");
            assert_eq!(keymap.shortcut(Command::ShowGit), "Ctrl+Space G", "only by the leader");
            assert_eq!(keymap.shortcut(Command::ThemeDark), "");
        }
        let names: std::collections::HashSet<&str> = Command::ALL.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), Command::ALL.len(), "each command has its own name");
    }

    #[test]
    fn the_file_changes_what_it_names_and_says_what_it_left_out() {
        let json = r#"{
            "leader": "Alt+Space",
            "bindings": {
                "Ctrl+P": "palette",
                "Ctrl+W": null,
                "leader x": "close_tab",
                "Ctrl+Shift+D": "theme_dark",
                "Ctrl+Q": "quit",
                "Ctrl+Nope": "palette"
            }
        }"#;
        let (keymap, problems) = Keymap::from_json(json).unwrap();
        assert_eq!(keymap.leader, Chord { key: KeyName::Space, ctrl: false, shift: false, alt: true });
        assert_eq!(keymap.command_for(&press(Key::Command('p'), true, false)), Some(Command::Palette));
        assert_eq!(keymap.command_for(&press(Key::Command('k'), true, false)), Some(Command::Palette), "kept");
        assert_eq!(keymap.command_for(&press(Key::Command('w'), true, false)), None, "unbound");
        assert_eq!(keymap.after_leader(&press(Key::Text("x".into()), false, false)), Some(Command::CloseTab));
        assert_eq!(keymap.after_leader(&press(Key::Text("w".into()), false, false)), Some(Command::CloseTab));
        assert_eq!(keymap.command_for(&press(Key::Command('d'), true, true)), Some(Command::ThemeDark));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems.iter().any(|p| p.contains("\"quit\"")));
        assert!(problems.iter().any(|p| p.contains("Nope")));

        assert!(Keymap::from_json("{ \"bindngs\": {} }").is_err(), "a misspelt field");
        assert!(Keymap::from_json("not json").is_err());
        assert_eq!(Keymap::from_json("{}").unwrap(), (Keymap::default(), Vec::new()));
    }
}
