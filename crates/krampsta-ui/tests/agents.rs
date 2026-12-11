#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The "Agents" view used as a person would: shown from the toolbar, a waiting call answered on
//! its card, a card opened into its conversation; and shown with Ctrl+Shift+A or from the
//! sidebar, which a session row leaves.

use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Ime, Key, KeyEvent, Mods, Runtime};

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
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn the_toolbar_button_shows_the_agents_and_goes_back() {
    let mut rt = scene("completed");
    assert!(rt.find(keys::AGENTS).is_none());
    click(&mut rt, keys::AGENTS_TOGGLE);
    assert!(rt.state.agents_shown());
    assert!(rt.find(keys::AGENTS_EMPTY).is_some(), "no agent ran in this launch");
    click(&mut rt, keys::AGENTS_TOGGLE);
    assert!(!rt.state.agents_shown());
    assert!(rt.find(keys::AGENTS).is_none());
}

#[test]
fn a_waiting_call_is_answered_on_its_card() {
    let mut rt = scene("agents");
    let waiting = rt.state.agent_sessions()[0].id;
    assert!(rt.state.asking_in(rt.state.session(waiting).unwrap()).is_some());
    assert!(rt.find(keys::APPROVAL_COMMAND).is_none(), "the card asks, not the dialog");
    click(&mut rt, &keys::agent_deny(waiting));
    assert!(rt.state.approvals.is_empty(), "answered");
    assert!(rt.find(&keys::agent_deny(waiting)).is_none(), "the card stops asking");
}

#[test]
fn open_on_a_card_shows_its_conversation() {
    let mut rt = scene("agents");
    let other = rt.state.agent_sessions()[2].id;
    click(&mut rt, &keys::agent_open(other));
    assert!(!rt.state.agents_shown());
    assert_eq!(rt.state.selected, other);
    assert!(rt.find(&keys::conversation(other)).is_some());
}

#[test]
fn ctrl_shift_a_shows_the_agents_and_hides_them_again() {
    let mut rt = scene("completed");
    let press = |rt: &mut Runtime<KrampstaApp>| {
        let ev = KeyEvent { key: Key::Command('a'), mods: Mods { cmd: true, shift: true, ..Mods::default() } };
        rt.update(|s, tx| {
            app::on_key(s, &ev, tx);
        });
        settle(rt);
    };
    press(&mut rt);
    assert!(rt.state.agents_shown());
    assert!(rt.find(keys::AGENTS).is_some());
    press(&mut rt);
    assert!(!rt.state.agents_shown());
}

#[test]
fn the_sidebar_row_shows_the_agents_and_a_session_row_goes_back() {
    let mut rt = scene("completed");
    click(&mut rt, keys::AGENTS_ROW);
    assert!(rt.state.agents_shown(), "the sidebar row shows the view");
    let other = rt.state.sessions.iter().map(|x| x.id).find(|id| *id != rt.state.selected).unwrap();
    click(&mut rt, &keys::session(other));
    assert!(!rt.state.agents_shown());
    assert_eq!(rt.state.selected, other);
}

#[test]
fn a_message_typed_on_a_card_goes_with_enter_and_the_card_says_it_waits() {
    let mut rt = scene("agents");
    let working = rt.state.agent_sessions()[1].id;
    click(&mut rt, &keys::agent_field(working));
    rt.ime(Ime::Commit("Use the new API".into()));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    // The scene's runs aren't really going: the message waits for the run's end.
    assert_eq!(rt.state.queued(working), ["Use the new API"]);
    assert!(rt.find(&keys::agent_sent(working)).is_some(), "the card says it waits");
    assert!(rt.state.agents_shown(), "still in the view");
}

#[test]
fn a_card_lists_the_files_its_agent_touched_and_shows_its_last_change() {
    let rt = scene("agents");
    let done = rt.state.agent_sessions().last().unwrap().id;
    assert!(rt.find(&keys::agent_files(done)).is_some(), "its files");
    assert!(rt.find(&keys::agent_diff(done)).is_some(), "its last change");
    let texts: Vec<String> = rt.elements().iter().filter_map(|e| e.text.clone()).collect();
    assert!(texts.iter().any(|t| t == "src/net/backoff.rs") && texts.iter().any(|t| t == "config/retry.toml"));
    let working = rt.state.agent_sessions()[1].id;
    assert!(rt.find(&keys::agent_diff(working)).is_none(), "nothing changed, no diff");
}

#[test]
fn each_card_names_its_branch_or_worktree() {
    let rt = scene("agents");
    let text_in = |key: &str| {
        let [x, y, w, h] = rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).unwrap().visible;
        rt.elements()
            .iter()
            .filter(|e| e.text.is_some() && e.visible[0] >= x && e.visible[1] >= y)
            .filter(|e| e.visible[0] + e.visible[2] <= x + w + 0.5 && e.visible[1] + e.visible[3] <= y + h + 0.5)
            .find_map(|e| e.text.clone())
            .unwrap_or_default()
    };
    let names: Vec<String> = rt.state.agent_sessions().iter().map(|x| text_in(&keys::agent_branch(x.id))).collect();
    assert!(names.contains(&"config-loading".to_owned()), "the worktree's branch: {names:?}");
    assert!(names.contains(&"fade-scroll-bar".to_owned()) && names.contains(&"main".to_owned()), "{names:?}");
}

#[test]
fn ctrl_shift_j_goes_from_one_waiting_agent_to_the_next() {
    let mut rt = scene("agents");
    let press = |rt: &mut Runtime<KrampstaApp>| {
        let ev = KeyEvent { key: Key::Command('j'), mods: Mods { cmd: true, shift: true, ..Mods::default() } };
        rt.update(|s, tx| {
            app::on_key(s, &ev, tx);
        });
        settle(rt);
    };
    let shown: Vec<_> = rt.state.agent_sessions().iter().map(|x| x.id).collect();
    let (asking, done) = (shown[0], *shown.last().unwrap());
    press(&mut rt);
    assert_eq!(rt.state.agents.jumped, Some(asking), "the one asking for permission first");
    press(&mut rt);
    assert_eq!(rt.state.agents.jumped, Some(done), "then the one whose turn it is, past those at work");
    assert!(rt.state.agents_shown(), "card to card, in the view");
    // From its conversation, the next one opens.
    click(&mut rt, &keys::agent_open(done));
    press(&mut rt);
    assert_eq!(rt.state.selected, asking);
    assert!(!rt.state.agents_shown());
}

#[test]
fn files_map_opens_the_tree_beside_the_cards() {
    let mut rt = scene("agents");
    assert!(rt.find(keys::FILES_FILTER).is_none(), "the panel is folded");
    click(&mut rt, keys::AGENTS_MAP);
    assert!(rt.state.changes.is_open());
    assert!(rt.state.agents_shown(), "the cards stay");
    // No files listed in the scene: the tree's own empty state stands in for it.
    assert!(rt.find(keys::FILES_FILTER).is_some() || rt.find(keys::FILES_EMPTY).is_some());
}
