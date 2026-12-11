//! Krampsta's terminal: the user's own shell (PowerShell on Windows, `$SHELL` elsewhere) in a real
//! pseudo-terminal (ConPTY on Windows), emulated by `alacritty_terminal`, whose I/O thread reads
//! and writes it. [`Shells`] implements [`Terminals`]: the window asks for a screen only when the
//! version moves, and it is built then, once ([`screen::snapshot`]). A shell is the user's, not
//! the agent's: nothing it runs asks permission, and the agent never sees it.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty;
use krampsta_agent::{Notifier, TermKey, TermPoint, TermScreen, TermSelect, TerminalId, Terminals};

pub mod keys;
pub mod screen;

/// Lines kept above the screen to scroll back to.
const SCROLLBACK: usize = 10_000;
/// The pixel size a cell is said to have (some programs ask; nothing is drawn from it).
const CELL: (u16, u16) = (8, 16);

/// What the window and every shell's listener share.
#[derive(Default)]
struct Shared {
    version: AtomicU64,
    notify: Mutex<Option<Notifier>>,
}

impl Shared {
    fn changed(&self) {
        self.version.fetch_add(1, Ordering::AcqRel);
        let notify = self.notify.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(notify) = notify {
            notify();
        }
    }
}

/// One shell's events, from its I/O thread.
#[derive(Clone)]
struct Listener {
    shared: Arc<Shared>,
    shell: Arc<ShellState>,
}

/// What a shell's listener keeps for the window.
#[derive(Default)]
struct ShellState {
    dirty: AtomicBool,
    title: Mutex<String>,
    ended: Mutex<Option<String>>,
    /// Where answers to the program's questions go (set once the loop runs).
    sender: OnceLock<EventLoopSender>,
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup => {}
            Event::Title(title) => *self.shell.title.lock().unwrap_or_else(PoisonError::into_inner) = title,
            Event::ResetTitle => self.shell.title.lock().unwrap_or_else(PoisonError::into_inner).clear(),
            Event::PtyWrite(text) => {
                if let Some(sender) = self.shell.sender.get() {
                    // The loop is gone only when the shell is: nothing left to answer.
                    let _ = sender.send(Msg::Input(Cow::Owned(text.into_bytes())));
                }
                return;
            }
            Event::ChildExit(status) => {
                let why = match status.code() {
                    Some(0) => "The shell exited.".to_owned(),
                    Some(code) => format!("The shell exited with code {code}."),
                    None => "The shell was stopped.".to_owned(),
                };
                *self.shell.ended.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
            }
            Event::Exit => {
                let mut ended = self.shell.ended.lock().unwrap_or_else(PoisonError::into_inner);
                ended.get_or_insert_with(|| "The shell exited.".to_owned());
            }
            // Colours, the clipboard, the bell and the cursor's blinking aren't the program's to
            // ask of this window.
            _ => return,
        }
        self.shell.dirty.store(true, Ordering::Release);
        self.shared.changed();
    }
}

#[derive(Clone, Copy)]
struct Size {
    cols: u16,
    rows: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        usize::from(self.rows)
    }
    fn screen_lines(&self) -> usize {
        usize::from(self.rows)
    }
    fn columns(&self) -> usize {
        usize::from(self.cols)
    }
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize { num_lines: self.rows, num_cols: self.cols, cell_width: CELL.0, cell_height: CELL.1 }
    }

    fn sane(cols: u16, rows: u16) -> Size {
        Size { cols: cols.clamp(2, 1000), rows: rows.clamp(1, 500) }
    }
}

/// A running shell.
struct Shell {
    term: Arc<FairMutex<Term<Listener>>>,
    state: Arc<ShellState>,
    sender: EventLoopSender,
    /// The screen as last built, until the shell changes.
    screen: Mutex<Option<Arc<TermScreen>>>,
}

impl Shell {
    fn send(&self, bytes: Vec<u8>) {
        // The loop is gone only when the shell is: its screen already says so.
        let _ = self.sender.send(Msg::Input(Cow::Owned(bytes)));
    }

