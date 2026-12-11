#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A long session's transcript is virtual: only the messages near the screen are built, and the
//! rest are still reached by key (the timeline's jumps), built when they are.

use std::time::Instant;

use krampsta_core::MessageRole;
use krampsta_ui::{KrampstaApp, app, keys, spec};
use rune::{Env, Runtime};

/// Messages after the `completed` scene's run, whose `list_files` card ends up far above them.
const MORE: usize = 2000;
/// Enough for the card to be far above the built rows, few enough for the timeline to show all
/// its steps.
const TO_SCROLL: usize = 60;

/// `completed`, then `more` messages: its tool card is the first step of the timeline.
fn long_session(more: usize) -> Runtime<KrampstaApp> {
    let spec = spec();
    let (_, stage) = spec.scenes.iter().find(|(n, _)| *n == "completed").unwrap();
    let mut state = (spec.init)();
    stage(&mut state);
    let session = state.sessions.iter_mut().find(|x| x.id == state.selected).unwrap();
    for i in 0..more {
        let (role, body) = if i % 2 == 0 {
            (MessageRole::User, format!("Question {i}: where does the parser keep its state?"))
        } else {
            (MessageRole::Assistant, format!("Answer {i}: in `Lexer`, rebuilt per file.\n\n- one\n- two"))
        };
        session.push_message(role, body);
    }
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

/// How many messages have their row built.
fn built(rt: &Runtime<KrampstaApp>) -> usize {
    rt.elements().iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("krampsta-message-"))).count()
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
fn a_long_session_builds_only_the_messages_near_the_screen() {
    let rt = long_session(MORE);
    let n = rt.state.current().unwrap().messages.len();
    let last = rt.state.current().unwrap().messages.last().unwrap().id;
    let rows = built(&rt);
    assert!(rows > 0 && rows < 120, "{rows} of {n} messages built");
    assert!(in_view(&rt, &keys::message(last)), "it opens on the latest");
}

#[test]
fn the_timeline_reaches_a_card_whose_message_was_never_built() {
    let mut rt = long_session(TO_SCROLL);
    let x = rt.state.current().unwrap();
    let reply = x.messages.iter().find(|m| !m.tool_calls.is_empty()).unwrap();
    let card = keys::tool(&reply.tool_calls[0].id);
    assert!(rt.elements().iter().all(|e| e.key.as_deref() != Some(&card)), "far up, not built");
    click(&mut rt, keys::TIMELINE);
    // The timeline opens on its latest steps: up to its first.
    let (x, y) = rt.find(keys::TIMELINE_LIST).unwrap();
    rt.wheel(x, y, 2_000.0);
    settle(&mut rt);
    click(&mut rt, &keys::timeline_step(1));
    assert!(rt.find(keys::TIMELINE_LIST).is_none(), "the step was pressed");
    assert!(in_view(&rt, &card), "the card's row was built and scrolled to");
}

/// How long a commit takes on a long session (`view` again and the layout of what changed), as
/// each streamed word or key typed costs one: `cargo test -p krampsta-ui --release --test
/// virtual_transcript -- --ignored --nocapture`.
#[test]
#[ignore = "a measure, not a check"]
fn measure_a_commit_on_a_long_session() {
    let mut rt = long_session(MORE);
    let started = Instant::now();
    let frames = 200;
    for _ in 0..frames {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
    let each = started.elapsed() / frames;
    println!("{} messages: {each:?} a commit", rt.state.current().unwrap().messages.len());
}
