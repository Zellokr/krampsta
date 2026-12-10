//! [`BrowserView`]: how the window sees the agent's browser (the page live, its address, whether
//! it loads) and steers it (an address typed in, back, forward, reload). The browser itself is
//! `krampsta-browser`; scenes and tests use [`FixedBrowser`].

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::Notifier;

/// One picture of the page, as RGBA rows, shared (never copied per frame).
#[derive(Clone)]
pub struct BrowserFrame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl BrowserFrame {
    /// Whether `other` is this same picture (not merely an equal one).
    pub fn same(&self, other: &BrowserFrame) -> bool {
        Arc::ptr_eq(&self.rgba, &other.rgba)
    }
}

impl std::fmt::Debug for BrowserFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "BrowserFrame({}×{})", self.width, self.height)
    }
}

impl PartialEq for BrowserFrame {
    fn eq(&self, other: &Self) -> bool {
        self.same(other)
    }
}

/// Where the browser is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserState {
    /// Started (it starts the first time something opens a page).
    pub running: bool,
    /// A page is loading.
    pub loading: bool,
    pub url: String,
    pub title: String,
    /// The page as it shows now, while the window watches it.
    pub frame: Option<BrowserFrame>,
    /// Why the last thing the window asked for failed.
    pub problem: Option<String>,
}

/// What the window asks the browser to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserAction {
    /// Go to what the user typed (an address, maybe without `https://`).
    Go(String),
    Back,
    Forward,
    Reload,
}

/// Where a press is in its gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
}

/// A key the user pressed over the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserKey {
    /// Text typed (a character, or what an input method composed).
    Text(String),
    Enter,
    Backspace,
    Delete,
    Tab,
    Escape,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// A letter with the shortcut modifier (Ctrl, ⌘ on macOS): select all, copy, paste…
    Command(char),
}

/// What the user does to the page in the panel, in the page's own CSS pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum BrowserInput {
    /// The main button: down, dragged, up; `clicks` counts a double click as 2.
    Pointer {
        phase: PointerPhase,
        x: f32,
        y: f32,
        clicks: u32,
    },
    /// The wheel, `dx`/`dy` positive scrolling the page right and down.
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    Key {
        key: BrowserKey,
        shift: bool,
    },
}

/// The agent's browser as the window sees it. Cheap to ask: no I/O, no waiting.
pub trait BrowserView: Send + Sync + 'static {
    /// Grows whenever the state changes (a new picture, another page).
    fn version(&self) -> u64;

    fn state(&self) -> BrowserState;

    /// Called whenever the state changes, from here on (the window's waker).
    fn set_notifier(&self, notify: Notifier);

    /// Whether the window shows the page: pictures come only while it does.
    fn watch(&self, on: bool);

    /// Does `action` in the background; the state says how it went.
    fn act(&self, action: BrowserAction);

    /// Passes the user's mouse, wheel or key to the page, in order. Never waits.
    fn input(&self, event: BrowserInput);
}

/// A browser that stays as it is told, for scenes and tests; it records what it is asked.
#[derive(Default)]
pub struct FixedBrowser {
    state: Mutex<BrowserState>,
    version: AtomicU64,
    watching: AtomicBool,
    actions: Mutex<Vec<BrowserAction>>,
    inputs: Mutex<Vec<BrowserInput>>,
}

impl FixedBrowser {
    pub fn new(state: BrowserState) -> Arc<FixedBrowser> {
        Arc::new(FixedBrowser { state: Mutex::new(state), ..FixedBrowser::default() })
    }

    /// Changes the state, as the real browser would on its own.
    pub fn set(&self, state: BrowserState) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = state;
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    pub fn watching(&self) -> bool {
        self.watching.load(Ordering::Acquire)
    }

    /// Every input passed so far.
    pub fn inputs(&self) -> Vec<BrowserInput> {
        self.inputs.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Everything asked so far.
    pub fn actions(&self) -> Vec<BrowserAction> {
        self.actions.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl BrowserView for FixedBrowser {
    fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    fn state(&self) -> BrowserState {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_notifier(&self, _: Notifier) {}

    fn watch(&self, on: bool) {
        self.watching.store(on, Ordering::Release);
    }

    fn act(&self, action: BrowserAction) {
        self.actions.lock().unwrap_or_else(PoisonError::into_inner).push(action);
    }

    fn input(&self, event: BrowserInput) {
        self.inputs.lock().unwrap_or_else(PoisonError::into_inner).push(event);
    }
}
