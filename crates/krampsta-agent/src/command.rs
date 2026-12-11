//! A command the user runs themselves from the composer (`!cargo test`): no model, one
//! `run_command` call, framed as a run by [`AgentHost::start_command`](crate::AgentHost::start_command)
//! so its card, its live output, stopping it and the queue work as for the agent's. Its output
//! goes back to the model with the rest of the conversation, after the user's `!` message,
//! and [`NOTE`] tells the model whose command it was.
//!
//! Every `run_command` result, the agent's or the user's, ends with [`ending`]: how the command
//! ended and how confined it ran. The model reads it there, and the card reads it back with
//! [`ended`] (the UI doesn't know `krampsta-tools`).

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

/// How confined a command ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confinement {
    /// Every restriction asked for holds.
    Full,
    /// The system enforces only part of it (an older Landlock).
    Partial,
    /// The system can't confine it; it ran without.
    Unavailable,
    /// The user turned the sandbox off, or this system has none.
    Off,
}

impl Confinement {
    const ALL: [Confinement; 4] = [Confinement::Full, Confinement::Partial, Confinement::Unavailable, Confinement::Off];

    /// As `commands.log` writes it.
    pub fn describe(&self) -> &'static str {
        match self {
            Confinement::Full => "on",
            Confinement::Partial => "partial",
            Confinement::Unavailable => "unavailable on this system",
            Confinement::Off => "off",
        }
    }

    /// What a result says of it, after how the command ended; nothing when the sandbox is off.
    fn note(self) -> Option<&'static str> {
        match self {
            Confinement::Full => Some("sandboxed"),
            Confinement::Partial => Some("partly sandboxed"),
            Confinement::Unavailable => Some("not sandboxed: this system couldn't confine it"),
            Confinement::Off => None,
        }
    }
}

/// The last line of a command's result: `(Command exit code 0; sandboxed.)`.
pub fn ending(outcome: &str, confinement: Confinement) -> String {
    match confinement.note() {
        Some(note) => format!("(Command {outcome}; {note}.)"),
        None => format!("(Command {outcome}.)"),
    }
}

/// A command's result, read back: what it printed, how it ended and how confined it ran.
#[derive(Debug, PartialEq, Eq)]
pub struct Ended<'a> {
    pub printed: &'a str,
    pub outcome: &'a str,
    pub confinement: Confinement,
}

/// `result` read back, if it ends as [`ending`] writes it (a command that couldn't start
/// doesn't). Results saved before the sandbox note read as [`Confinement::Off`].
pub fn ended(result: &str) -> Option<Ended<'_>> {
    const OPEN: &str = "(Command ";
    let body = result.trim_end().strip_suffix(".)")?;
    let at = body.rfind(OPEN).filter(|&i| i == 0 || body[..i].ends_with('\n'))?;
    let (outcome, confinement) = match body[at + OPEN.len()..].split_once("; ") {
        Some((outcome, note)) => (outcome, Confinement::ALL.into_iter().find(|c| c.note() == Some(note))?),
        None => (&body[at + OPEN.len()..], Confinement::Off),
    };
    Some(Ended { printed: result[..at].trim_end_matches('\n'), outcome, confinement })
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
    use super::{Confinement, Ended, ended, ending, parse};

    #[test]
    fn a_result_reads_back_what_it_printed_how_it_ended_and_how_confined() {
        for confinement in Confinement::ALL {
            let result = format!("hola\n\n{}", ending("exit code 0", confinement));
            let read = ended(&result).unwrap();
            assert_eq!(read, Ended { printed: "hola", outcome: "exit code 0", confinement }, "{result}");
        }
        assert_eq!(ending("exit code 1", Confinement::Full), "(Command exit code 1; sandboxed.)");
        assert_eq!(ending("exit code 1", Confinement::Off), "(Command exit code 1.)", "off says nothing");
        let silent = ended("\n\n(Command exit code 0; sandboxed.)").unwrap();
        assert_eq!((silent.printed, silent.confinement), ("", Confinement::Full));
        assert_eq!(
            ended("(Command timed out after 5 s and was stopped.)").unwrap().outcome,
            "timed out after 5 s and was stopped"
        );
    }

    #[test]
    fn a_result_that_does_not_end_like_a_command_is_not_read() {
        assert_eq!(ended("the command could not start: not found"), None);
        assert_eq!(ended("see (Command exit code 0.)"), None, "not on a line of its own");
        assert_eq!(ended("x\n(Command exit code 0; magic.)"), None, "an unknown note");
    }

    #[test]
    fn a_command_is_a_bang_then_something_to_run() {
        assert_eq!(parse("!cargo test"), Some("cargo test"));
        assert_eq!(parse("  ! git status  "), Some("git status"));
        assert_eq!(parse("!"), None);
        assert_eq!(parse("!   "), None);
        assert_eq!(parse("run !this"), None);
    }
}
