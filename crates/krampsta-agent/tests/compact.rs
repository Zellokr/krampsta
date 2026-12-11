//! A long conversation is summed up before the run, through the host: a hidden request first,
//! then the run with the summary in place of what it covers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use krampsta_agent::compact::{COMPACT_AT, NOT_SUMMARIZED_NOTE, SUMMARY_PROMPT};
use krampsta_agent::{AgentEngine, AgentError, AgentHost, BoxFuture, RunContext, RunRequest};
use krampsta_core::{AgentEvent, Message, MessageId, MessageRole, RunId, SessionId, Usage};

/// Answers a summary request with `summary` (or fails it), anything else with "reply"; keeps
/// every request's history.
struct Recorder {
    summary: Result<&'static str, &'static str>,
    seen: Mutex<Vec<Vec<Message>>>,
}

impl AgentEngine for Recorder {
    fn name(&self) -> &str {
        "recorder"
    }

    fn run(self: Arc<Self>, request: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            let asks_summary = request.history.first().is_some_and(|m| m.content == SUMMARY_PROMPT);
            self.seen.lock().unwrap().push(request.history);
            ctx.usage(Usage::new(10, 1));
            match (asks_summary, self.summary) {
                (true, Ok(summary)) => ctx.text(summary),
                (true, Err(why)) => return Err(AgentError::Provider(why.into())),
                (false, _) => ctx.text("reply"),
            }
            Ok(())
        })
    }
}

fn long_history() -> Vec<Message> {
    history_of(20)
}

/// `turns` question-and-answer pairs of `COMPACT_AT / 16` bytes each, then the prompt: 20 are past
/// the point where the conversation is summed up, but not past what the engines send.
fn history_of(turns: u64) -> Vec<Message> {
    let mut history = Vec::new();
    for n in 0..turns {
        history.push(Message::user(MessageId(2 * n + 1), format!("question {n} {}", "q".repeat(COMPACT_AT / 16))));
        let mut answer = Message::assistant(MessageId(2 * n + 2), RunId(n));
        answer.content = format!("answer {n}");
        history.push(answer);
    }
    history.push(Message::user(MessageId(2 * turns + 1), "now"));
    history
}

fn run(engine: Arc<Recorder>) -> Vec<AgentEvent> {
    run_with(engine, long_history())
}

fn run_with(engine: Arc<Recorder>, history: Vec<Message>) -> Vec<AgentEvent> {
    let mut host = AgentHost::new(engine);
    let run = host.next_run_id();
    host.start(RunRequest { session: SessionId(1), run, history, effort: None }, None).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut events = Vec::new();
    while !events.last().is_some_and(AgentEvent::is_terminal) {
        assert!(Instant::now() < deadline, "timed out: {events:?}");
        events.extend(host.drain().into_iter().map(|e| e.event));
        thread::sleep(Duration::from_millis(2));
    }
    events
}

#[test]
fn the_run_gets_the_summary_instead_of_what_it_covers() {
    let engine = Arc::new(Recorder { summary: Ok("We sped up the parser."), seen: Mutex::default() });
    let events = run(engine.clone());

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    let compacted: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Compacted { summary, before, .. } => Some((summary.as_str(), *before)),
            _ => None,
        })
        .collect();
    assert_eq!(compacted, [("We sped up the parser.", MessageId(39))], "the previous turn stays whole");
    let text: String = events
        .iter()
        .filter_map(|e| if let AgentEvent::TextDelta { text, .. } = e { Some(text.as_str()) } else { None })
        .collect();
    assert_eq!(text, "reply", "the summary's text isn't part of the reply");
    let usage = events.iter().filter(|e| matches!(e, AgentEvent::Usage { .. })).count();
    assert_eq!(usage, 2, "the summary's tokens count too");

    let seen = engine.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    let asked = &seen[0][1].content;
    assert!(asked.starts_with("<conversation>\n"), "the transcript between markers: {asked}");
    assert!(asked.contains("Krampsta: answer 18\n</conversation>"), "the transcript ends before the kept turn");
    assert!(asked.ends_with("no results it doesn't contain."), "then the ask again: {asked}");
    let run = &seen[1];
    let summary = run.iter().position(|m| m.role == MessageRole::Summary).unwrap();
    assert_eq!(run[summary].content, "We sped up the parser.");
    assert_eq!(run[summary + 1].id, MessageId(39));
}

fn told(events: &[AgentEvent]) -> Vec<(&str, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::NotSummarized { why, trimmed, .. } => Some((why.as_str(), *trimmed)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_failed_summary_short_of_the_budget_is_told_and_the_conversation_goes_whole() {
    let engine = Arc::new(Recorder { summary: Err("quota"), seen: Mutex::default() });
    let events = run(engine.clone());

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    assert!(!events.iter().any(|e| matches!(e, AgentEvent::Compacted { .. })));
    let told = told(&events);
    assert_eq!(told.len(), 1, "{events:?}");
    assert!(told[0].0.contains("quota") && !told[0].1, "nothing was left out: {told:?}");
    let seen = engine.seen.lock().unwrap();
    assert_eq!(seen[1], long_history(), "the conversation as it was, with no note about lost turns");
}

#[test]
fn a_failed_summary_past_the_budget_says_turns_are_left_out_and_tells_the_model() {
    let engine = Arc::new(Recorder { summary: Err("quota"), seen: Mutex::default() });
    let events = run_with(engine.clone(), history_of(30));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    assert_eq!(told(&events).iter().map(|(_, trimmed)| *trimmed).collect::<Vec<_>>(), [true]);
    let seen = engine.seen.lock().unwrap();
    let mut expected = history_of(30);
    let prompt = expected.len() - 1;
    expected.insert(prompt, Message::new(MessageId(u64::MAX - 1), MessageRole::System, NOT_SUMMARIZED_NOTE));
    assert_eq!(seen[1], expected, "the note just before the prompt");
}
