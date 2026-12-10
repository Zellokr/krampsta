#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Terminal view in Rune's headless `Runtime`: the shell fits the view, takes the keyboard once
//! clicked, and a new tab opens with +.

use std::sync::Arc;

use krampsta_agent::{FixedTerminals, MockCatalog, MockConfig, TermKey, TermRun, TermScreen};
use krampsta_ui::files::Inspector;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn the_shell_fits_the_view_takes_keys_and_gets_a_neighbour() {
    let screen = TermScreen {
        lines: vec![vec![TermRun { text: "PS C:\\code> ".into(), ..TermRun::default() }]],
        cursor: Some((0, 12)),
        cols: 80,
        rows: 24,
        ..TermScreen::default()
    };
    let terminals = FixedTerminals::new(screen);
    let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_terminals(terminals.clone());
    app.show_inspector(Inspector::Terminal);
    // `Runtime` runs no `poll`, which opens the first shell when the view shows.
    app.new_terminal();
    let mut rt = Runtime::new(app, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let sizes = terminals.sizes();
    let (_, cols, rows) = sizes.last().copied().expect("the shell was sized to the view");
    assert!((30..120).contains(&cols) && (20..60).contains(&rows), "{cols}×{rows}");

    let (x, y) = rt.find(keys::TERMINAL_SCREEN).expect("the screen shows");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.key(KeyEvent { key: Key::Text("l".into()), mods: Mods::default() });
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(terminals.keys(), [(1, TermKey::Text("l".into())), (1, TermKey::Enter)]);

    let (x, y) = rt.find(keys::TERMINAL_NEW).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rt.state.terminal.tabs.len(), 2);
    assert!(rt.find(&keys::terminal_tab(1)).is_some(), "two shells show as tabs");
}