    fn touched(&self) {
        self.state.dirty.store(true, Ordering::Release);
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // Ends the I/O thread, which closes the pseudo-terminal and with it the shell.
        let _ = self.sender.send(Msg::Shutdown);
    }
}

/// The user's shells.
#[derive(Default)]
pub struct Shells {
    shared: Arc<Shared>,
    shells: Mutex<HashMap<TerminalId, Arc<Shell>>>,
    next: AtomicU64,
}

impl Shells {
    pub fn new() -> Arc<Shells> {
        Arc::new(Shells::default())
    }

    fn get(&self, id: TerminalId) -> Option<Arc<Shell>> {
        self.shells.lock().unwrap_or_else(PoisonError::into_inner).get(&id).cloned()
    }
}

/// A cell on screen (`at`, rows from the top of what shows) as a point of the grid, which counts
/// lines from the bottom of the history: what shows is `display_offset` lines up from the end.
fn grid_point<T>(term: &Term<T>, at: TermPoint) -> Point {
    let offset = term.grid().display_offset() as i32;
    let row = i32::from(at.row).min(term.screen_lines() as i32 - 1);
    let col = usize::from(at.col).min(term.columns().saturating_sub(1));
    Point::new(Line(row - offset), Column(col))
}

/// The program a terminal runs, and its arguments.
pub fn shell_program() -> (String, Vec<String>) {
    if cfg!(windows) {
        let pwsh = std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("pwsh.exe").is_file()));
        let program = if pwsh { "pwsh.exe" } else { "powershell.exe" };
        (program.to_owned(), vec!["-NoLogo".to_owned()])
    } else {
        let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".to_owned());
        (shell, Vec::new())
    }
}

/// Where a shell starts: `folder`, or the home folder if that isn't one.
fn start_in(folder: &Path) -> PathBuf {
    if folder.is_dir() {
        return readable(folder);
    }
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|home| home.is_dir())
        .unwrap_or_else(std::env::temp_dir)
}

