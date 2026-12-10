#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The leader: Ctrl+Space shows what can follow, the next key runs it and is never typed, and
//! Escape only ends the wait. A keymap from `keymap.json` changes the combinations.

use std::sync::Arc;

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_ui::keymap::{self, Keymap};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn runtime(keymap: Keymap) -> Runtime<KrampstaApp> {
    let state =
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions().with_keymap(keymap);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

/// A key as the window routes it: the capture hook first, then the app's `on_key`.
fn press(rt: &mut Runtime<KrampstaApp>, key: Key, ctrl: bool, shift: bool) -> bool {
    let ev = KeyEvent { key, mods: Mods { cmd: ctrl, ctrl, shift, ..Mods::default() } };
    let mut used = false;
    rt.update(|s, tx| used = keymap::on_key_capture(s, &ev, tx) || app::on_key(s, &ev, tx));
    settle(rt);
    used
}

fn shown(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting && e.visible[2] > 0.0)
}

#[test]
fn the_leader_lists_its_keys_and_the_next_one_runs_without_typing() {
    // Ctrl+Space, as off macOS by default (⌥Space there).
    let mut rt = runtime(Keymap::from_json(r#"{ "leader": "Ctrl+Space" }"#).unwrap().0);
    let tabs = rt.state.tabs.len();
    assert!(press(&mut rt, Key::Text(" ".into()), true, false), "Ctrl+Space is taken");
    assert!(rt.state.leader_pending());
    assert!(shown(&rt, keys::LEADER_HINT), "the keys that can follow");

    assert!(press(&mut rt, Key::Text("n".into()), false, false), "the n is taken, not typed");
    assert!(!rt.state.leader_pending() && !shown(&rt, keys::LEADER_HINT));
    assert_eq!(rt.state.tabs.len(), tabs + 1, "leader n: a new session");
    assert_eq!(rt.state.draft().text, "");

    press(&mut rt, Key::Text(" ".into()), true, false);
    assert!(press(&mut rt, Key::Escape, false, false));
    assert!(!rt.state.leader_pending(), "Escape ends the wait");
    assert_eq!(rt.state.tabs.len(), tabs + 1, "and runs nothing");
    assert!(!press(&mut rt, Key::Text("n".into()), false, false), "a plain n is the field's again");
}

#[test]
fn a_keymap_from_the_file_rebinds_and_unbinds() {
    let json = r#"{ "leader": "Alt+Space", "bindings": { "Ctrl+P": "palette", "Ctrl+K": null } }"#;
    let (keymap, problems) = Keymap::from_json(json).unwrap();
    assert!(problems.is_empty());
    let mut rt = runtime(keymap);
    assert!(!press(&mut rt, Key::Command('k'), true, false), "Ctrl+K does nothing now");
    assert!(!rt.state.palette.open);
    assert!(press(&mut rt, Key::Command('p'), true, false));
    assert!(rt.state.palette.open, "Ctrl+P opens the palette");
    press(&mut rt, Key::Escape, false, false);

    assert!(!press(&mut rt, Key::Text(" ".into()), true, false), "Ctrl+Space isn't the leader");
    let alt_space = KeyEvent { key: Key::Text(" ".into()), mods: Mods { alt: true, ..Mods::default() } };
    rt.update(|s, tx| assert!(keymap::on_key_capture(s, &alt_space, tx)));
    assert!(rt.state.leader_pending());
}

#[test]
fn ctrl_plus_minus_and_zero_change_the_interface_size_whatever_the_layout() {
    let mut rt = runtime(Keymap::default());
    assert!(press(&mut rt, Key::Command('='), true, false), "Ctrl+= (a US layout)");
    assert_eq!(rt.state.zoom, 1.1);
    assert!(press(&mut rt, Key::Command('+'), true, false), "Ctrl++ (a layout with its own + key)");
    assert!(press(&mut rt, Key::Command('+'), true, true), "Ctrl+Shift++ (+ is Shift+= there)");
    assert_eq!(rt.state.zoom, 1.3);
    assert!(press(&mut rt, Key::Command('-'), true, false));
    assert_eq!(rt.state.zoom, 1.2);
    for _ in 0..10 {
        press(&mut rt, Key::Command('='), true, false);
    }
    assert_eq!(rt.state.zoom, 1.5, "no bigger than 150 %");
    assert!(press(&mut rt, Key::Command('0'), true, false));
    assert_eq!(rt.state.zoom, 1.0);
}
