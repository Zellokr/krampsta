#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Browser view in Rune's headless `Runtime`: a click, keys and the wheel over the page's
//! picture reach the browser, in the page's own pixels.

use std::sync::Arc;

use krampsta_agent::{
    BrowserFrame, BrowserInput, BrowserKey, BrowserState, FixedBrowser, MockCatalog, MockConfig, PointerPhase,
};
use krampsta_ui::files::Inspector;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn showing_a_page() -> (Runtime<KrampstaApp>, Arc<FixedBrowser>) {
    let frame = BrowserFrame { width: 1280, height: 800, rgba: vec![255; 1280 * 800 * 4].into() };
    let state =
        BrowserState { running: true, url: "http://localhost:3000/".into(), frame: Some(frame), ..Default::default() };
    let browser = FixedBrowser::new(state);
    let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_browser(browser.clone());
    app.show_inspector(Inspector::Browser);
    let mut rt = Runtime::new(app, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    (rt, browser)
}

#[test]
fn a_click_keys_and_the_wheel_over_the_page_reach_the_browser() {
    let (mut rt, browser) = showing_a_page();
    let (x, y) = rt.find(keys::BROWSER_PAGE).expect("the page shows");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    let inputs = browser.inputs();
    let [
        BrowserInput::Pointer { phase: PointerPhase::Down, x: px, y: py, clicks: 1 },
        BrowserInput::Pointer { phase: PointerPhase::Up, .. },
    ] = inputs.as_slice()
    else {
        panic!("a press and a release: {inputs:?}")
    };
    // The middle of the picture is the middle of the page.
    assert!((px - 640.0).abs() < 4.0 && (py - 400.0).abs() < 4.0, "at {px}, {py}");

    // The click gave the page the keyboard.
    rt.key(KeyEvent { key: Key::Text("a".into()), mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Enter, mods: Mods { shift: true, ..Mods::default() } });
    rt.frame(1.0 / 60.0);
    let keys: Vec<_> = browser.inputs().into_iter().skip(2).collect();
    assert_eq!(
        keys,
        [
            BrowserInput::Key { key: BrowserKey::Text("a".into()), shift: false },
            BrowserInput::Key { key: BrowserKey::Enter, shift: true },
        ]
    );

    // The wheel turned towards the user scrolls the page down.
    rt.wheel_event(WheelEvent::new(0.0, -40.0).at(x, y));
    rt.frame(1.0 / 60.0);
    let last = browser.inputs().pop().unwrap();
    let BrowserInput::Wheel { dy, .. } = last else { panic!("a wheel: {last:?}") };
    assert!(dy > 40.0, "scaled up to the page's pixels: {dy}");
}

#[test]
fn without_a_page_nothing_is_sent() {
    let browser = FixedBrowser::new(BrowserState::default());
    let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_browser(browser.clone());
    app.show_inspector(Inspector::Browser);
    let mut rt = Runtime::new(app, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert!(rt.find(keys::BROWSER_PAGE).is_none());
    let (x, y) = rt.find(keys::BROWSER_EMPTY).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(browser.inputs().is_empty());
}
