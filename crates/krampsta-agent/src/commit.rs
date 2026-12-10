//! A commit message for the "Git" view, written by the engine the user picked: a hidden request
//! with no tools and no session, as [`crate::compact::summarize`] makes, given what
//! [`crate::Toolbox::commit_context`] reads (the diff, the new files, the recent subjects).

use std::sync::Arc;

use krampsta_core::{AgentEvent, Message, MessageId, MessageRole, RunId, SessionId, Usage};

use crate::CancellationToken;
use crate::engine::{AgentEngine, AgentError, RunContext, RunRequest};

/// The instructions of the hidden request.
pub const COMMIT_PROMPT: &str = "Write the git commit message for the changes below. Follow the style of \
the recent commit subjects if they are shown (language, tense, prefixes, length); otherwise write a short \
imperative subject line of at most 72 characters. If the change needs explaining, add a blank line and a short \
body, wrapped at 72 columns, saying what changed and why, never how the diff looks. Reply with the message \
only: no quotes, no code fence, no commentary.";

/// Asks `engine` for a commit message for `context`. Its text, cleaned of a fence or quotes the
/// model may have put around it anyway, and the tokens the request used (no session counts them).
pub async fn propose(
    engine: Arc<dyn AgentEngine>,
    handle: &tokio::runtime::Handle,
    context: String,
    cancel: CancellationToken,
) -> Result<(String, Usage), AgentError> {
    let (events, received) = std::sync::mpsc::channel();
    let (session, run) = (SessionId(0), RunId(0));
    let ctx =
        RunContext::new(session, run, events, Arc::new(|| {}), cancel, None, Default::default(), Default::default());
    let history =
        vec![Message::new(MessageId(0), MessageRole::System, COMMIT_PROMPT), Message::user(MessageId(1), context)];
    let request = RunRequest { session, run, history, effort: None };
    // Its own task: a panic in the engine is an error here.
    let result = match handle.spawn(engine.run(request, ctx.clone())).await {
        Ok(result) => result,
        Err(join) => Err(AgentError::Provider(format!("engine task ended abnormally: {join}"))),
    };
    let (mut text, mut usage) = (String::new(), Usage::default());
    for event in received.try_iter() {
        match event.event {
            AgentEvent::TextDelta { text: delta, .. } => text.push_str(&delta),
            AgentEvent::Usage { usage: used, .. } => usage += used,
            _ => {}
        }
    }
    result?;
    ctx.check_cancelled()?;
    let message = clean(&text);
    if message.is_empty() {
        return Err(AgentError::Provider("the model wrote no commit message".into()));
    }
    Ok((message, usage))
}

/// `reply` without a code fence or quotes around it, and without trailing spaces on its lines.
pub fn clean(reply: &str) -> String {
    let mut text = reply.trim();
    if let Some(inner) = text.strip_prefix("```") {
        // The fence's first line may name a language.
        let inner = inner.split_once('\n').map_or("", |(_, rest)| rest);
        text = inner.trim_end().strip_suffix("```").unwrap_or(inner).trim();
    }
    for quote in ['"', '\'', '`'] {
        if text.len() > 1
            && text.starts_with(quote)
            && text.ends_with(quote)
            && !text[1..text.len() - 1].contains(quote)
        {
            text = text[1..text.len() - 1].trim();
        }
    }
    text.lines().map(str::trim_end).collect::<Vec<_>>().join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fence_or_quotes_around_the_message_go() {
        assert_eq!(clean("  Add retry jitter  \n"), "Add retry jitter");
        assert_eq!(
            clean("```text\nAdd retry jitter\n\nSpread the retries.   \n```"),
            "Add retry jitter\n\nSpread the retries."
        );
        assert_eq!(clean("\"Add retry jitter\""), "Add retry jitter");
        assert_eq!(clean("Fix `parse` on empty input"), "Fix `parse` on empty input", "inner quotes stay");
    }
}
