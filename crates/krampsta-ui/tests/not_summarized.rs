#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A long conversation that can't be summed up: the run goes on, and the line under the composer
//! says the model may not see its oldest turns, until the next run starts.

use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::compact::COMPACT_AT;
use krampsta_agent::{MockCatalog, MockConfig};
use krampsta_core::{AgentStatus, MessageRole};
use krampsta_ui::{KrampstaApp, app, keys};
use rune::{Env, Runtime};

fn settle(rt: &mut Runtime<KrampstaApp>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn hint(rt: &Runtime<KrampstaApp>) -> String {
    rt.elements().iter().find(|e| e.key.as_deref() == Some(keys::COMPOSER_HINT)).and_then(|e| e.text.clone()).unwrap()
}

/// Sends `text` in the selected session and runs the host until the run ends.
fn send(rt: &mut Runtime<KrampstaApp>, text: &str) {
    rt.update(|s, _| {
        s.set_draft(text);
        s.submit();
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while rt.state.current().is_some_and(|s| s.status.is_running()) {
        assert!(Instant::now() < deadline, "the agent never finished");
        rt.update_if(|s, _| s.pump());
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(2));
    }
    settle(rt);
}

/// A session of `turns` long question-and-answer pairs that the mock can't sum up (one answer
/// holds `/fail-summary`): 20 are past the point where it is summed up, 30 past what is sent.
fn conversation(turns: usize) -> Runtime<KrampstaApp> {
    let mut state = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
    state.new_session();
    let session = &mut state.sessions[0];
    for n in 0..turns {
        session.push_message(MessageRole::User, format!("question {n} {}", "q".repeat(COMPACT_AT / 16)));
        let marker = if n == turns - 3 { " /fail-summary" } else { "" };
        session.push_message(MessageRole::Assistant, format!("answer {n}{marker}"));
    }
    let mut rt = Runtime::new(state, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

#[test]
fn a_summary_that_fails_is_told_under_the_composer_until_the_next_run() {
    let mut rt = conversation(20);

    send(&mut rt, "go on");
    assert_eq!(rt.state.current().unwrap().status, AgentStatus::Completed, "the run goes on");
    let said = hint(&rt);
    assert!(said.starts_with("The conversation couldn't be summed up. Nothing is left out yet"), "{said}");
    assert!(said.contains("/fail-summary"), "with the reason: {said}");
    assert!(
        !rt.state.current().unwrap().messages.iter().any(|m| m.role == MessageRole::System),
        "the note for the model isn't kept in the conversation"
    );

    // Another session doesn't show it.
    let first = rt.state.selected;
    rt.update(|s, _| {
        s.new_session();
    });
    settle(&mut rt);
    assert!(!hint(&rt).contains("oldest turns"));

    // The next run that sums up starts without it.
    rt.update(|s, _| s.select(first));
    rt.update(|s, _| {
        let x = s.sessions.iter_mut().find(|x| x.id == first).unwrap();
        x.messages.iter_mut().for_each(|m| m.content = m.content.replace(" /fail-summary", ""));
    });
    send(&mut rt, "and now");
    assert!(!hint(&rt).contains("oldest turns"), "{}", hint(&rt));
}

#[test]
fn past_what_is_sent_it_says_the_oldest_turns_may_be_left_out() {
    let mut rt = conversation(30);
    send(&mut rt, "go on");
    let said = hint(&rt);
    assert!(said.starts_with("The model may not see this conversation's oldest turns"), "{said}");
    assert!(said.contains("/fail-summary"), "with the reason: {said}");
}
