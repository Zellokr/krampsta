#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The skills a session's agent read, as a person would look at them: the chip beside the
//! composer, its menu, and from it the read in the conversation, the guide and a new read.

use krampsta_ui::files::Inspector;
use krampsta_ui::loaded_skills::Reach;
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
    let rect = |key: &str| all.iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.visible);
    match (rect(keys::TRANSCRIPT_SCROLL), rect(key)) {
        (Some(v), Some(t)) => t[3] > 0.0 && t[1] >= v[1] - 1.0 && t[1] + t[3] <= v[1] + v[3] + 1.0,
        _ => false,
    }
}

#[test]
fn the_menu_lists_each_skill_with_what_the_model_still_gets() {
    let rt = scene("loaded-skills");
    let skills = rt.state.loaded_skills(rt.state.selected);
    let got: Vec<_> = skills.iter().map(|s| (s.name.as_str(), s.reach)).collect();
    assert_eq!(got, [("snapshots", Reach::Whole), ("ship-release", Reach::Part), ("changelog", Reach::Gone)]);
    assert!(rt.find(&keys::loaded_skill(2)).is_some(), "each has its row");
}

#[test]
fn a_skill_goes_to_where_it_was_read_and_closes_the_menu() {
    let mut rt = scene("loaded-skills");
    let first = rt.state.loaded_skills(rt.state.selected)[2].at.clone();
    assert!(!in_view(&rt, &keys::tool(&first.1)), "read far up the conversation");
    click(&mut rt, &keys::loaded_skill(2));
    assert!(rt.find(&keys::loaded_skill(0)).is_none(), "the menu closed");
    assert!(in_view(&rt, &keys::tool(&first.1)), "its card is in sight");
    click(&mut rt, keys::LOADED_SKILLS);
    assert!(rt.find(&keys::loaded_skill(0)).is_some(), "the chip opens it again");
}

#[test]
fn a_skill_read_in_sight_unfolds_where_it_is() {
    let mut rt = scene("loaded-skills");
    let last = rt.state.loaded_skills(rt.state.selected)[0].at.clone();
    assert!(in_view(&rt, &keys::tool(&last.1)), "its card shows already");
    click(&mut rt, &keys::loaded_skill(0));
    assert!(rt.state.open_tools.contains(&last.1), "what was read shows");
    assert!(in_view(&rt, &keys::tool(&last.1)), "its header stays in sight");
}

#[test]
fn a_guide_opens_in_docs() {
    let mut rt = scene("loaded-skills");
    click(&mut rt, &keys::loaded_skill_guide(0));
    assert_eq!(rt.state.inspector, Inspector::Docs);
}

#[test]
fn a_guide_out_of_context_can_be_asked_for_again_keeping_the_draft() {
    let mut rt = scene("loaded-skills");
    rt.state.set_draft("tidy 2.1");
    click(&mut rt, &keys::loaded_skill_again(0));
    assert_eq!(rt.state.draft().text, "tidy 2.1", "the model has this one whole: nothing to ask");
    click(&mut rt, &keys::loaded_skill_again(2));
    assert_eq!(
        rt.state.draft().text,
        "Read the changelog skill again (.agents/skills/changelog/SKILL.md) and follow it: tidy 2.1"
    );
}

#[test]
fn a_session_that_read_no_skill_shows_no_chip() {
    assert!(scene("tools").find(keys::LOADED_SKILLS).is_none());
}
