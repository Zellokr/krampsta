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

#[test]
fn the_map_colours_by_activity_or_by_kind_as_picked() {
    use krampsta_ui::repo_map::ColorBy;

    let mut rt = scene("repo-map-activity");
    assert_eq!(rt.state.repo_map.color, ColorBy::Activity);
    let says = |rt: &Runtime<KrampstaApp>, words: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(words));
    assert!(says(&rt, "Waiting for review"));
    let [x, y, w, h] = rect(&rt, keys::REPO_MAP_COLOR);
    // The second segment, "Kind".
    rt.pointer_down(x + w * 0.75, y + h / 2.0);
    rt.pointer_up(x + w * 0.75, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(rt.state.repo_map.color, ColorBy::Kind);
    assert!(says(&rt, "Tests") && !says(&rt, "Waiting for review"), "the legend says what the colours mean now");
}

#[test]
fn pressing_a_folder_zooms_onto_it_and_a_drag_then_moves_without_picking() {
    let mut rt = scene("repo-map");
    let net = rect(&rt, &keys::repo_map_block("src/net"));
    let before = rect(&rt, &keys::repo_map_block("src/net/mod.rs"));
    // Its name band, at the top.
    rt.pointer_down(net[0] + 12.0, net[1] + 6.0);
    rt.pointer_up(net[0] + 12.0, net[1] + 6.0);
    settle(&mut rt);
    assert!(rt.state.repo_map.zoom.scale() > 1.5, "zoomed in: {}", rt.state.repo_map.zoom.scale());
    let after = rect(&rt, &keys::repo_map_block("src/net/mod.rs"));
    assert!(after[2] * after[3] > before[2] * before[3] * 2.0, "its files drawn larger");

    let (_, pan) = rt.state.repo_map.zoom.resolved();
    let client = rect(&rt, &keys::repo_map_block("src/net/client.rs"));
    let (x, y) = (client[0] + client[2] / 2.0, client[1] + client[3] / 2.0);
    rt.pointer_down(x, y);
    for step in 1..=10 {
        rt.pointer_move(x - 12.0 * step as f32, y);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x - 120.0, y);
    settle(&mut rt);
    let (_, moved) = rt.state.repo_map.zoom.resolved();
    assert!((moved[0] - pan[0]).abs() > 50.0, "the drag panned: {pan:?} to {moved:?}");
    assert_eq!(rt.state.repo_map.picked, None, "a drag picks nothing");
}

#[test]
fn a_pressed_file_offers_its_sessions_the_message_and_the_files_tree() {
    let mut rt = scene("repo-map");
    click(&mut rt, &keys::repo_map_block("src/lib.rs"));
    assert_eq!(rt.state.repo_map.picked.as_deref(), Some("src/lib.rs"));
    assert!(rt.find(keys::REPO_MAP_PICKED).is_some(), "its bar under the map");

    click(&mut rt, keys::REPO_MAP_REVEAL);
    assert_eq!(rt.state.inspector, krampsta_ui::files::Inspector::Files);
    assert_eq!(rt.state.files.model.cursor(), Some("src/lib.rs"), "chosen in the tree");

    click(&mut rt, keys::REPO_MAP_MENTION);
    assert_eq!(rt.state.center, Center::Conversation, "back to the conversation");
    assert!(rt.state.draft().text.contains("src/lib.rs"), "mentioned: {}", rt.state.draft().text);
}

#[test]
fn a_file_an_agent_read_goes_to_that_agents_session() {
    let mut rt = scene("repo-map-activity");
    let reader = rt.state.map_sessions("src/net/client.rs");
    assert_eq!(reader.len(), 1, "one agent read it");
    click(&mut rt, &keys::repo_map_session(reader[0]));
    assert_eq!(rt.state.center, Center::Conversation);
    assert_eq!(rt.state.selected, reader[0]);
}

