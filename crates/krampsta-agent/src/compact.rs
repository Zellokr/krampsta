//! Summing up a long conversation before a run, so the model keeps its gist instead of the
//! engines dropping whole turns to fit [`HISTORY_BUDGET`].
//!
//! Before each run the host asks [`due`]: once what the engines would send passes
//! [`COMPACT_AT`], everything before the last [`KEEP_TURNS`] turns goes, as a transcript, to a
//! hidden request to the same engine without tools ([`summarize`]). Its reply becomes a
//! [`MessageRole::Summary`] ([`AgentEvent::Compacted`]), which the engines send instead of what
//! it covers ([`replay::start`]). The user still sees every message, and the chat marks where
//! the summary begins. A summary that fails leaves the run as it was: the engines trim.

use std::sync::Arc;

use krampsta_core::{AgentEvent, Message, MessageId, MessageRole};

use crate::engine::{AgentEngine, AgentError, RunContext, RunRequest};
use crate::replay::{self, HISTORY_BUDGET};

/// What the engines would send past which the conversation is summed up: room is left for the
/// run's own tool traffic.
pub const COMPACT_AT: usize = HISTORY_BUDGET * 3 / 4;
/// Turns before the current one that stay whole after a summary: the model keeps the exact
/// words of what it was just told.
pub const KEEP_TURNS: usize = 1;
/// The most of the transcript a summary request sends; its oldest part goes past it.
pub const TRANSCRIPT_MAX: usize = COMPACT_AT;

/// The instructions of the hidden request.
pub const SUMMARY_PROMPT: &str = "Sum up the conversation below between a user and Krampsta, a coding agent \
working in the user's project, so Krampsta can carry on without it. Keep: what the user wants and any \
decisions or preferences they stated; what was done and what was found, with the exact paths, names, commands \
and errors that matter; changes proposed and whether they were accepted; what is still open. Leave out \
greetings and anything the work no longer needs. Write it as plain notes, in the language of the conversation, \
in at most about 400 words. Don't answer or continue the conversation: only sum it up. Use only what it shows: \
never write tool calls, results or file contents it doesn't have.";

/// How the conversation goes to the summary request: between markers, then the ask again, so a
/// model that tends to carry on a transcript ("Tool call: …", "Result: …") sums it up instead
/// (one did, inventing the results of reads it never made).
fn summary_request(transcript: &str) -> String {
    format!(
        "<conversation>\n{transcript}\n</conversation>\n\nWrite the summary of the conversation above now, as \
         notes. Only what it shows: no new tool calls, no results it doesn't contain."
    )
}

/// The message the summary goes in before (the first one kept whole), when the conversation is
/// long enough to sum up and has something before the kept turns to sum up.
pub fn due(history: &[Message]) -> Option<MessageId> {
    if replay::estimated_bytes(history) < COMPACT_AT {
        return None;
    }
    // The current prompt and the kept turns before it.
    kept_from(history, KEEP_TURNS)
}

/// Where a summary the user asks for now goes in (`AgentHost::compact`): before the last
/// [`KEEP_TURNS`] turns, however short the conversation, if anything precedes them.
pub fn now(history: &[Message]) -> Option<MessageId> {
    // No prompt waits: the last turns are all kept ones.
    kept_from(history, KEEP_TURNS.saturating_sub(1))
}

/// The message before which a summary goes, keeping the user's last `skip` + 1 messages (and
/// what follows them) whole, when something to sum up precedes them.
fn kept_from(history: &[Message], skip: usize) -> Option<MessageId> {
    let from = replay::start(history);
    let before = history
        .iter()
        .enumerate()
        .skip(from)
        .filter(|(_, m)| m.role == MessageRole::User)
        .map(|(index, _)| index)
        .rev()
        .nth(skip)?;
    let something = history[from..before].iter().any(|m| matches!(m.role, MessageRole::User | MessageRole::Assistant));
    something.then(|| history[before].id)
}

/// The conversation up to `before`, from the last summary on, as text for the summary request:
/// tools' results as an older turn would send them, the newest part if it is too long.
pub fn transcript(history: &[Message], before: MessageId) -> String {
    let from = replay::start(history);
    let end = history.iter().position(|m| m.id == before).unwrap_or(history.len());
    let mut out = String::new();
    for m in &history[from.min(end)..end] {
        match m.role {
            MessageRole::Summary => push(&mut out, "Earlier summary", &m.content),
            MessageRole::User => push(&mut out, "User", &m.content),
            MessageRole::Assistant => {
                for r in replay::calls(m, replay::RECENT_TURNS + 1, &replay::Guides::default()) {
                    let call = format!("{} {}\n→ {}", r.call.name, r.arguments, r.output);
                    push(&mut out, "Tool call", &call);
                }
                if !m.content.is_empty() {
                    push(&mut out, "Krampsta", &m.content);
                }
            }
            MessageRole::System | MessageRole::Tool => {}
        }
    }
    if out.len() > TRANSCRIPT_MAX {
        let mut cut = out.len() - TRANSCRIPT_MAX;
        while !out.is_char_boundary(cut) {
            cut += 1;
        }
        out.replace_range(..cut, "[the oldest part of the conversation is left out]\n");
    }
    out
}

