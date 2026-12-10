//! Forking: a new session that starts with a copy of another's conversation, all of it or up to
//! before one of the user's messages, to try another way without losing this one. Unlike a
//! rewind ([`Session::rewind`]), the original stays as it is and no file is touched.

use std::sync::Arc;

use crate::session::TITLE_MAX_CHARS;
use crate::{AgentStatus, MessageId, MessageRole, Session, SessionError, SessionId, Usage};

/// What a fork makes: the new session and, forked before a message, that message's text and
/// image, for its composer.
#[derive(Clone, Debug, PartialEq)]
pub struct Forked {
    pub session: Session,
    pub text: String,
    pub image_png: Option<Arc<str>>,
}

impl Session {
    /// A new session `id` in the same project with this conversation before the user message
    /// `turn`, or all of it with `None` (not while a run adds to it). It spent no tokens yet,
    /// keeps no checkpoints (the files are this session's to put back) and starts out of yolo
    /// mode.
    pub fn fork(&self, id: SessionId, turn: Option<MessageId>) -> Result<Forked, SessionError> {
        let (messages, text, image_png) = match turn {
            Some(turn) => {
                let at = self
                    .messages
                    .iter()
                    .position(|m| m.id == turn && m.role == MessageRole::User)
                    .ok_or(SessionError::NoSuchMessage)?;
                let message = &self.messages[at];
                (self.messages[..at].to_vec(), message.content.clone(), message.image_png.clone())
            }
            None if self.status.is_running() => return Err(SessionError::AlreadyRunning),
            None => (self.messages.clone(), String::new(), None),
        };
        let status = if messages.is_empty() { AgentStatus::Idle } else { AgentStatus::Completed };
        let mut session = Session::restore(id, fork_title(&self.title), messages, status, Usage::default());
        session.project = self.project.clone();
        Ok(Forked { session, text, image_png })
    }
}

/// `title` marked as a fork, cut to a title's length so the mark still shows.
fn fork_title(title: &str) -> String {
    const MARK: &str = " (fork)";
    let title = title.trim_end();
    if title.chars().count() + MARK.len() <= TITLE_MAX_CHARS {
        return format!("{title}{MARK}");
    }
    // Room for the cut text, its ellipsis and the mark.
    let base: String = title.chars().take(TITLE_MAX_CHARS - MARK.len() - 1).collect();
    format!("{}…{MARK}", base.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentEvent, RunId};

    fn talked() -> (Session, MessageId) {
        let mut s = Session::new(SessionId(1));
        s.project = Some("/code/api".into());
        s.yolo = true;
        let mut turns = Vec::new();
        for (n, prompt) in ["one", "two"].into_iter().enumerate() {
            let run = RunId(n as u64);
            turns.push(s.submit(prompt, run).unwrap());
            s.apply(&AgentEvent::Started { run });
            s.apply(&AgentEvent::TextDelta { run, text: format!("reply {n}") });
            s.apply(&AgentEvent::Usage { run, usage: Usage { input: 10, output: 2 } });
            s.apply(&AgentEvent::Completed { run });
        }
        (s, turns[1])
    }

    #[test]
    fn a_fork_before_a_message_copies_what_came_before_and_hands_back_the_message() {
        let (s, second) = talked();
        let forked = s.fork(SessionId(9), Some(second)).unwrap();
        let x = &forked.session;
        let left: Vec<&str> = x.messages.iter().map(|m| m.content.as_str()).collect();
        assert_eq!(left, ["one", "reply 0"]);
        assert_eq!(forked.text, "two");
        assert_eq!((x.id, x.title.as_str(), x.project.as_deref()), (SessionId(9), "one (fork)", s.project.as_deref()));
        assert!(x.usage.is_empty() && !x.yolo && x.writes().is_empty());
        assert_eq!(s.messages.len(), 4, "the original stays");

        let all = s.fork(SessionId(10), None).unwrap();
        assert_eq!((all.session.messages.len(), all.text.as_str()), (4, ""));
        let reply = s.messages[1].id;
        assert_eq!(s.fork(SessionId(11), Some(reply)), Err(SessionError::NoSuchMessage));
    }

    #[test]
    fn a_running_session_forks_only_before_a_message() {
        let (mut s, second) = talked();
        s.submit("three", RunId(7)).unwrap();
        assert_eq!(s.fork(SessionId(9), None), Err(SessionError::AlreadyRunning));
        assert!(s.fork(SessionId(9), Some(second)).is_ok());
    }

    #[test]
    fn a_long_title_is_cut_before_the_mark() {
        let title = fork_title(&"word ".repeat(20));
        assert!(title.ends_with("… (fork)") && title.chars().count() <= 48, "{title}");
    }
}
