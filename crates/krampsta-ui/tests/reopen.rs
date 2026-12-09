#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Ctrl+W closes the tab and Ctrl+Shift+T brings it back, active, in the tab strip.

use std::sync::Arc;

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn chord(rt: &mut Runtime<KrampstaApp>, c: char, shift: bool) -> bool {
    let ev = KeyEvent { key: Key::Command(c), mods: Mods { cmd: true, shift, ..Mods::default() } };
    let mut used = false;
    rt.update(|s, tx| used = app::on_key(s, &ev, tx));
    settle(rt);
    used
}

fn tab_shown(rt: &Runtime<KrampstaApp>, tab: &str) -> bool {
    // The strip keys each tab `t-<id>`.
    let key = format!("t-{tab}");
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting && e.visible[2] > 0.0)
}

#[test]
fn ctrl_shift_t_reopens_the_tab_ctrl_w_closed() {
    let state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    let b = rt.state.sessions[1].id;
    rt.update(move |s, _| s.select(b));
    settle(&mut rt);
    assert!(tab_shown(&rt, &keys::tab(b)));

    assert!(chord(&mut rt, 'w', false));
    assert!(!tab_shown(&rt, &keys::tab(b)), "Ctrl+W closed it");
    assert!(chord(&mut rt, 't', true));
    assert!(tab_shown(&rt, &keys::tab(b)), "Ctrl+Shift+T brought it back");
    assert_eq!(rt.state.selected, b, "active");
    let tabs = rt.state.tabs.clone();
    chord(&mut rt, 't', true);
    assert_eq!(rt.state.tabs, tabs, "nothing else to reopen");
}