fn push(out: &mut String, who: &str, text: &str) {
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(who);
    out.push_str(": ");
    out.push_str(text);
}

/// Asks `engine`, with no tools and no audience, to sum up `transcript`. Its token counts go to
/// `ctx`'s run; its text and reasoning go nowhere else.
pub async fn summarize(
    engine: Arc<dyn AgentEngine>,
    ctx: &RunContext,
    handle: &tokio::runtime::Handle,
    transcript: String,
) -> Result<String, AgentError> {
    let (events, received) = std::sync::mpsc::channel();
    let hidden = RunContext::new(
        ctx.session(),
        ctx.run(),
        events,
        Arc::new(|| {}),
        ctx.cancellation().child_token(),
        None,
        Default::default(),
        // Its own: what the user writes meanwhile is for the run, not for the summary.
        Default::default(),
    );
    let history = vec![
        Message::new(MessageId(0), MessageRole::System, SUMMARY_PROMPT),
        Message::user(MessageId(1), summary_request(&transcript)),
    ];
    let request = RunRequest { session: ctx.session(), run: ctx.run(), history, effort: None };
    // Its own task, as the run's: a panic in the engine is an error here, not a lost run.
    let result = match handle.spawn(engine.run(request, hidden)).await {
        Ok(result) => result,
        Err(join) => Err(AgentError::Provider(format!("engine task ended abnormally: {join}"))),
    };
    let mut summary = String::new();
    for event in received.try_iter() {
        match event.event {
            AgentEvent::TextDelta { text, .. } => summary.push_str(&text),
            AgentEvent::Usage { usage, .. } => ctx.usage(usage),
            _ => {}
        }
    }
    result?;
    ctx.check_cancelled()?;
    let summary = summary.trim();
    if summary.is_empty() {
        return Err(AgentError::Provider("the model wrote no summary".into()));
    }
    Ok(summary.to_owned())
}

/// What the model is told, before the prompt, when the conversation couldn't be summed up.
pub const NOT_SUMMARIZED_NOTE: &str = "[Krampsta: this conversation is long and couldn't be summed up, so its oldest \
turns may be left out of what you're sent. If you need something from earlier that you can't see, say so or ask \
the user, rather than guess.]";

/// Sums up `request`'s conversation if it is [`due`]: emits [`AgentEvent::Compacted`] and puts
/// the summary into the history the engine gets. A failed summary is reported and the run goes
/// on without it; only a cancellation stops it.
pub async fn before_run(
    engine: Arc<dyn AgentEngine>,
    mut request: RunRequest,
    ctx: &RunContext,
    handle: &tokio::runtime::Handle,
) -> Result<RunRequest, AgentError> {
    let Some(before) = due(&request.history) else { return Ok(request) };
    let text = transcript(&request.history, before);
    match summarize(engine, ctx, handle, text).await {
        Ok(summary) => {
            let at = request.history.iter().position(|m| m.id == before).unwrap_or(0);
            let message = Message::new(MessageId(u64::MAX), MessageRole::Summary, summary.clone());
            request.history.insert(at, message);
            ctx.emit(AgentEvent::Compacted { run: ctx.run(), summary, before });
            Ok(request)
        }
        Err(AgentError::Cancelled) => Err(AgentError::Cancelled),
        Err(_) if ctx.cancellation().is_cancelled() => Err(AgentError::Cancelled),
        Err(why) => {
            // The engines drop old turns only past the budget; summing up starts before it.
            let trimmed = replay::estimated_bytes(&request.history) > HISTORY_BUDGET;
            ctx.emit(AgentEvent::NotSummarized { run: ctx.run(), why: why.to_string(), trimmed });
            if !trimmed {
                return Ok(request);
            }
            // The model is told too, just before the prompt: what it doesn't see may matter.
            let at = request.history.iter().rposition(|m| m.role == MessageRole::User).unwrap_or(request.history.len());
            request.history.insert(at, Message::new(MessageId(u64::MAX - 1), MessageRole::System, NOT_SUMMARIZED_NOTE));
            Ok(request)
        }
    }
}

/// Sums up the conversation now, as the user asked (`AgentHost::compact`): everything before
/// the last [`KEEP_TURNS`] turns. Unlike [`before_run`], a failure ends the run with it.
pub async fn now_run(
    engine: Arc<dyn AgentEngine>,
    request: &RunRequest,
    ctx: &RunContext,
    handle: &tokio::runtime::Handle,
) -> Result<(), AgentError> {
    let Some(before) = now(&request.history) else {
        return Err(AgentError::Provider("there is nothing to sum up yet".into()));
    };
    let summary = summarize(engine, ctx, handle, transcript(&request.history, before)).await?;
    ctx.emit(AgentEvent::Compacted { run: ctx.run(), summary, before });
    Ok(())
}

