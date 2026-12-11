#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A question from the agent answered as a person would: an option clicked, or an answer of
//! their own written and sent with Enter; the answered card in the conversation.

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
fn an_option_answers_the_question_and_the_dialog_goes() {
    let mut rt = scene("question");
    assert!(rt.find(keys::QUESTION_TEXT).is_some());
    assert!(rt.state.current().is_some_and(|x| rt.state.questioned_in(x)));
    click(&mut rt, &keys::question_option(1));
    assert!(rt.state.questions.waiting.is_empty(), "answered");
    assert!(rt.find(keys::QUESTION).is_none());
}

#[test]
fn an_answer_of_their_own_goes_with_enter() {
    let mut rt = scene("question");
    click(&mut rt, keys::QUESTION_FIELD);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(rt.state.questions.waiting.len(), 1, "an empty answer isn't sent");
    rt.ime(Ime::Commit("Behind a feature flag".into()));
    settle(&mut rt);
    rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
    settle(&mut rt);
    assert!(rt.state.questions.waiting.is_empty(), "answered");
    assert!(rt.find(keys::QUESTION).is_none());
}

#[test]
fn skip_closes_the_question() {
    let mut rt = scene("question");
    click(&mut rt, keys::QUESTION_SKIP);
    assert!(rt.state.questions.waiting.is_empty());
}

#[test]
fn the_answered_card_shows_the_question_and_the_answer() {
    let rt = scene("question-answered");
    let card = keys::question_card(&krampsta_core::ToolCallId("scene-question-answered".into()));
    assert!(rt.find(&card).is_some());
    assert!(rt.find(keys::QUESTION).is_none(), "nothing waits");
}
