#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The repository map used as a person would: shown from the toolbar or with Ctrl+Shift+M over
//! the conversation, a rectangle for each file inside its folder's, and hidden again.

use krampsta_ui::center::Center;
use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn scene(name: &str) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == name).unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn rect(rt: &Runtime<KrampstaApp>, key: &str) -> [f32; 4] {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.visible).unwrap()
}

#[test]
fn the_toolbar_shows_the_map_with_each_file_inside_its_folder() {
    let mut rt = scene("files");
    click(&mut rt, keys::REPO_MAP_TOGGLE);
    assert_eq!(rt.state.center, Center::Map);
    let net = rect(&rt, &keys::repo_map_block("src/net"));
    let client = rect(&rt, &keys::repo_map_block("src/net/client.rs"));
    assert!(client[2] > 0.0 && client[3] > 0.0, "the file is drawn");
    assert!(
        client[0] >= net[0] && client[1] >= net[1] && client[0] + client[2] <= net[0] + net[2] + 0.5,
        "inside its folder: {client:?} in {net:?}"
    );
    click(&mut rt, keys::REPO_MAP_TOGGLE);
    assert_eq!(rt.state.center, Center::Conversation, "back to the conversation");
}

#[test]
fn ctrl_shift_m_shows_the_map_and_lists_the_files_if_needed() {
    let mut rt = scene("completed");
    let ev = KeyEvent { key: Key::Command('m'), mods: Mods { cmd: true, shift: true, ..Mods::default() } };
    rt.update(|s, tx| {
        app::on_key(s, &ev, tx);
    });
    settle(&mut rt);
    assert_eq!(rt.state.center, Center::Map);
    assert!(rt.find(keys::REPO_MAP).is_some());
}

#[test]
fn a_bigger_file_gets_a_bigger_rectangle() {
    let rt = scene("repo-map");
    let area = |p: &str| {
        let r = rect(&rt, &keys::repo_map_block(p));
        r[2] * r[3]
    };
    assert!(area("src/net/client.rs") > area("src/net/backoff.rs") * 2.0, "18.4 KB against 6.2 KB");
}