#[test]
fn the_timeline_replays_its_session_on_the_map() {
    let mut rt = scene("timeline");
    let id = rt.state.selected;
    click(&mut rt, keys::REPLAY_FROM_TIMELINE);
    assert_eq!(rt.state.center, Center::Map);
    let replay = rt.state.repo_map.replay.as_ref().unwrap();
    assert_eq!(replay.session, id);
    assert!(matches!(replay.play, krampsta_ui::map_replay::Play::Playing { .. }));
    assert!(rt.find(keys::REPLAY).is_some(), "its bar under the map");
}

#[test]
fn a_replay_plays_on_from_where_it_was_paused_and_closes() {
    let mut rt = scene("map-replay");
    let at = |rt: &Runtime<KrampstaApp>| rt.state.repo_map.replay.as_ref().map(|r| r.at);
    assert_eq!(at(&rt), Some(4), "paused on its first change");
    click(&mut rt, keys::REPLAY_PLAY);
    for clock in [100.0, 100.7] {
        rt.update(|s, tx| {
            app::poll(s, clock, tx);
        });
    }
    settle(&mut rt);
    assert_eq!(at(&rt), Some(5), "a step later");
    click(&mut rt, keys::REPLAY_CLOSE);
    assert_eq!(at(&rt), None);
    assert!(rt.find(keys::REPLAY).is_none());
    // The selected session can be replayed again from the map's header.
    click(&mut rt, keys::REPLAY_START);
    assert_eq!(at(&rt), Some(0), "from the start");
}

#[test]
fn a_paused_replay_forks_its_session_at_the_step_it_shows() {
    let mut rt = scene("map-replay");
    let id = rt.state.selected;
    click(&mut rt, keys::REPLAY_FORK);
    assert!(rt.state.repo_map.replay.is_none(), "the replay closed");
    assert_eq!(rt.state.center, Center::Conversation);
    assert_ne!(rt.state.selected, id, "the fork shows");
}

fn text_of(rt: &Runtime<KrampstaApp>, key: &str) -> String {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.text.clone()).unwrap_or_default()
}

fn press_text(rt: &mut Runtime<KrampstaApp>, said: &str) {
    let [x, y, w, h] = rt.elements().iter().find(|e| e.text.as_deref() == Some(said)).map(|e| e.visible).unwrap();
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

#[test]
fn modules_draws_the_graph_with_the_sessions_path_and_files_the_map_again() {
    let mut rt = scene("module-graph");
    assert!(rt.find(keys::MODULE_GRAPH).is_some(), "the graph's canvas");
    assert!(rt.find(keys::REPO_MAP_AREA).is_none(), "in place of the rectangles");
    let info = text_of(&rt, keys::REPO_MAP_INFO);
    assert_eq!(info, "8 linked files · 3 on the session's path");
    // The replay moves on: the session opens one more file, the path grows.
    rt.update(|s, _| s.seek_replay(5));
    settle(&mut rt);
    assert_eq!(text_of(&rt, keys::REPO_MAP_INFO), "8 linked files · 3 on the session's path", "a .toml isn't a module");

    press_text(&mut rt, "Files");
    assert!(rt.find(keys::REPO_MAP_AREA).is_some() && rt.find(keys::MODULE_GRAPH).is_none());
}

#[test]
fn modules_reads_the_graph_the_first_time_it_shows() {
    let mut rt = scene("repo-map");
    assert_eq!(rt.state.repo_map.modules.listing, krampsta_ui::files::Listing::Stale);
    press_text(&mut rt, "Modules");
    // No folder in a test: the answer says so, under the title.
    rt.update(|s, _| {
        s.pump();
    });
    settle(&mut rt);
    assert!(matches!(rt.state.repo_map.modules.listing, krampsta_ui::files::Listing::Failed(_)));
    assert!(text_of(&rt, keys::MODULE_GRAPH_NOTE).contains("no project folder"));
}
