//! [`Terminals`]: how the window sees the user's shells (their screens, as styled runs of text)
//! and drives them (keys, size, scrolling). The shells themselves are `krampsta-terminal`;
//! scenes and tests use [`FixedTerminals`].

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::Notifier;

/// One shell, as the window names it.
pub type TerminalId = u64;

/// A cell's colour: the theme's default, one of the 16 ANSI colours (the theme's palette), or
/// an exact colour (the 256-colour cube and truecolor, resolved by the terminal).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TermColor {
    #[default]
    Default,
    Ansi(u8),
    Rgb(u8, u8, u8),
}

/// Cells side by side with the same look, as text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermRun {
    pub text: String,
    pub fg: TermColor,
    pub bg: TermColor,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub dim: bool,
    /// Foreground and background swapped (the theme's, when they are the defaults).
    pub inverse: bool,
    /// Inside the user's selection.
    pub selected: bool,
}

/// What a shell shows now: its visible lines, the cursor, and what the keys need to know.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TermScreen {
    pub lines: Vec<Vec<TermRun>>,
    /// Row and column, while it shows.
    pub cursor: Option<(u16, u16)>,
    pub cols: u16,
    pub rows: u16,
    /// The window title the shell set (`OSC 0`), if any.
    pub title: String,
    /// Lines scrolled back from the bottom.
    pub scrolled: usize,
    /// Why the shell is gone (it exited, or never started).
    pub ended: Option<String>,
}

/// A key the user pressed in a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermKey {
    /// Text typed (a character, or what an input method composed).
    Text(String),
    /// Text pasted (bracketed when the shell asked for it).
    Paste(String),
    Enter,
    Backspace,
    Tab,
    BackTab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// A letter with Ctrl: `c` is an interrupt (^C).
    Ctrl(char),
}

/// A cell the pointer is over, and on which half of it (a selection starts or ends between cells).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TermPoint {
    pub row: u16,
    pub col: u16,
    /// On the cell's right half.
    pub right: bool,
}

/// What a press or a drag does to the selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermSelect {
    /// Starts one at the point: by characters, by words (a double click) or by lines (a triple).
    Start { clicks: u32 },
    /// Moves its end to the point.
    Extend,
}

/// The user's shells as the window sees them. Cheap to ask: no I/O, no waiting.
pub trait Terminals: Send + Sync + 'static {
    /// Starts a shell in `folder`, `cols` by `rows`.
    fn open(&self, folder: &Path, cols: u16, rows: u16) -> Result<TerminalId, String>;

    /// Grows whenever any shell's screen changes.
    fn version(&self) -> u64;

    /// What `id` shows now.
    fn screen(&self, id: TerminalId) -> Option<Arc<TermScreen>>;

    fn key(&self, id: TerminalId, key: TermKey);

    fn resize(&self, id: TerminalId, cols: u16, rows: u16);

    /// Scrolls back (positive) or forward (negative) by lines.
    fn scroll(&self, id: TerminalId, lines: i32);

    /// Selects from where a press started to where the pointer is now (rows on screen).
    fn select(&self, id: TerminalId, at: TermPoint, how: TermSelect);

    /// Drops the selection.
    fn clear_selection(&self, id: TerminalId);

    /// The text selected, if anything is.
    fn selection(&self, id: TerminalId) -> Option<String>;

    /// Ends the shell (and what it runs).
    fn close(&self, id: TerminalId);

    /// Called whenever a screen changes, from here on (the window's waker).
    fn set_notifier(&self, notify: Notifier);
}

/// Shells that show what they are told, for scenes and tests; they record the keys.
#[derive(Default)]
pub struct FixedTerminals {
    screen: Mutex<Arc<TermScreen>>,
    version: AtomicU64,
    next: AtomicU64,
    keys: Mutex<Vec<(TerminalId, TermKey)>>,
    sizes: Mutex<Vec<(TerminalId, u16, u16)>>,
    selects: Mutex<Vec<(TermPoint, TermSelect)>>,
    selected: Mutex<Option<String>>,
}

impl FixedTerminals {
    /// Every shell opened shows `screen`.
    pub fn new(screen: TermScreen) -> Arc<FixedTerminals> {
        Arc::new(FixedTerminals { screen: Mutex::new(Arc::new(screen)), ..FixedTerminals::default() })
    }

    pub fn set(&self, screen: TermScreen) {
        *self.screen.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(screen);
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    pub fn keys(&self) -> Vec<(TerminalId, TermKey)> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn sizes(&self) -> Vec<(TerminalId, u16, u16)> {
        self.sizes.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn selects(&self) -> Vec<(TermPoint, TermSelect)> {
        self.selects.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// What [`Terminals::selection`] answers, until cleared.
    pub fn set_selection(&self, text: Option<&str>) {
        *self.selected.lock().unwrap_or_else(PoisonError::into_inner) = text.map(str::to_owned);
    }
}

impl Terminals for FixedTerminals {
    fn open(&self, _: &Path, _: u16, _: u16) -> Result<TerminalId, String> {
        Ok(self.next.fetch_add(1, Ordering::AcqRel) + 1)
    }

    fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    fn screen(&self, _: TerminalId) -> Option<Arc<TermScreen>> {
        Some(self.screen.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }

    fn key(&self, id: TerminalId, key: TermKey) {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner).push((id, key));
    }

    fn resize(&self, id: TerminalId, cols: u16, rows: u16) {
        self.sizes.lock().unwrap_or_else(PoisonError::into_inner).push((id, cols, rows));
    }

    fn scroll(&self, _: TerminalId, _: i32) {}

    fn select(&self, _: TerminalId, at: TermPoint, how: TermSelect) {
        self.selects.lock().unwrap_or_else(PoisonError::into_inner).push((at, how));
    }

    fn clear_selection(&self, _: TerminalId) {
        self.set_selection(None);
    }

    fn selection(&self, _: TerminalId) -> Option<String> {
        self.selected.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn close(&self, _: TerminalId) {}

    fn set_notifier(&self, _: Notifier) {}
}
