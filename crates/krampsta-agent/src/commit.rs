//! A commit message for the "Git" view, written by the engine the user picked: a hidden request
//! ([`crate::hidden::ask`]) given what [`crate::Toolbox::commit_context`] reads (the diff, the new
//! files, the recent subjects).

use std::sync::Arc;

use krampsta_core::Usage;

use crate::CancellationToken;
use crate::engine::{AgentEngine, AgentError};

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
    let (text, usage) = crate::hidden::ask(engine, handle, COMMIT_PROMPT, context, cancel).await?;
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
