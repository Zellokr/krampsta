#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The sessions list (Ctrl+Shift+O): every session, found by title or project, picked with Enter.

use std::sync::Arc;

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_ui::palette::Scope;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn press(rt: &mut Runtime<KrampstaApp>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

#[test]
fn ctrl_shift_o_lists_only_sessions_and_enter_opens_one() {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let first = rt.state.selected;
    let ctrl_shift = Mods { cmd: true, shift: true, ..Mods::default() };
    rt.update(|s, tx| {
        app::on_key(s, &KeyEvent { key: Key::Command('o'), mods: ctrl_shift }, tx);
    });
    settle(&mut rt);
    assert!(rt.state.palette.open);
    assert_eq!(rt.state.palette.scope, Scope::Sessions);
    assert_eq!(rt.state.palette.entries.len(), rt.state.sessions.len(), "sessions only, no commands");

    rt.ime(Ime::Commit("jitter".into()));
    settle(&mut rt);
    assert_eq!(rt.state.palette.entries.len(), 1);
    press(&mut rt, Key::Enter);
    assert!(!rt.state.palette.open);
    assert_ne!(rt.state.selected, first);
    assert_eq!(rt.state.current().unwrap().title, "Add jitter to retry backoff");
    assert!(rt.find(keys::PALETTE).is_none());
}
