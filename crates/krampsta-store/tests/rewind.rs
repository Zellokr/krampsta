#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Replacing an image turn after closing and reopening the history.

use std::path::Path;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use krampsta_agent::SessionStore;
use krampsta_core::{AgentEvent, MessageId, RunId, Session, SessionId};
use krampsta_store::{FileStore, load};

fn turn(session: &mut Session, text: &str, images: &[&str]) -> MessageId {
    let run = RunId(session.next_message_id().0);
    let pngs = images.iter().map(|bytes| STANDARD.encode(bytes).into()).collect();
    let message = session.submit_with_images(text, pngs, run).unwrap();
    session.apply(&AgentEvent::Started { run });
    session.apply(&AgentEvent::TextDelta { run, text: format!("reply to {text}") });
    session.apply(&AgentEvent::Completed { run });
    message
}

fn save(dir: &Path, sessions: &[&Session]) {
    let store = FileStore::open(dir).unwrap();
    for session in sessions {
        store.save((*session).clone());
    }
    // Dropping the store flushes all queued saves before we reopen it.
}

fn reopen(dir: &Path) -> Vec<Session> {
    let history = load(dir);
    assert!(history.failures.is_empty(), "{:?}", history.failures);
    history.sessions
}

#[test]
fn rewind_replaces_both_images_after_restart_and_keeps_other_turns_and_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let mut other = Session::new(SessionId(1));
    turn(&mut other, "unrelated", &["untouched"]);
    let mut session = Session::new(SessionId(12));
    turn(&mut session, "keep", &["first"]);
    let keep = session.messages.clone();
    let discarded = turn(&mut session, "discard", &["old-a", "old-b"]);
    save(dir.path(), &[&session, &other]);
    session.rewind(discarded).unwrap();
    save(dir.path(), &[&session]);

    let mut session = reopen(dir.path()).remove(0);
    assert_eq!(session.messages, keep);
    turn(&mut session, "replace", &["new-a", "new-b"]);
    save(dir.path(), &[&session]);
    assert_eq!(reopen(dir.path()), [session, other]);
}

#[test]
fn rewind_already_orphaned_images_cannot_shadow_a_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::new(SessionId(1));
    turn(&mut session, "keep", &[]);
    let prefix = session.clone();
    turn(&mut session, "discard", &["old"]);
    save(dir.path(), &[&session]);
    // An older build kept just the prefix, without recording the discarded id.
    save(dir.path(), &[&prefix]);
    let mut session = reopen(dir.path()).remove(0);
    turn(&mut session, "replace", &["new"]);
    save(dir.path(), &[&session]);
    assert_eq!(reopen(dir.path()), [session]);
}
