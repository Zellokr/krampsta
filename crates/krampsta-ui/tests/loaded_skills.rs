#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The skills a session's agent read, as a person would look at them: the chip beside the
//! composer, its menu, and from it the read in the conversation, the guide and a new read; and
//! the Skills view of the right panel, with the same list.

use krampsta_ui::files::Inspector;
use krampsta_ui::guide::GuideText;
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
    let chip = keys::loaded_skills(rt.state.selected);
    click(&mut rt, &chip);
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
fn a_guide_opens_in_the_skills_view_and_the_arrow_goes_back() {
    let mut rt = scene("loaded-skills");
    let session = rt.state.selected;
    click(&mut rt, &keys::loaded_skill_guide(0));
    assert!(rt.find(&keys::loaded_skill(0)).is_none(), "the menu closes");
    assert_eq!(rt.state.inspector, Inspector::Skills);
    let guide = rt.state.guide(session).expect("a guide shows");
    assert_eq!(guide.name, "snapshots");
    assert!(rt.find(keys::GUIDE_BODY).is_some() && rt.find(keys::SKILLS).is_none(), "in place of the list");
    click(&mut rt, keys::GUIDE_BACK);
    assert_eq!(rt.state.guide(session), None);
    assert!(rt.find(&keys::skill_row(0)).is_some(), "the list is back");
}

#[test]
fn the_guide_shows_as_markdown_and_each_session_keeps_its_own() {
    let mut rt = scene("guide");
    let session = rt.state.selected;
    assert!(matches!(rt.state.guide(session).map(|g| &g.text), Some(GuideText::Ready(_))));
    assert!(rt.find(keys::GUIDE_TITLE).is_some() && rt.find(keys::GUIDE_BACK).is_some());
    rt.update(|s, _| {
        s.new_session();
    });
    settle(&mut rt);
    assert!(rt.find(keys::GUIDE_BODY).is_none(), "another session shows its own list");
    rt.update(move |s, _| s.select(session));
    settle(&mut rt);
    assert!(rt.find(keys::GUIDE_BODY).is_some(), "and back, the guide it had open");
}

#[test]
fn the_skills_view_lists_what_the_selected_session_read() {
    let mut rt = scene("skills");
    assert_eq!(rt.state.inspector, Inspector::Skills);
    for i in 0..3 {
        assert!(rt.find(&keys::skill_row(i)).is_some(), "row {i}");
    }
    let last = rt.state.loaded_skills(rt.state.selected)[0].at.clone();
    click(&mut rt, &keys::skill_row(0));
    assert!(rt.state.open_tools.contains(&last.1), "a press goes to where it was read");

    // Another session, which read none.
    rt.update(|s, _| {
        s.new_session();
    });
    settle(&mut rt);
    assert!(rt.find(keys::SKILLS_EMPTY).is_some(), "it says none were read");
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
    let rt = scene("tools");
    assert!(rt.find(&keys::loaded_skills(rt.state.selected)).is_none());
}

/// The agent of the `agent-skills` scene that read skills.
fn reader(rt: &Runtime<KrampstaApp>) -> krampsta_core::SessionId {
    rt.state.agent_sessions().iter().map(|x| x.id).find(|id| !rt.state.loaded_skills(*id).is_empty()).unwrap()
}

#[test]
fn a_card_opens_the_skills_of_its_agent_and_one_goes_to_its_conversation() {
    let mut rt = scene("agent-skills");
    let id = reader(&rt);
    assert_eq!(rt.state.loaded_skills(id).len(), 2);
    // Closed with a press outside, and opened again from the card's button.
    rt.pointer_down(1100.0, 760.0);
    rt.pointer_up(1100.0, 760.0);
    settle(&mut rt);
    assert!(rt.find(&keys::loaded_skill(0)).is_none());
    click(&mut rt, &keys::loaded_skills(id));
    let read = rt.state.loaded_skills(id)[1].at.clone();
    click(&mut rt, &keys::loaded_skill(1));
    assert!(!rt.state.agents_shown());
    assert_eq!(rt.state.selected, id);
    assert!(in_view(&rt, &keys::tool(&read.1)), "where it was read is in sight");
}

#[test]
fn asking_again_from_a_card_writes_on_the_card() {
    let mut rt = scene("agent-skills");
    let id = reader(&rt);
    rt.update(|s, _| s.ask_skill_again(id, "changelog", ".agents/skills/changelog/SKILL.md"));
    settle(&mut rt);
    assert!(rt.state.agents_shown());
    assert_eq!(rt.state.draft_of(id).text, "", "the composer's draft stays as it was");
    let texts: Vec<String> = rt.elements().iter().filter_map(|e| e.text.clone()).collect();
    assert!(texts.iter().any(|t| t.starts_with("Read the changelog skill again")), "{texts:?}");
}

#[test]
fn a_guide_opened_from_a_card_leaves_the_agents_in_view() {
    let mut rt = scene("agent-skills");
    click(&mut rt, &keys::loaded_skill_guide(0));
    assert!(rt.state.agents_shown());
}
