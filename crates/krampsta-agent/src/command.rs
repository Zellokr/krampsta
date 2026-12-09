//! A command the user runs themselves from the composer (`!cargo test`): no model, one
//! `run_command` call, framed as a run by [`AgentHost::start_command`](crate::AgentHost::start_command)
//! so its card, its live output, stopping it and the queue work as for the agent's. Its output
//! goes back to the model with the rest of the conversation, after the user's `!` message,
//! and [`NOTE`] tells the model whose command it was.

use std::sync::Arc;

use krampsta_core::{MessageRole, ToolCall, ToolCallId};

use crate::{AgentEngine, AgentError, BoxFuture, RunContext, RunRequest};

/// The tool a user's command runs through, the agent's own.
pub const TOOL: &str = "run_command";

/// What the model is told about these messages.
pub const NOTE: &str = "A user message that starts with `!` is a command the user ran themselves in the project; the \
run_command call right after it is theirs, not yours, and its output is there for you to use.";

/// The command in `text`, if it is one: `!` then something to run.
pub fn parse(text: &str) -> Option<&str> {
    let command = text.trim_start().strip_prefix('!')?.trim();
    (!command.is_empty()).then_some(command)
}

/// Runs the command in the request's last user message.
#[derive(Debug, Default)]
pub struct UserCommand;

impl AgentEngine for UserCommand {
    fn name(&self) -> &str {
        "command"
    }

    fn run(self: Arc<Self>, request: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            let asked = request.history.iter().rev().find(|m| m.role == MessageRole::User);
            let Some(command) = asked.and_then(|m| parse(&m.content)) else {
                return Err(AgentError::Provider("there is no command to run".into()));
            };
            let arguments = serde_json::json!({ "command": command }).to_string();
            let call = ToolCall { id: ToolCallId(format!("command-{}", request.run)), name: TOOL.into(), arguments };
            ctx.run_users_tool(call).await.map(|_| ())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn a_command_is_a_bang_then_something_to_run() {
        assert_eq!(parse("!cargo test"), Some("cargo test"));
        assert_eq!(parse("  ! git status  "), Some("git status"));
        assert_eq!(parse("!"), None);
        assert_eq!(parse("!   "), None);
        assert_eq!(parse("run !this"), None);
    }
}
