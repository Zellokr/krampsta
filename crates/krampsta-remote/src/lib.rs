//! Krampsta's remote protocol: what the app ([`ClientMsg`]) and a `krampsta-server` on another
//! machine ([`ServerMsg`]) say to each other. The server owns its sessions and runs their agents
//! there, on its folders and with its providers' keys; the app shows them and decides for the
//! person (approvals, questions, changes to write). `docs/remote.md` tells the whole of it.
//!
//! On the wire, one JSON object per line (`\n`), UTF-8, over whatever carries it: `ssh`'s pipes
//! to `krampsta-server stdio`, a local socket. The client speaks first ([`ClientMsg::Hello`]);
//! both sides check [`VERSION`].

mod asks;
mod follow;
pub mod machines;
mod messages;
mod wire;

use std::io::BufRead;

pub use messages::{ClientMsg, Decision, Folder, Kind, Level, Model, Provider, Selection, ServerMsg, SessionInfo};
use serde::Serialize;
use serde::de::DeserializeOwned;
pub use wire::{
    WireCall, WireChange, WireDayUsage, WireEvent, WireImage, WireMessage, WireModelUsage, WireResult, WireRole,
    WireSession, WireStatus, WireUsage,
};

/// The protocol's version: bumped when a side of an older one couldn't read a message.
/// Adding an optional field or a message the other side may ignore doesn't bump it.
pub const VERSION: u32 = 3;

/// The longest line read: a session's snapshot carries its images inline.
pub const MAX_LINE: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("a message was longer than {} MB", MAX_LINE / (1024 * 1024))]
    TooLong,
    #[error("a message couldn't be read: {0}")]
    Malformed(String),
    #[error("the other side speaks version {theirs} of the protocol and this one {ours}: update the older one")]
    Version { ours: u32, theirs: u32 },
    #[error("the connection failed: {0}")]
    Io(#[from] std::io::Error),
}

/// `message` as one line, its `\n` included.
pub fn encode(message: &impl Serialize) -> Result<String, ProtocolError> {
    let mut line = serde_json::to_string(message).map_err(|e| ProtocolError::Malformed(e.to_string()))?;
    line.push('\n');
    Ok(line)
}

/// The message on `line` (with or without its `\n`).
pub fn decode<T: DeserializeOwned>(line: &str) -> Result<T, ProtocolError> {
    if line.len() > MAX_LINE {
        return Err(ProtocolError::TooLong);
    }
    serde_json::from_str(line.trim_end_matches(['\n', '\r'])).map_err(|e| ProtocolError::Malformed(e.to_string()))
}

/// The next message from `reader`, or `None` when the other side closed. Reads at most
/// [`MAX_LINE`] bytes; blank lines are skipped.
pub fn read<T: DeserializeOwned>(reader: &mut impl BufRead) -> Result<Option<T>, ProtocolError> {
    loop {
        let mut line = Vec::new();
        let read = std::io::Read::take(&mut *reader, MAX_LINE as u64 + 1).read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(None);
        }
        if line.len() > MAX_LINE {
            return Err(ProtocolError::TooLong);
        }
        let text = std::str::from_utf8(&line).map_err(|_| ProtocolError::Malformed("not UTF-8".into()))?;
        if text.trim().is_empty() {
            continue;
        }
        return decode(text).map(Some);
    }
}

