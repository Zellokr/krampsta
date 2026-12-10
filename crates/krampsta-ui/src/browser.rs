//! The agent's browser as the right panel's "Browser" view keeps it: the state as last read (from
//! the [`BrowserView`] the app hands over), the page's picture, and the address field. The state
//! is copied only when its version moves (in `pump`, woken by the browser), never per frame; a new
//! picture replaces the shown one in place (`Pixels::set_shared`, no copy). The page streams only
//! while the view is on screen. The view is drawn by `views/browser.rs`.

use std::sync::Arc;

use krampsta_agent::{
    BrowserAction, BrowserFrame, BrowserInput, BrowserKey, BrowserState, BrowserView, Notifier, PointerPhase,
};
use rune::{Key, KeyEvent, Pixels, TextEdit, Tx};

use crate::files::Inspector;
use crate::state::KrampstaApp;

/// The browser, as the window last read it.
#[derive(Default)]
pub struct BrowserPanel {
    pub(crate) source: Option<Arc<dyn BrowserView>>,
    pub state: BrowserState,
    seen: u64,
    /// The page's picture, replaced as frames arrive.
    pub pixels: Pixels,
    /// The address field.
    pub address: TextEdit,
    /// Whether the browser was last told the window watches it.
    watching: bool,
    /// The size the page is drawn at, in points (`on_layout`), to place the wheel.
    pub(crate) shown: [f32; 2],
}

impl KrampstaApp {
    /// Shows `browser` in the right panel, and keeps its state up to date.
    pub fn with_browser(mut self, browser: Arc<dyn BrowserView>) -> Self {
        self.show_browser(browser);
        self
    }

    /// `with_browser` for a scene, which has the app by reference.
    pub(crate) fn show_browser(&mut self, browser: Arc<dyn BrowserView>) {
        self.browser.seen = browser.version();
        let state = browser.state();
        self.browser.source = Some(browser);
        self.take_browser_state(state);
    }

    pub(crate) fn set_browser_notifier(&self, notify: Notifier) {
        if let Some(source) = &self.browser.source {
            source.set_notifier(notify);
        }
    }

    /// Reads the browser again if it changed, and tells it whether the window watches. True if
    /// something visible changed.
    pub(crate) fn land_browser(&mut self) -> bool {
        let Some(source) = self.browser.source.clone() else { return false };
        let watch = self.changes.is_open() && self.inspector == Inspector::Browser;
        if watch != self.browser.watching {
            self.browser.watching = watch;
            source.watch(watch);
        }
        let version = source.version();
        if version == self.browser.seen {
            return false;
        }
        self.browser.seen = version;
        self.take_browser_state(source.state());
        true
    }

    fn take_browser_state(&mut self, state: BrowserState) {
        let panel = &mut self.browser;
        if let Some(frame) = &state.frame
            && !panel.state.frame.as_ref().is_some_and(|shown| shown.same(frame))
        {
            let BrowserFrame { width, height, rgba } = frame;
            panel.pixels.set_shared(*width, *height, rgba.clone());
        }
        // The field follows the page when it moves, not while the user types in it.
        if state.url != panel.state.url {
            panel.address = TextEdit::new(&state.url);
        }
        panel.state = state;
    }

    /// Goes to the address typed in the field.
    pub fn browse_to_address(&mut self) {
        let typed = self.browser.address.text.trim().to_owned();
        if !typed.is_empty() {
            self.browser_act(BrowserAction::Go(typed));
        }
    }

    pub fn browser_act(&mut self, action: BrowserAction) {
        if let Some(source) = &self.browser.source {
            source.act(action);
        }
    }
}

impl KrampstaApp {
    fn browser_input(&self, input: BrowserInput) {
        if let Some(source) = &self.browser.source {
            source.input(input);
        }
    }

    /// `(x, y)` in a page drawn `w` by `h` points, as the page's own pixels.
    fn page_point(&self, x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32)> {
        let frame = self.browser.state.frame.as_ref()?;
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let (fw, fh) = (frame.width as f32, frame.height as f32);
        Some(((x / w * fw).clamp(0.0, fw - 1.0), (y / h * fh).clamp(0.0, fh - 1.0)))
    }

    /// The main button over the page (`Drag`'s phases and sizes, in the page's points).
    pub fn browser_pointer(&mut self, phase: PointerPhase, at: [f32; 2], size: [f32; 2], clicks: u32) {
        if let Some((x, y)) = self.page_point(at[0], at[1], size[0], size[1]) {
            self.browser_input(BrowserInput::Pointer { phase, x, y, clicks: clicks.max(1) });
        }
    }

    /// The wheel over the page: Rune moves content by `dx`/`dy`, the page scrolls the other way.
    pub fn browser_wheel(&mut self, at: [f32; 2], dx: f32, dy: f32) -> bool {
        let [w, h] = self.browser.shown;
        let Some((x, y)) = self.page_point(at[0], at[1], w, h) else { return false };
        let scale = self.browser.state.frame.as_ref().map_or(1.0, |f| f.width as f32 / w);
        self.browser_input(BrowserInput::Wheel { x, y, dx: -dx * scale, dy: -dy * scale });
        true
    }