/// Sums up, in the middle of a run, what an engine was about to send and no longer fits the
/// model's context: `transcript` is that conversation, its current turn's steps included. The
/// summary goes in the history just before `before` (the run's prompt) and is returned, for the
/// engine to carry on from it. A failed summary is reported and gives `None`: the engine goes on
/// as it would have; only a cancellation stops the run.
pub async fn during_run(
    engine: Arc<dyn AgentEngine>,
    ctx: &RunContext,
    transcript: String,
    before: MessageId,
) -> Result<Option<String>, AgentError> {
    let handle = tokio::runtime::Handle::current();
    match summarize(engine, ctx, &handle, transcript).await {
        Ok(summary) => {
            ctx.emit(AgentEvent::Compacted { run: ctx.run(), summary: summary.clone(), before });
            Ok(Some(summary))
        }
        Err(AgentError::Cancelled) => Err(AgentError::Cancelled),
        Err(_) if ctx.cancellation().is_cancelled() => Err(AgentError::Cancelled),
        Err(why) => {
            // The engine goes on with what it had: sent whole, or refused by the model (an error).
            ctx.emit(AgentEvent::NotSummarized { run: ctx.run(), why: why.to_string(), trimmed: false });
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use krampsta_core::{RunId, ToolCall, ToolCallId, ToolResult};

    use super::*;

    /// `turns` earlier question-and-answer pairs of `size` bytes each, then the current prompt.
    fn long(turns: u64, size: usize) -> Vec<Message> {
        let mut history = vec![Message::new(MessageId(0), MessageRole::System, "rules")];
        for n in 0..turns {
            history.push(Message::user(MessageId(2 * n + 1), format!("question {n} {}", "q".repeat(size))));
            let mut answer = Message::assistant(MessageId(2 * n + 2), RunId(n));
            answer.content = format!("answer {n}");
            history.push(answer);
        }
        history.push(Message::user(MessageId(2 * turns + 1), "now"));
        history
    }

    #[test]
    fn a_short_conversation_is_left_alone() {
        assert_eq!(due(&long(3, 1024)), None);
    }

    #[test]
    fn a_long_one_is_summed_up_before_the_last_turn() {
        let history = long(20, 8 * 1024);
        // The previous question (turn 19) stays whole.
        assert_eq!(due(&history), Some(MessageId(39)));
    }

    #[test]
    fn asked_for_now_it_keeps_the_last_turn_however_short() {
        let mut history = long(3, 10);
        // The answer to "now": that turn is the one kept.
        let mut answer = Message::assistant(MessageId(50), RunId(9));
        answer.content = "done".into();
        history.push(answer);
        assert_eq!(due(&history), None, "short: not by itself");
        assert_eq!(now(&history), Some(MessageId(7)), "before the last question");
        assert_eq!(now(&long(0, 10)), None, "one turn: nothing before it");
    }

    #[test]
    fn after_a_summary_only_what_follows_counts() {
        let mut history = long(20, 8 * 1024);
        // Just before the previous question: only the kept turn and the prompt follow it.
        history.insert(39, Message::new(MessageId(99), MessageRole::Summary, "done so far"));
        assert_eq!(due(&history), None);
        // However long the kept turn grows, there is nothing before it to sum up.
        history[40].content = "x".repeat(COMPACT_AT);
        assert_eq!(due(&history), None);
    }

    #[test]
    fn the_transcript_names_who_said_what_and_shortens_tools() {
        let mut history = long(2, 10);
        history[2].tool_calls.push(ToolCall {
            id: ToolCallId("c".into()),
            name: "read_file".into(),
            arguments: "{}".into(),
        });
        history[2].tool_results.push(ToolResult {
            call_id: ToolCallId("c".into()),
            output: "line\n".repeat(1000),
            is_error: false,
            image: None,
        });
        let text = transcript(&history, MessageId(3));
        assert!(text.starts_with("User: question 0"), "{text}");
        assert!(text.contains("Tool call: read_file {}\n→ line\n"));
        assert!(text.ends_with("Krampsta: answer 0"), "{text}");
        assert!(text.len() < 1024, "the tool's output is shortened: {}", text.len());
        assert!(!text.contains("rules"), "system messages aren't the conversation");
    }

    #[test]
    fn a_long_transcript_keeps_its_newest_part() {
        let history = long(40, 8 * 1024);
        let text = transcript(&history, MessageId(79));
        assert!(text.len() <= TRANSCRIPT_MAX + 64);
        assert!(text.starts_with("[the oldest part"));
        assert!(text.ends_with("answer 38"));
    }
}
