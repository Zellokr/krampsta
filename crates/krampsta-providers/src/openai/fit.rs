//! Summing up a Chat Completions run that no longer fits the model's context
//! ([`crate::context`]): what goes in the summary and what stays.

use std::borrow::Cow;
use std::sync::Arc;

use krampsta_agent::{AgentEngine, AgentError, RunContext, compact};
use krampsta_core::MessageId;

use super::{OpenAiEngine, WireMessage};
use crate::context::{BYTES_PER_TOKEN, Transcript};
use crate::steps::HISTORY_BUDGET;

pub(super) fn bytes(messages: &[WireMessage<'_>]) -> usize {
    messages.iter().map(WireMessage::estimated_bytes).sum()
}

/// Sums up the run so far to fit the model's context ([`compact::during_run`]): everything but
/// the instructions, the prompt and, when it is small, the last step, which stay as they are.
/// The summary goes in the prompt's message, after the request and [`PROGRESS`].
/// `false` when there is nothing to sum up yet or the summary failed: `messages` is unchanged.
pub(super) async fn fit<'a>(
    engine: &Arc<OpenAiEngine>,
    ctx: &RunContext,
    messages: &mut Vec<WireMessage<'a>>,
    before: MessageId,
    window: Option<u64>,
) -> Result<bool, AgentError> {
    // The instructions lead: the engine put them first.
    let head = usize::from(messages.first().is_some_and(|m| m.role == "system"));
    let Some(prompt) = messages.iter().rposition(|m| m.role == "user") else { return Ok(false) };
    let room =
        window.map_or(HISTORY_BUDGET, |w| usize::try_from(w).unwrap_or(usize::MAX).saturating_mul(BYTES_PER_TOKEN));
    // The model goes on from the last step's exact results, unless they are what overflows.
    let kept = messages
        .iter()
        .rposition(|m| m.role == "assistant")
        .filter(|&at| at > prompt && bytes(&messages[at..]) <= room / 4)
        // …and unless it is all the run did: then there would be nothing else to sum up.
        .filter(|&at| messages[head..at].iter().any(|m| matches!(m.role, "assistant" | "tool")))
        .unwrap_or(messages.len());
    let mut notes = Transcript::default();
    let mut worth = false;
    for (at, m) in messages.iter().enumerate().take(kept).skip(head) {
        let text = m.content.as_deref().unwrap_or_default();
        match m.role {
            "system" => notes.push("Earlier summary", text),
            // The request itself, whole whatever the cut, and what an earlier summary of this
            // run said it had done.
            "user" if at == prompt => {
                let (asked, done) = text.split_once(PROGRESS).unwrap_or((text, ""));
                notes.pin(asked);
                notes.push("Earlier summary", done);
            }
            "user" => notes.push("User", text),
            "tool" => notes.result(text),
            _ => {
                notes.push("Krampsta", text);
                for call in &m.tool_calls {
                    notes.push("Tool call", &format!("{} {}", call.function.name, call.function.arguments));
                }
            }
        }
        worth |= matches!(m.role, "assistant" | "tool");
    }
    if !worth || notes.is_empty() {
        return Ok(false);
    }
    let max = compact::TRANSCRIPT_MAX.min(room / 2);
    let engine: Arc<dyn AgentEngine> = engine.clone();
    let Some(summary) = compact::during_run(engine, ctx, notes.finish(max), before).await? else { return Ok(false) };
    let kept = messages.split_off(kept);
    let mut prompt = std::mem::take(&mut messages[prompt]);
    messages.truncate(head);
    // The request, then what was done for it: put before it, the summary had a model start the
    // request over after each one (8 files read 28 times).
    let asked = prompt.content.as_deref().unwrap_or_default();
    let asked = asked.split_once(PROGRESS).map_or(asked, |(asked, _)| asked);
    prompt.content = Some(Cow::Owned(format!("{asked}{PROGRESS}{summary}")));
    messages.push(prompt);
    messages.extend(kept);
    Ok(true)
}

/// What follows the request once part of its run is summed up: the summary comes after it.
pub(super) const PROGRESS: &str = "\n\n[Krampsta: the context filled up partway through this request, so what was \
done for it so far, and the conversation before it, is summed up below. Carry on from where the summary leaves off: \
don't redo the steps it gives as done.]\n\n";
