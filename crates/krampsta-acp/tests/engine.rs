//! The ACP engine end to end: a real `AgentHost` runs it against the fake agent
//! (`krampsta-fake-acp`, a real process speaking ACP over its stdio), answering approvals as the
//! UI would.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use krampsta_acp::{AcpEngine, AgentConfig};
use krampsta_agent::{AgentHost, Decision, RunRequest};
use krampsta_core::{AgentEvent, Message, MessageId, SessionId};

fn host() -> AgentHost {
    let agent = AgentConfig {
        name: None,
        command: env!("CARGO_BIN_EXE_krampsta-fake-acp").into(),
        args: Vec::new(),
        env: Default::default(),
    };
    AgentHost::new(Arc::new(AcpEngine::new("Fake agent", agent)))
}

/// Runs `prompt` in `session` to its end, answering each approval with `decision` (and
/// cancelling right after the start when `cancel`). Every event the run reported.
fn run(host: &mut AgentHost, session: u64, prompt: &str, decision: Decision, cancel: bool) -> Vec<AgentEvent> {
    let run = host.next_run_id();
    let history = vec![Message::user(MessageId(1), prompt)];
    host.start(RunRequest { session: SessionId(session), run, history, effort: None, project: None }).unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut events: Vec<AgentEvent> = Vec::new();
    let mut cancelled = false;
    while !events.last().is_some_and(AgentEvent::is_terminal) {
        assert!(Instant::now() < deadline, "timed out: {events:?}");
        for e in host.drain() {
            if let AgentEvent::ApprovalRequested { run, call, .. } = &e.event {
                assert!(host.answer(*run, call, decision));
            }
            events.push(e.event);
        }
        if cancel && !cancelled && !events.is_empty() {
            thread::sleep(Duration::from_millis(200));
            host.cancel(run);
            cancelled = true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    events
}

fn text(events: &[AgentEvent]) -> String {
    events
        .iter()
        .filter_map(|e| if let AgentEvent::TextDelta { text, .. } = e { Some(text.as_str()) } else { None })
        .collect()
}

fn results(events: &[AgentEvent]) -> Vec<(String, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::ToolCallFinished { result, .. } => Some((result.output.clone(), result.is_error)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_session_keeps_its_agent_and_permissions_go_through_the_dialog() {
    let mut host = host();
    let first = run(&mut host, 1, "hello", Decision::Once, false);
    assert!(matches!(first.last(), Some(AgentEvent::Completed { .. })), "{first:?}");
    assert!(first.iter().any(|e| matches!(e, AgentEvent::ReasoningDelta { text, .. } if text == "thinking")));
    assert!(first.iter().any(|e| matches!(e, AgentEvent::ToolCallStarted { call, .. } if call.name == "Edit a.txt")));
    assert_eq!(results(&first), [("Done.".into(), false)], "allowed: the call completed");
    assert_eq!(text(&first), "\n\necho #1: hello");

    let second = run(&mut host, 1, "again", Decision::Deny, false);
    assert_eq!(text(&second), "\n\necho #2: again", "the same agent: it counts the session's prompts");
    assert_eq!(results(&second), [("Failed.".into(), true)], "refused: the call failed");

    let other = run(&mut host, 2, "hi", Decision::Yolo, false);
    assert_eq!(text(&other), "\n\necho #1: hi", "another session, another agent");
}

#[test]
fn a_plan_shows_as_an_update_plan_card() {
    let mut host = host();
    let events = run(&mut host, 1, "plan it", Decision::Once, false);
    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolCallStarted { call, .. } if call.name == "update_plan")));
    assert!(results(&events)[0].0.contains("1 of 2 steps done"));
}

#[test]
fn stopping_a_run_cancels_the_agents_turn() {
    let mut host = host();
    let events = run(&mut host, 1, "slow down", Decision::Once, true);
    assert!(matches!(events.last(), Some(AgentEvent::Cancelled { .. })), "{events:?}");
    // The agent took the cancel and goes on: the session still works.
    let next = run(&mut host, 1, "and now", Decision::Once, false);
    assert_eq!(text(&next), "\n\necho #2: and now");
}

#[test]
fn an_agent_that_dies_fails_the_run_and_the_next_run_starts_a_new_one() {
    let mut host = host();
    let events = run(&mut host, 1, "exit now", Decision::Once, false);
    match events.last() {
        Some(AgentEvent::Failed { error, .. }) => assert!(error.starts_with("provider error: Fake agent: "), "{error}"),
        other => panic!("expected a failure, got {other:?}"),
    }
    let next = run(&mut host, 1, "hello", Decision::Once, false);
    assert_eq!(text(&next), "\n\necho #1: hello", "a new agent, counting from one");
}
