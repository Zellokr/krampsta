//! Forking or rewinding a session from one of its steps, on its timeline or its replay on the
//! map, with the fork and the rewind that already exist: both cut before one of the person's
//! prompts, as the checkpoints go by turn. A prompt cuts before itself; any other step (a call, a
//! change, a summary) cuts after the turn it is in, before the next prompt.

use krampsta_core::{Message, MessageId, MessageRole, SessionId};

use crate::center::Center;
use crate::state::KrampstaApp;

/// Where forking or rewinding at a step cuts the conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    /// Before this prompt, whose text goes back to the composer.
    Before(MessageId),
    /// After the step's turn: before the next prompt, or `None` when none came after it.
    After(Option<MessageId>),
}

/// Where a step in each of `messages` cuts.
pub fn cuts(messages: &[Message]) -> Vec<Cut> {
    let mut out = vec![Cut::After(None); messages.len()];
    let mut next = None;
    for (i, m) in messages.iter().enumerate().rev() {
        out[i] = if m.role == MessageRole::User {
            next = Some(m.id);
            Cut::Before(m.id)
        } else {
            Cut::After(next)
        };
    }
    out
}

impl Cut {
    pub fn fork_label(self) -> &'static str {
        match self {
            Cut::Before(_) => "Fork from here",
            Cut::After(_) => "Fork after this turn",
        }
    }

    pub fn rewind_label(self) -> &'static str {
        match self {
            Cut::Before(_) => "Rewind to here…",
            Cut::After(_) => "Rewind to after this turn…",
        }
    }

    /// The prompt a rewind takes the conversation back to before; `None`: nothing came after.
    pub fn rewinds_to(self) -> Option<MessageId> {
        match self {
            Cut::Before(m) | Cut::After(Some(m)) => Some(m),
            Cut::After(None) => None,
        }
    }

    /// Why it can't fork, if it can't: the whole of a running session isn't there yet.
    pub fn fork_blocked(self, running: bool) -> Option<&'static str> {
        (running && self == Cut::After(None)).then_some("The agent is still on this turn")
    }

    /// Why it can't rewind, if it can't.
    pub fn rewind_blocked(self, running: bool) -> Option<&'static str> {
        if running {
            Some("Stop the agent first")
        } else if self.rewinds_to().is_none() {
            Some("Nothing came after this turn")
        } else {
            None
        }
    }
}

impl KrampstaApp {
    /// Forks `session` at `cut` and shows the fork's conversation (leaving a replay of it).
    pub fn fork_at(&mut self, session: SessionId, cut: Cut) {
        self.leave_replay_of(session);
        match cut {
            Cut::Before(prompt) => self.fork_session(session, Some(prompt), ""),
            // The turn stays whole; the next prompt isn't asked again.
            Cut::After(next) => self.fork_into(session, next, Some("")),
        }
    }

    /// Asks to rewind `session` at `cut`.
    pub fn rewind_at(&mut self, session: SessionId, cut: Cut) {
        if let Some(prompt) = cut.rewinds_to() {
            self.ask_rewind(session, prompt);
        }
    }

    /// A replay of `session` ends (it changed, or a fork of it shows) and the conversation shows.
    pub(crate) fn leave_replay_of(&mut self, session: SessionId) {
        if self.repo_map.replay.as_ref().is_some_and(|r| r.session == session) {
            self.close_replay();
            self.center = Center::Conversation;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::{AgentEvent, RunId, ToolCall, ToolCallId};

    use super::*;
    use crate::menus::Confirm;

    /// A session of two turns, each with a call; returns the prompts.
    fn two_turns(app: &mut KrampstaApp) -> (SessionId, [MessageId; 2]) {
        let id = app.selected;
        let x = app.session_mut(id).unwrap();
        let mut prompts = [MessageId(0); 2];
        for (n, prompt) in ["one", "two"].into_iter().enumerate() {
            let run = RunId(n as u64 + 1);
            prompts[n] = x.submit(prompt, run).unwrap();
            x.apply(&AgentEvent::Started { run });
            let call = ToolCall { id: ToolCallId(format!("c{n}")), name: "read_file".into(), arguments: "{}".into() };
            x.apply(&AgentEvent::ToolCallStarted { run, call });
            x.apply(&AgentEvent::Completed { run });
        }
        (id, prompts)
    }

    #[test]
    fn a_prompt_cuts_before_itself_and_any_other_step_after_its_turn() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let (id, [one, two]) = two_turns(&mut app);
        let roles: Vec<MessageRole> = app.session(id).unwrap().messages.iter().map(|m| m.role).collect();
        assert_eq!(roles, [MessageRole::User, MessageRole::Assistant, MessageRole::User, MessageRole::Assistant]);
        let got = cuts(&app.session(id).unwrap().messages);
        assert_eq!(got, [Cut::Before(one), Cut::After(Some(two)), Cut::Before(two), Cut::After(None)]);
        assert_eq!(Cut::After(None).rewind_blocked(false), Some("Nothing came after this turn"));
        assert_eq!(Cut::After(None).fork_blocked(true), Some("The agent is still on this turn"));
        assert_eq!(Cut::Before(one).fork_blocked(true), None, "before a prompt forks even while it runs");
    }

    #[test]
    fn forking_after_a_turn_keeps_it_whole_and_rewinding_asks_about_the_next_prompt() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let (id, [_, two]) = two_turns(&mut app);
        app.fork_at(id, Cut::After(Some(two)));
        let fork = app.selected;
        assert_ne!(fork, id);
        let kept: Vec<&str> = app.session(fork).unwrap().messages.iter().map(|m| m.content.as_str()).collect();
        assert_eq!(kept, ["one", ""], "the first turn, whole");
        assert_eq!(app.draft().text, "", "the next prompt isn't put back");

        app.fork_at(id, Cut::After(None));
        assert_eq!(app.session(app.selected).unwrap().messages.len(), 4, "after the last turn: all of it");

        app.rewind_at(id, Cut::After(Some(two)));
        assert_eq!(app.confirm, Some(Confirm::Rewind { session: id, message: two }));
        app.confirm = None;
        app.rewind_at(id, Cut::After(None));
        assert_eq!(app.confirm, None, "nothing to rewind after the last turn");
    }
}