/// `path` without Windows' verbatim prefix (`\\?\C:\…`, which a canonical path carries): shells
/// show the folder they start in, and prompts would show the prefix.
fn readable(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else { return path.to_owned() };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    text.strip_prefix(r"\\?\").map_or_else(|| path.to_owned(), PathBuf::from)
}

impl Terminals for Shells {
    fn open(&self, folder: &Path, cols: u16, rows: u16) -> Result<TerminalId, String> {
        let size = Size::sane(cols, rows);
        let state = Arc::new(ShellState::default());
        let listener = Listener { shared: self.shared.clone(), shell: state.clone() };
        let config = Config { scrolling_history: SCROLLBACK, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        let (program, args) = shell_program();
        let env = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "Krampsta")];
        #[cfg_attr(not(windows), expect(unused_mut, reason = "Windows sets more"))]
        #[cfg_attr(
            not(windows),
            expect(clippy::needless_update, reason = "only Windows' options have a field more, `escape_args`")
        )]
        let mut options = tty::Options {
            shell: Some(tty::Shell::new(program.clone(), args)),
            working_directory: Some(start_in(folder)),
            drain_on_exit: true,
            env: env.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            ..tty::Options::default()
        };
        #[cfg(windows)]
        {
            options.escape_args = true;
        }
        let pty = tty::new(&options, size.window(), 0).map_err(|e| format!("`{program}` didn't start: {e}"))?;
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)
            .map_err(|e| format!("the terminal couldn't start: {e}"))?;
        let sender = event_loop.channel();
        // Set once, right after it is made: nothing else could have set it.
        let _ = state.sender.set(sender.clone());
        event_loop.spawn();
        let id = self.next.fetch_add(1, Ordering::AcqRel) + 1;
        let shell = Arc::new(Shell { term, state, sender, screen: Mutex::new(None) });
        self.shells.lock().unwrap_or_else(PoisonError::into_inner).insert(id, shell);
        self.shared.changed();
        Ok(id)
    }

    fn version(&self) -> u64 {
        self.shared.version.load(Ordering::Acquire)
    }

    fn screen(&self, id: TerminalId) -> Option<Arc<TermScreen>> {
        let shell = self.get(id)?;
        let mut cached = shell.screen.lock().unwrap_or_else(PoisonError::into_inner);
        if shell.state.dirty.swap(false, Ordering::AcqRel) || cached.is_none() {
            let title = shell.state.title.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let ended = shell.state.ended.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let term = shell.term.lock();
            *cached = Some(Arc::new(screen::snapshot(&term, &title, ended.as_deref())));
        }
        cached.clone()
    }

    fn key(&self, id: TerminalId, key: TermKey) {
        let Some(shell) = self.get(id) else { return };
        let modes = {
            let mut term = shell.term.lock();
            // Typing brings the screen back to the bottom, as every terminal does.
            if term.grid().display_offset() > 0 {
                term.scroll_display(Scroll::Bottom);
                shell.touched();
            }
            // And drops the selection.
            if term.selection.take().is_some() {
                shell.touched();
            }
            let mode = *term.mode();
            keys::Modes {
                app_cursor: mode.contains(TermMode::APP_CURSOR),
                bracketed_paste: mode.contains(TermMode::BRACKETED_PASTE),
            }
        };
        let bytes = keys::bytes(&key, modes);
        if !bytes.is_empty() {
            shell.send(bytes);
        }
        self.shared.changed();
    }

    fn resize(&self, id: TerminalId, cols: u16, rows: u16) {
        let Some(shell) = self.get(id) else { return };
        let size = Size::sane(cols, rows);
        {
            let mut term = shell.term.lock();
            if (term.columns(), term.screen_lines()) == (usize::from(size.cols), usize::from(size.rows)) {
                return;
            }
            term.resize(size);
        }
        // The loop is gone only when the shell is.
        let _ = shell.sender.send(Msg::Resize(size.window()));
        shell.touched();
        self.shared.changed();
    }

    fn scroll(&self, id: TerminalId, lines: i32) {
        let Some(shell) = self.get(id) else { return };
        shell.term.lock().scroll_display(Scroll::Delta(lines));
        shell.touched();
        self.shared.changed();
    }

    fn select(&self, id: TerminalId, at: TermPoint, how: TermSelect) {
        let Some(shell) = self.get(id) else { return };
        {
            let mut term = shell.term.lock();
            let point = grid_point(&term, at);
            let side = if at.right { Side::Right } else { Side::Left };
            match how {
                TermSelect::Start { clicks } => {
                    let kind = match clicks {
                        0 | 1 => SelectionType::Simple,
                        2 => SelectionType::Semantic,
                        _ => SelectionType::Lines,
                    };
                    term.selection = Some(Selection::new(kind, point, side));
                }
                TermSelect::Extend => {
                    if let Some(selection) = term.selection.as_mut() {
                        selection.update(point, side);
                    }
                }
            }
        }
        shell.touched();
        self.shared.changed();
    }

    fn clear_selection(&self, id: TerminalId) {
        let Some(shell) = self.get(id) else { return };
        if shell.term.lock().selection.take().is_some() {
            shell.touched();
            self.shared.changed();
        }
    }

    fn selection(&self, id: TerminalId) -> Option<String> {
        let text = self.get(id)?.term.lock().selection_to_string()?;
        (!text.is_empty()).then_some(text)
    }

    fn close(&self, id: TerminalId) {
        // Dropped here, which ends it (see `Shell`'s `Drop`).
        self.shells.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        self.shared.changed();
    }

    fn set_notifier(&self, notify: Notifier) {
        *self.shared.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn sizes_stay_within_reason() {
        let size = Size::sane(0, 9999);
        assert_eq!((size.cols, size.rows), (2, 500));
    }

    #[test]
    fn the_verbatim_prefix_goes() {
        assert_eq!(readable(Path::new(r"\\?\C:\code\acme")), Path::new(r"C:\code\acme"));
        assert_eq!(readable(Path::new(r"\\?\UNC\server\share")), Path::new(r"\\server\share"));
        assert_eq!(readable(Path::new("/home/me/code")), Path::new("/home/me/code"));
    }

    #[test]
    fn a_missing_folder_starts_at_home() {
        let missing = Path::new("/no/such/folder/krampsta");
        assert!(start_in(missing).is_dir());
        let here = tempfile::tempdir().unwrap();
        assert_eq!(start_in(here.path()), here.path());
    }
}