    /// A key while the page has focus; true if the page took it. A paste goes in as the
    /// system clipboard's text (the browser has a clipboard of its own).
    pub fn browser_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.is_command('v') {
            tx.read_clipboard(|s: &mut KrampstaApp, content, _| {
                let text = content.text();
                if !text.is_empty() {
                    s.browser_input(BrowserInput::Key { key: BrowserKey::Text(text.to_owned()), shift: false });
                }
            });
            return true;
        }
        let Some(key) = page_key(&ev.key) else { return false };
        self.browser_input(BrowserInput::Key { key, shift: ev.mods.shift });
        true
    }
}

/// The page's name for `key`, if it takes it.
pub(crate) fn page_key(key: &Key) -> Option<BrowserKey> {
    Some(match key {
        Key::Text(text) => BrowserKey::Text(text.clone()),
        Key::Command(c) => BrowserKey::Command(*c),
        Key::Enter => BrowserKey::Enter,
        Key::Backspace => BrowserKey::Backspace,
        Key::Delete => BrowserKey::Delete,
        Key::Tab => BrowserKey::Tab,
        Key::Escape => BrowserKey::Escape,
        Key::Left => BrowserKey::Left,
        Key::Right => BrowserKey::Right,
        Key::Up => BrowserKey::Up,
        Key::Down => BrowserKey::Down,
        Key::Home => BrowserKey::Home,
        Key::End => BrowserKey::End,
        Key::PageUp => BrowserKey::PageUp,
        Key::PageDown => BrowserKey::PageDown,
        _ => return None,
    })
}

/// The page the scenes show: a mock of a local app, drawn here (no browser in the stills).
pub(crate) fn sample_frame() -> BrowserFrame {
    let (width, height) = (1280u32, 800u32);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let pixel: [u8; 4] = if (20..44).contains(&y) && (80..200).contains(&x) {
                [37, 99, 235, 255] // the app's logo
            } else if y < 64 {
                [241, 245, 249, 255] // the app's bar
            } else if y == 64 {
                [226, 232, 240, 255] // under the bar
            } else if (96..136).contains(&y) && (80..520).contains(&x) {
                [228, 228, 231, 255] // a heading
            } else if (176..196).contains(&y) && (80..900).contains(&x)
                || (212..232).contains(&y) && (80..760).contains(&x)
            {
                [244, 244, 245, 255] // lines of text
            } else if (280..328).contains(&y) && (80..240).contains(&x) {
                [37, 99, 235, 255] // a button
            } else if (380..740).contains(&y) && (80..1200).contains(&x) {
                [250, 250, 250, 255] // a card
            } else {
                [255, 255, 255, 255]
            };
            rgba.extend_from_slice(&pixel);
        }
    }
    BrowserFrame { width, height, rgba: rgba.into() }
}

/// The Browser view with a page the agent opened.
pub(crate) fn scene(s: &mut KrampstaApp) {
    let state = BrowserState {
        running: true,
        loading: false,
        url: "http://localhost:3000/".into(),
        title: "Acme dashboard".into(),
        frame: Some(sample_frame()),
        problem: None,
    };
    s.show_browser(krampsta_agent::FixedBrowser::new(state));
    s.show_inspector(Inspector::Browser);
}

/// The Browser view before anything opened a page.
pub(crate) fn scene_empty(s: &mut KrampstaApp) {
    s.show_browser(krampsta_agent::FixedBrowser::new(BrowserState::default()));
    s.show_inspector(Inspector::Browser);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use krampsta_agent::FixedBrowser;

    fn app() -> KrampstaApp {
        KrampstaApp::with_mock()
    }

    #[test]
    fn the_page_streams_only_while_the_view_shows() {
        let browser = FixedBrowser::new(BrowserState::default());
        let mut app = app().with_browser(browser.clone());
        app.land_browser();
        assert!(!browser.watching(), "another view is on screen");
        app.show_inspector(Inspector::Browser);
        app.land_browser();
        assert!(browser.watching());
        app.show_inspector(Inspector::Files);
        app.land_browser();
        assert!(!browser.watching());
    }

    #[test]
    fn a_new_page_lands_once_and_the_field_follows_it() {
        let browser = FixedBrowser::new(BrowserState::default());
        let mut app = app().with_browser(browser.clone());
        assert!(!app.land_browser(), "nothing moved");
        let frame = sample_frame();
        browser.set(BrowserState { url: "http://localhost:3000/".into(), frame: Some(frame), ..Default::default() });
        assert!(app.land_browser());
        assert_eq!(app.browser.address.text, "http://localhost:3000/");
        assert_eq!(app.browser.pixels.size(), (1280, 800));
        assert!(!app.land_browser(), "read once");

        // What the user is typing stays while the page only sends pictures.
        app.browser.address = TextEdit::new("example.co");
        let state = BrowserState { frame: Some(sample_frame()), ..browser.state() };
        browser.set(state);
        assert!(app.land_browser());
        assert_eq!(app.browser.address.text, "example.co");
    }

    #[test]
    fn the_address_typed_goes_to_the_browser() {
        let browser = FixedBrowser::new(BrowserState::default());
        let mut app = app().with_browser(browser.clone());
        app.browser.address = TextEdit::new("  localhost:5173 ");
        app.browse_to_address();
        app.browser.address = TextEdit::new("   ");
        app.browse_to_address();
        app.browser_act(BrowserAction::Back);
        assert_eq!(browser.actions(), [BrowserAction::Go("localhost:5173".into()), BrowserAction::Back]);
    }
}