/// Whether the other side's hello can be spoken to.
pub fn check_version(theirs: u32) -> Result<(), ProtocolError> {
    if theirs == VERSION { Ok(()) } else { Err(ProtocolError::Version { ours: VERSION, theirs }) }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use krampsta_core::{
        AgentEvent, FileChange, MessageId, RunId, Session, SessionId, ToolCall, ToolCallId, ToolImage, ToolResult,
        Usage, WritingCall,
    };

    use super::*;

    fn every_event(run: RunId) -> Vec<AgentEvent> {
        let call = ToolCallId("call_1".into());
        vec![
            AgentEvent::Started { run },
            AgentEvent::ReasoningDelta { run, text: "Looking at the tests.".into() },
            AgentEvent::TextDelta { run, text: "Running them.\n".into() },
            AgentEvent::ToolCallWriting {
                run,
                call: WritingCall { name: "run_command".into(), about: Some("cargo test".into()), bytes: 24 },
            },
            AgentEvent::ToolCallStarted {
                run,
                call: ToolCall {
                    id: call.clone(),
                    name: "run_command".into(),
                    arguments: r#"{"command":"cargo test"}"#.into(),
                },
            },
            AgentEvent::ApprovalRequested {
                run,
                call: call.clone(),
                tool: "run_command".into(),
                what: "cargo test".into(),
            },
            AgentEvent::ToolOutputDelta { run, call: call.clone(), text: "running 3 tests\n".into() },
            AgentEvent::ToolCallFinished {
                run,
                result: ToolResult {
                    call_id: call.clone(),
                    output: "ok".into(),
                    is_error: false,
                    image: Some(ToolImage { media_type: "image/png".into(), data: Arc::from("iVBORw0KGgo=") }),
                },
            },
            AgentEvent::QuestionAsked {
                run,
                call: call.clone(),
                question: "Which one?".into(),
                options: vec!["a".into(), "b".into()],
            },
            AgentEvent::ChangeProposed {
                run,
                call: call.clone(),
                change: FileChange { path: "src/lib.rs".into(), before: None, after: Arc::from("fn main() {}\n") },
            },
            AgentEvent::Steered { run, text: "and the docs".into() },
            AgentEvent::Compacted { run, summary: "We fixed the tests.".into(), before: MessageId(2) },
            AgentEvent::NotSummarized { run, why: "too short".into(), trimmed: false },
            AgentEvent::Usage { run, usage: Usage::new(1200, 80).with_cached(1000) },
            AgentEvent::Failed { run, error: "the provider stopped".into() },
            AgentEvent::Cancelled { run },
            AgentEvent::Completed { run },
        ]
    }

    #[test]
    fn every_event_crosses_the_wire_unchanged() {
        for event in every_event(RunId(4)) {
            let line = encode(&ServerMsg::Event { session: 7, event: WireEvent::from(&event) }).unwrap();
            assert!(line.ends_with('\n') && !line[..line.len() - 1].contains('\n'), "one line: {line}");
            let ServerMsg::Event { session: 7, event: back } = decode(&line).unwrap() else { panic!("{line}") };
            assert_eq!(AgentEvent::from(back), event);
        }
    }

    /// A session mid-run: its user message, a reply streaming, a command running.
    fn working_session() -> Session {
        let run = RunId(3);
        let mut s = Session::new(SessionId(7));
        s.project = Some("/home/ana/code/app".into());
        s.submit_with_images("Fix the tests", vec![Arc::from("iVBORw0KGgo=")], run).unwrap();
        for event in every_event(run).into_iter().take(7) {
            s.apply(&event);
        }
        s.apply(&AgentEvent::Usage { run, usage: Usage::new(500, 20) });
        s
    }

    fn across(s: &Session) -> Session {
        let line = encode(&WireSession::from_session(s)).unwrap();
        decode::<WireSession>(&line).unwrap().into_session()
    }

    #[test]
    fn a_working_session_arrives_whole_and_follows_its_run() {
        let mut here = working_session();
        let mut there = across(&here);
        // The folder is the other machine's: it doesn't travel as a path of this one.
        assert_eq!(there.project, None);
        there.project.clone_from(&here.project);
        assert_eq!(there, here);
        assert_eq!(there.active_run(), Some(RunId(3)));
        // The events after the snapshot land alike on both sides, new messages numbered alike.
        for event in [
            AgentEvent::Steered { run: RunId(3), text: "and the docs".into() },
            AgentEvent::TextDelta { run: RunId(3), text: "Done.".into() },
            AgentEvent::Completed { run: RunId(3) },
        ] {
            assert_eq!(there.apply(&event), here.apply(&event));
        }
        assert_eq!(there, here);
        assert_eq!(there.next_message_id(), here.next_message_id());
    }

    #[test]
    fn a_finished_session_arrives_finished() {
        let mut s = working_session();
        s.apply(&AgentEvent::Failed { run: RunId(3), error: "the provider stopped".into() });
        s.project = None;
        assert_eq!(across(&s), s);
        assert_eq!(across(&s).active_run(), None);
    }

    #[test]
    fn the_names_on_the_wire_hold() {
        let prompt = r#"{"type":"prompt","id":"p1","session":7,"text":"hi","selection":{"provider":"openai","model":"gpt-5.5"}}"#;
        let ClientMsg::Prompt { id, session, text, images, selection, command } = decode(prompt).unwrap() else {
            panic!("not a prompt")
        };
        assert_eq!((id.as_str(), session, text.as_str(), images.len(), command), ("p1", 7, "hi", 0, false));
        assert_eq!(selection, Selection { provider: "openai".into(), model: Some("gpt-5.5".into()), effort: None });
        let approve = r#"{"type":"approve","session":7,"run":3,"call":"call_1","decision":"always"}"#;
        assert!(matches!(decode(approve).unwrap(), ClientMsg::Approve { decision: Decision::Always, .. }));
        let line = encode(&ServerMsg::Error { id: None, message: "no".into() }).unwrap();
        assert_eq!(line, "{\"type\":\"error\",\"message\":\"no\"}\n");
        let line = encode(&ServerMsg::Event { session: 7, event: WireEvent::Completed { run: 3 } }).unwrap();
        assert_eq!(line, "{\"type\":\"event\",\"session\":7,\"event\":{\"kind\":\"completed\",\"run\":3}}\n");
    }

    #[test]
    fn lines_are_read_one_by_one_until_the_other_side_closes() {
        let mut text = encode(&ClientMsg::List { id: "l1".into() }).unwrap();
        text.push('\n');
        text.push_str(&encode(&ClientMsg::Cancel { session: 7 }).unwrap());
        text.push_str("{\"type\":\"nonsense\"}\n");
        let mut reader = Cursor::new(text);
        assert_eq!(read::<ClientMsg>(&mut reader).unwrap(), Some(ClientMsg::List { id: "l1".into() }));
        assert_eq!(read::<ClientMsg>(&mut reader).unwrap(), Some(ClientMsg::Cancel { session: 7 }), "blank skipped");
        assert!(matches!(read::<ClientMsg>(&mut reader), Err(ProtocolError::Malformed(_))));
        assert_eq!(read::<ClientMsg>(&mut reader).unwrap(), None);
    }

    #[test]
    fn a_line_too_long_is_refused_before_it_is_parsed() {
        let mut reader = Cursor::new(vec![b'x'; MAX_LINE + 2]);
        assert!(matches!(read::<ClientMsg>(&mut reader), Err(ProtocolError::TooLong)));
    }

    #[test]
    fn another_version_says_which_to_update() {
        assert!(check_version(VERSION).is_ok());
        let error = check_version(VERSION + 1).unwrap_err().to_string();
        assert!(
            error.contains(&format!("version {}", VERSION + 1)) && error.contains("update the older one"),
            "{error}"
        );
    }
}
