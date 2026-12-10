#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The context ring beside the composer: it shows how much of the context the conversation
//! takes, and opens a menu with the context, the prompt cache and the tokens, from which the
//! conversation is summed up now with the (simulated) engine.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::MessageRole;
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
}

fn click(rt: &mut Runtime<KrampstaApp>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no element keyed {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn shown(rt: &Runtime<KrampstaApp>, key: &str) -> bool {
    rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn the_ring_opens_a_menu_that_sums_the_conversation_up_and_keeps_the_last_turn() {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    let id = state.new_session();
    let x = state.sessions.iter_mut().find(|s| s.id == id).unwrap();
    for n in 0..3 {
        x.push_message(MessageRole::User, format!("question {n}"));
        // Long enough for the ring to show (from 1 %).
        x.push_message(MessageRole::Assistant, format!("answer {n}: {}", "x".repeat(2_000)));
    }
    state.select(id);
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    assert!(shown(&rt, keys::CONTEXT), "a conversation shows its ring");

    assert!(!shown(&rt, keys::CONTEXT_COMPACT), "the menu starts closed");
    click(&mut rt, keys::CONTEXT);
    assert!(shown(&rt, keys::CONTEXT_COMPACT), "pressing the ring opens its menu");
    assert!(
        rt.state.session(id).unwrap().messages.iter().all(|m| m.role != MessageRole::Summary),
        "opening sums nothing up"
    );
    click(&mut rt, keys::CONTEXT_COMPACT);
    assert!(!shown(&rt, keys::CONTEXT_COMPACT), "summing up closes it");
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.session(id).unwrap().status.is_running() {
        assert!(Instant::now() < deadline, "the summary never came");
        rt.update_if(|s, _| s.pump());
        std::thread::sleep(Duration::from_millis(2));
    }
    let roles: Vec<MessageRole> = rt.state.session(id).unwrap().messages.iter().map(|m| m.role).collect();
    let summary = roles.iter().position(|r| *r == MessageRole::Summary).expect("a summary went in");
    assert_eq!(&roles[summary + 1..], [MessageRole::User, MessageRole::Assistant], "before the last turn");
    assert_eq!(roles.len(), 7, "every message stays, and no new turn is added");
}
