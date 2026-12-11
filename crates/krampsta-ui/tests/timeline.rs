#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A session's timeline used as a person would: opened from its chip beside the composer, and a
//! step pressed to scroll the conversation back to it.

use krampsta_ui::components::timeline::steps;
use krampsta_ui::cut::Cut;
use krampsta_ui::menus::Confirm;
use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Runtime};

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

/// Whether `key` is drawn inside the conversation's scroll.
fn in_view(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    let all = rt.elements();
    let viewport = all.iter().find(|e| e.key.as_deref() == Some(keys::TRANSCRIPT_SCROLL)).map(|e| e.visible);
    let target = all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.visible);
    match (viewport, target) {
        (Some(v), Some(t)) => t[3] > 0.0 && t[1] >= v[1] - 1.0 && t[1] + t[3] <= v[1] + v[3] + 1.0,
        _ => false,
    }
}

#[test]
fn a_step_on_the_timeline_scrolls_the_conversation_to_it() {
    let mut rt = scene("long");
    let id = rt.state.selected;
    let first =
        rt.state.session(id).unwrap().messages.iter().find(|m| m.role == krampsta_core::MessageRole::User).unwrap().id;
    assert!(!in_view(&rt, &keys::message(first)), "the first prompt starts far up");
    click(&mut rt, keys::TIMELINE);
    assert!(rt.find(keys::TIMELINE_LIST).is_some(), "the timeline opened");
    click(&mut rt, &keys::timeline_step(0));
    assert!(rt.find(keys::TIMELINE_LIST).is_none(), "it closed");
    assert!(in_view(&rt, &keys::message(first)), "the conversation went back to it");
}

/// The steps of the selected session that cut as `wanted` says: their index on the timeline and
/// their cut.
fn steps_where(rt: &Runtime<KrampstaApp>, wanted: impl Fn(&Cut) -> bool) -> Vec<(usize, Cut)> {
    let x = rt.state.current().unwrap();
    steps(x, |_| None).iter().map(|s| s.cut).enumerate().filter(|(_, c)| wanted(c)).collect()
}

#[test]
fn a_prompt_on_the_timeline_forks_the_session_from_there() {
    let mut rt = scene("long");
    let id = rt.state.selected;
    // The second prompt, so the fork keeps something.
    let (i, cut) = steps_where(&rt, |c| matches!(c, Cut::Before(_)))[1];
    let Cut::Before(prompt) = cut else { unreachable!() };
    let x = rt.state.session(id).unwrap();
    let before = x.messages.iter().position(|m| m.id == prompt).unwrap();
    let text = x.messages[before].content.clone();
    click(&mut rt, keys::TIMELINE);
    click(&mut rt, &keys::timeline_fork(i));
    assert!(rt.find(keys::TIMELINE_LIST).is_none(), "the timeline closed");
    let fork = rt.state.selected;
    assert_ne!(fork, id, "the fork shows");
    assert_eq!(rt.state.session(fork).unwrap().messages.len(), before, "everything before the prompt");
    assert_eq!(rt.state.draft().text, text, "the prompt waits in the composer");
}

#[test]
fn a_prompt_on_the_timeline_asks_to_rewind_to_it() {
    let mut rt = scene("long");
    let id = rt.state.selected;
    let (i, cut) = steps_where(&rt, |c| matches!(c, Cut::Before(_)))[1];
    let Cut::Before(prompt) = cut else { unreachable!() };
    click(&mut rt, keys::TIMELINE);
    click(&mut rt, &keys::timeline_rewind(i));
    assert_eq!(rt.state.confirm, Some(Confirm::Rewind { session: id, message: prompt }));
}
