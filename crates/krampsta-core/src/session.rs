//! A conversation with the agent and the state machine that folds run events into it.

use std::path::PathBuf;

use crate::{AgentEvent, AgentStatus, Day, DayUsage, Message, MessageId, MessageRole, RunId, SessionId, Usage};

/// The title a session has until its first message names it.
pub const UNTITLED: &str = "New session";
pub(crate) const TITLE_MAX_CHARS: usize = 48;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SessionError {
    #[error("the message is empty")]
    EmptyMessage,
    #[error("the agent is already running in this session")]
    AlreadyRunning,
    #[error("that message is not one of yours in this session")]
    NoSuchMessage,
}

/// A conversation: its messages and the status of its agent.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub id: SessionId,
    pub title: String,
    pub messages: Vec<Message>,
    pub status: AgentStatus,
    /// The project folder it works in. None: no folder, so its runs have no tools.
    pub project: Option<PathBuf>,
    /// Yolo mode: whatever would ask the user is allowed and proposed changes are written at
    /// once, without review (rules that deny still deny). The user turns it on per session.
    pub yolo: bool,
    /// Tokens every run in this session has used so far, as the providers counted them.
    pub usage: Usage,
    /// The same tokens by the model that used them (what a price applies to). Runs that
    /// weren't billed to a model ([`Session::bill_to`]) count only in `usage`.
    pub by_model: Vec<ModelUsage>,
    /// The same tokens by the day they were used, and the model if billed to one. Runs with no
    /// day ([`Session::date_run`]) count only in `usage` and `by_model`.
    pub by_day: Vec<DayUsage>,
    /// The tokens of the last request any run made, as its provider counted them (how much of it
    /// came from the prompt cache, say). Not saved.
    pub last_usage: Usage,
    /// The files Krampsta wrote for this session, oldest first ([`crate::FileWrite`]).
    pub(crate) writes: Vec<crate::FileWrite>,
    /// The run whose events this session accepts. Events from any other run are stale
    /// (a cancelled run that kept talking, say) and change nothing.
    active_run: Option<RunId>,
    /// Which model the active run's tokens are counted against.
    billed: Option<(String, String)>,
    /// The day the active run's tokens are counted on.
    run_day: Option<Day>,
    next_message: u64,
}

/// Tokens one model used in a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelUsage {
    pub provider: String,
    pub model: String,
    pub usage: Usage,
}

impl Session {
    pub fn new(id: SessionId) -> Self {
        Self::with_title(id, UNTITLED)
    }

    pub fn with_title(id: SessionId, title: impl Into<String>) -> Self {
        Session {
            id,
            title: title.into(),
            messages: Vec::new(),
            status: AgentStatus::Idle,
            usage: Usage::default(),
            by_model: Vec::new(),
            by_day: Vec::new(),
            writes: Vec::new(),
            last_usage: Usage::default(),
            project: None,
            yolo: false,
            active_run: None,
            billed: None,
            run_day: None,
            next_message: 1,
        }
    }

    /// A session as it was saved. No run is attached: one that was running when saved is
    /// marked [`AgentStatus::Cancelled`], since nothing will finish it. New messages are
    /// numbered after the highest id in `messages`.
    pub fn restore(id: SessionId, title: String, messages: Vec<Message>, status: AgentStatus, usage: Usage) -> Self {
        let next_message = messages.iter().map(|m| m.id.0).max().map_or(1, |max| max.saturating_add(1));
        let status = if status.is_running() { AgentStatus::Cancelled } else { status };
        Session {
            id,
            title,
            messages,
            status,
            usage,
            by_model: Vec::new(),
            by_day: Vec::new(),
            writes: Vec::new(),
            last_usage: Usage::default(),
            project: None,
            yolo: false,
            active_run: None,
            billed: None,
            run_day: None,
            next_message,
        }
    }

    pub fn active_run(&self) -> Option<RunId> {
        self.active_run
    }

    /// The id the next message will get. A copy of the session elsewhere (a remote session's,
    /// `krampsta-remote`) numbers from it too, so both name the same message the same way.
    pub fn next_message_id(&self) -> MessageId {
        MessageId(self.next_message)
    }

    /// Numbers new messages from `next` on, unless that would reuse an id the session has.
    pub fn number_from(&mut self, next: MessageId) {
        self.next_message = self.next_message.max(next.0);
    }

    /// Counts the active run's tokens against `model` of `provider` (call it right after
    /// [`submit`](Self::submit)). The run's end forgets it.
    pub fn bill_to(&mut self, provider: &str, model: &str) {
        if self.active_run.is_some() {
            self.billed = Some((provider.to_owned(), model.to_owned()));
        }
    }

    /// Counts the active run's tokens on `day`, where the user is (call it right after
    /// [`submit`](Self::submit)). The run's end forgets it.
    pub fn date_run(&mut self, day: Day) {
        if self.active_run.is_some() {
            self.run_day = Some(day);
        }
    }

    fn add_usage(&mut self, usage: Usage) {
        self.usage += usage;
        self.last_usage = usage;
        if let Some(day) = self.run_day {
            match self.by_day.iter_mut().find(|d| d.day == day && d.model == self.billed) {
                Some(entry) => entry.usage += usage,
                None => self.by_day.push(DayUsage { day, model: self.billed.clone(), usage }),
            }
        }
        let Some((provider, model)) = &self.billed else { return };
        match self.by_model.iter_mut().find(|m| m.provider == *provider && m.model == *model) {
            Some(entry) => entry.usage += usage,
            None => {
                self.by_model.push(ModelUsage { provider: provider.clone(), model: model.clone(), usage });
            }
        }
    }

    fn mint_message_id(&mut self) -> MessageId {
        let id = MessageId(self.next_message);
        self.next_message += 1;
        id
    }

    /// Adds a message as written, with no run attached (seeding a demo or restoring history).
    pub fn push_message(&mut self, role: MessageRole, content: impl Into<String>) -> MessageId {
        let id = self.mint_message_id();
        self.messages.push(Message::new(id, role, content));
        id
    }

    /// Adds the user's message and reserves the session for `run`.
    ///
    /// Fails if the text is blank or a run is already in progress; on failure nothing changes.
    pub fn submit(&mut self, text: &str, run: RunId) -> Result<MessageId, SessionError> {
        self.submit_with_images(text, Vec::new(), run)
    }

    /// [`Self::submit`] with images attached, in order.
    pub fn submit_with_images(
        &mut self,
        text: &str,
        images: Vec<std::sync::Arc<str>>,
        run: RunId,
    ) -> Result<MessageId, SessionError> {
        let text = text.trim();
        if text.is_empty() && images.is_empty() {
            return Err(SessionError::EmptyMessage);
        }
        if self.status.is_running() {
            return Err(SessionError::AlreadyRunning);
        }
        if self.title == UNTITLED {
            self.title = title_from(if text.is_empty() { "Image" } else { text });
        }
        let id = self.mint_message_id();
        self.messages.push(Message { images, ..Message::user(id, text) });
        self.active_run = Some(run);
        self.status = AgentStatus::Running;
        Ok(id)
    }

    /// Reserves the session for `run` without a message of the user's: a run they started
    /// another way (summing up the conversation now). Fails if a run is in progress.
    pub fn reserve(&mut self, run: RunId) -> Result<(), SessionError> {
        if self.status.is_running() {
            return Err(SessionError::AlreadyRunning);
        }
        self.active_run = Some(run);
        self.status = AgentStatus::Running;
        Ok(())
    }

    /// Folds one event into the session. Returns whether anything changed.
    pub fn apply(&mut self, event: &AgentEvent) -> bool {
        let run = event.run();
        if self.active_run != Some(run) {
            return false;
        }
        match event {
            AgentEvent::Started { .. } => {
                self.status = AgentStatus::Running;
                self.assistant_message(run);
            }
            AgentEvent::TextDelta { text, .. } => {
                let message = self.assistant_message(run);
                message.writing = None;
                message.content.push_str(text);
            }
            AgentEvent::ReasoningDelta { text, .. } => self.assistant_message(run).reasoning.push_str(text),
            AgentEvent::ToolCallWriting { call, .. } => self.assistant_message(run).writing = Some(call.clone()),
            AgentEvent::ToolCallStarted { call, .. } => {
                let message = self.assistant_message(run);
                message.writing = None;
                // After the text written so far: the conversation shows it there.
                message.tool_text_at.push(message.content.len());
                message.tool_calls.push(call.clone());
            }
            AgentEvent::ToolCallFinished { result, .. } => {
                let message = self.assistant_message(run);
                // The result replaces what the call showed while running.
                message.live_output.retain(|(id, _)| *id != result.call_id);
                message.tool_results.push(result.clone());
            }
            AgentEvent::ToolOutputDelta { call, text, .. } => self.assistant_message(run).push_live_output(call, text),
            // The app asks the user; the conversation shows the call as running meanwhile.
            AgentEvent::ApprovalRequested { .. } | AgentEvent::QuestionAsked { .. } => return false,
            AgentEvent::Usage { usage, .. } => self.add_usage(*usage),
            AgentEvent::Compacted { summary, before, .. } => {
                let Some(at) = self.messages.iter().position(|m| m.id == *before) else { return false };
                let id = self.mint_message_id();
                let summary = Message { run: Some(run), ..Message::new(id, MessageRole::Summary, summary.clone()) };
                self.messages.insert(at, summary);
            }
            AgentEvent::Steered { text, .. } => {
                // Marked with its run: written during it, not a prompt that started one.
                let id = self.mint_message_id();
                self.messages.push(Message { run: Some(run), ..Message::user(id, text.clone()) });
            }
            // Nothing to keep: the app tells the person.
            AgentEvent::NotSummarized { .. } => return false,
            // Changes belong to the project, not the conversation: the app keeps them.
            AgentEvent::ChangeProposed { .. } => return false,
            AgentEvent::Completed { .. } => self.finish(AgentStatus::Completed),
            AgentEvent::Failed { error, .. } => self.finish(AgentStatus::Failed { error: error.clone() }),
            AgentEvent::Cancelled { .. } => self.finish(AgentStatus::Cancelled),
        }
        true
    }

    fn finish(&mut self, status: AgentStatus) {
        self.status = status;
        self.active_run = None;
        self.billed = None;
        self.run_day = None;
        // What it was still writing never arrived.
        for m in &mut self.messages {
            m.writing = None;
        }
        // A run that ended before writing (or thinking) anything leaves no empty bubble behind.
        self.messages.retain(|m| {
            !(m.role == MessageRole::Assistant
                && m.content.is_empty()
                && m.reasoning.is_empty()
                && m.tool_calls.is_empty())
        });
    }

    /// The assistant message `run` writes into, created on first use.
    fn assistant_message(&mut self, run: RunId) -> &mut Message {
        let exists = self.messages.last().is_some_and(|m| m.role == MessageRole::Assistant && m.run == Some(run));
        if !exists {
            let id = self.mint_message_id();
            self.messages.push(Message::assistant(id, run));
        }
        let last = self.messages.len() - 1;
        &mut self.messages[last]
    }

    /// The last line worth showing under the title in a list.
    pub fn preview(&self) -> Option<&str> {
        self.messages.iter().rev().find(|m| !m.content.trim().is_empty()).and_then(|m| m.content.lines().next())
    }
}

/// `text`'s first line as a session title: whole if short, else cut with an ellipsis.
pub fn title_from(text: &str) -> String {
    let line = text.lines().next().unwrap_or(text).trim();
    if line.chars().count() <= TITLE_MAX_CHARS {
        return line.to_owned();
    }
    let mut title: String = line.chars().take(TITLE_MAX_CHARS - 1).collect();
    title.truncate(title.trim_end().len());
    title.push('…');
    title
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ToolCall, ToolCallId, ToolResult, WritingCall};

    fn session() -> Session {
        Session::new(SessionId(1))
    }

    #[test]
    fn submit_adds_the_message_names_the_session_and_runs() {
        let mut s = session();
        let id = s.submit("  Explain the borrow checker  ", RunId(1)).unwrap();
        assert_eq!(s.messages.len(), 1);
        assert_eq!(s.messages[0].id, id);
        assert_eq!(s.messages[0].content, "Explain the borrow checker");
        assert_eq!(s.title, "Explain the borrow checker");
        assert_eq!(s.status, AgentStatus::Running);
        assert_eq!(s.active_run(), Some(RunId(1)));
    }

    #[test]
    fn submit_rejects_blank_text_and_concurrent_runs() {
        let mut s = session();
        assert_eq!(s.submit("   \n", RunId(1)), Err(SessionError::EmptyMessage));
        assert!(s.messages.is_empty());
        s.submit("first", RunId(1)).unwrap();
        assert_eq!(s.submit("second", RunId(2)), Err(SessionError::AlreadyRunning));
        assert_eq!(s.messages.len(), 1);
    }

    #[test]
    fn a_summary_goes_in_before_the_message_it_names_and_the_reply_still_streams() {
        let mut s = session();
        s.push_message(MessageRole::User, "old question");
        let previous = s.push_message(MessageRole::User, "previous question");
        let run = RunId(2);
        s.submit("now", run).unwrap();
        s.apply(&AgentEvent::Started { run });
        assert!(s.apply(&AgentEvent::Compacted { run, summary: "We talked.".into(), before: previous }));
        s.apply(&AgentEvent::TextDelta { run, text: "Answer".into() });
        let roles: Vec<_> = s.messages.iter().map(|m| (m.role, m.content.as_str())).collect();
        assert_eq!(
            roles,
            [
                (MessageRole::User, "old question"),
                (MessageRole::Summary, "We talked."),
                (MessageRole::User, "previous question"),
                (MessageRole::User, "now"),
                (MessageRole::Assistant, "Answer"),
            ]
        );
        let unknown = AgentEvent::Compacted { run, summary: "x".into(), before: MessageId(99) };
        assert!(!s.apply(&unknown), "no such message: nothing changes");
    }

    #[test]
    fn a_call_being_written_gives_way_to_the_call_to_more_text_and_to_the_end() {
        let run = RunId(1);
        let writing = |bytes| AgentEvent::ToolCallWriting {
            run,
            call: WritingCall { name: "edit_file".into(), about: Some("a.html".into()), bytes },
        };
        let mut s = session();
        s.submit("Write it", run).unwrap();
        s.apply(&AgentEvent::Started { run });
        s.apply(&AgentEvent::TextDelta { run, text: "On it.".into() });
        assert!(!s.messages[1].text_ended());
        s.apply(&writing(10));
        s.apply(&writing(900));
        assert_eq!(s.messages[1].writing.as_ref().map(|w| w.bytes), Some(900), "the latest replaces the others");
        assert!(s.messages[1].text_ended());

        let call = ToolCall { id: ToolCallId("a".into()), name: "edit_file".into(), arguments: "{}".into() };
        s.apply(&AgentEvent::ToolCallStarted { run, call });
        assert_eq!(s.messages[1].writing, None);
        assert!(s.messages[1].text_ended(), "the call came right after the text");

        s.apply(&writing(5));
        s.apply(&AgentEvent::TextDelta { run, text: "Done".into() });
        assert_eq!(s.messages[1].writing, None);
        assert!(!s.messages[1].text_ended());

        s.apply(&writing(5));
        s.apply(&AgentEvent::Cancelled { run });
        assert_eq!(s.messages[1].writing, None, "it never arrived");
    }

    #[test]
    fn a_steer_goes_between_the_steps_it_came_between() {
        let mut s = session();
        let run = RunId(1);
        s.submit("Fix the build", run).unwrap();
        s.apply(&AgentEvent::Started { run });
        s.apply(&AgentEvent::TextDelta { run, text: "Looking".into() });
        s.apply(&AgentEvent::Steered { run, text: "Only the lib".into() });
        s.apply(&AgentEvent::TextDelta { run, text: "Done".into() });
        let roles: Vec<_> = s.messages.iter().map(|m| (m.role, m.content.as_str(), m.run)).collect();
        assert_eq!(
            roles,
            [
                (MessageRole::User, "Fix the build", None),
                (MessageRole::Assistant, "Looking", Some(run)),
                (MessageRole::User, "Only the lib", Some(run)),
                (MessageRole::Assistant, "Done", Some(run)),
            ]
        );
        assert!(s.status.is_running(), "the run goes on");
    }

    #[test]
    fn long_first_messages_make_a_truncated_title() {
        let mut s = session();
        s.submit(&"word ".repeat(40), RunId(1)).unwrap();
        assert!(s.title.ends_with('…'));
        assert!(s.title.chars().count() <= TITLE_MAX_CHARS);
    }

    #[test]
    fn a_run_streams_into_one_assistant_message_and_completes() {
        let mut s = session();
        let run = RunId(4);
        s.submit("hi", run).unwrap();
        assert!(s.apply(&AgentEvent::Started { run }));
        let call = ToolCall { id: ToolCallId("c1".into()), name: "list_files".into(), arguments: "{}".into() };
        s.apply(&AgentEvent::ToolCallStarted { run, call: call.clone() });
        s.apply(&AgentEvent::ToolCallFinished {
            run,
            result: ToolResult { call_id: call.id.clone(), output: "src/".into(), is_error: false, image: None },
        });
        s.apply(&AgentEvent::TextDelta { run, text: "Hello ".into() });
        s.apply(&AgentEvent::TextDelta { run, text: "there".into() });
        s.apply(&AgentEvent::Completed { run });

        assert_eq!(s.messages.len(), 2);
        let reply = &s.messages[1];
        assert_eq!(reply.role, MessageRole::Assistant);
        assert_eq!(reply.content, "Hello there");
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_text_at, [0], "the call came before any text");
        assert_eq!(reply.result_for(&call).map(|r| r.output.as_str()), Some("src/"));
        assert_eq!(s.status, AgentStatus::Completed);
        assert_eq!(s.active_run(), None);
    }

    #[test]
    fn reasoning_streams_apart_from_the_reply_and_keeps_a_textless_message() {
        let mut s = session();
        let run = RunId(3);
        s.submit("why?", run).unwrap();
        s.apply(&AgentEvent::Started { run });
        s.apply(&AgentEvent::ReasoningDelta { run, text: "Weighing ".into() });
        s.apply(&AgentEvent::ReasoningDelta { run, text: "options".into() });
        s.apply(&AgentEvent::TextDelta { run, text: "Because.".into() });
        let reply = s.messages.last().unwrap();
        assert_eq!(reply.reasoning, "Weighing options");
        assert_eq!(reply.content, "Because.");
        s.apply(&AgentEvent::Completed { run });

        // A run cancelled while still thinking keeps what it thought.
        let run = RunId(4);
        s.submit("and?", run).unwrap();
        s.apply(&AgentEvent::Started { run });
        s.apply(&AgentEvent::ReasoningDelta { run, text: "Hmm".into() });
        s.apply(&AgentEvent::Cancelled { run });
        assert_eq!(s.messages.last().unwrap().reasoning, "Hmm");
    }

    #[test]
    fn failures_record_the_error_and_drop_the_empty_reply() {
        let mut s = session();
        let run = RunId(2);
        s.submit("break", run).unwrap();
        s.apply(&AgentEvent::Started { run });
        s.apply(&AgentEvent::Failed { run, error: "boom".into() });
        assert_eq!(s.status, AgentStatus::Failed { error: "boom".into() });
        assert_eq!(s.messages.len(), 1, "no empty assistant bubble");
        // A new message can be sent after a failure.
        assert!(s.submit("again", RunId(3)).is_ok());
    }

    #[test]
    fn usage_adds_up_across_requests_and_runs_but_not_from_stale_ones() {
        let mut s = session();
        s.submit("one", RunId(1)).unwrap();
        s.apply(&AgentEvent::Usage { run: RunId(1), usage: Usage::new(100, 20) });
        s.apply(&AgentEvent::Usage { run: RunId(1), usage: Usage::new(130, 5) });
        s.apply(&AgentEvent::Cancelled { run: RunId(1) });
        assert!(!s.apply(&AgentEvent::Usage { run: RunId(1), usage: Usage::new(9, 9) }));
        s.submit("two", RunId(2)).unwrap();
        s.apply(&AgentEvent::Usage { run: RunId(2), usage: Usage::new(170, 30) });
        assert_eq!(s.usage, Usage::new(400, 55));
    }

    #[test]
    fn usage_is_also_counted_against_the_model_each_run_was_billed_to() {
        let mut s = session();
        s.submit("one", RunId(1)).unwrap();
        s.bill_to("openai", "gpt-a");
        s.apply(&AgentEvent::Usage { run: RunId(1), usage: Usage::new(100, 10) });
        s.apply(&AgentEvent::Completed { run: RunId(1) });
        s.submit("two", RunId(2)).unwrap();
        s.bill_to("openai", "gpt-b");
        s.apply(&AgentEvent::Usage { run: RunId(2), usage: Usage::new(50, 5) });
        s.apply(&AgentEvent::Completed { run: RunId(2) });
        s.submit("three", RunId(3)).unwrap();
        s.bill_to("openai", "gpt-a");
        s.apply(&AgentEvent::Usage { run: RunId(3), usage: Usage::new(1, 1) });
        s.apply(&AgentEvent::Cancelled { run: RunId(3) });
        // Not billed: counts in the total only.
        s.submit("four", RunId(4)).unwrap();
        s.apply(&AgentEvent::Usage { run: RunId(4), usage: Usage::new(7, 7) });

        assert_eq!(s.usage, Usage::new(158, 23));
        let by: Vec<(&str, Usage)> = s.by_model.iter().map(|m| (m.model.as_str(), m.usage)).collect();
        assert_eq!(by, [("gpt-a", Usage::new(101, 11)), ("gpt-b", Usage::new(50, 5))]);
        // Billing outside a run does nothing.
        s.apply(&AgentEvent::Completed { run: RunId(4) });
        s.bill_to("openai", "gpt-c");
        assert!(s.billed.is_none());
    }

    #[test]
    fn usage_is_also_counted_on_the_day_each_run_was_dated_and_its_model() {
        let (mon, tue) = (Day::from_ymd(2026, 12, 7), Day::from_ymd(2026, 12, 8));
        let mut s = session();
        s.submit("one", RunId(1)).unwrap();
        s.bill_to("openai", "gpt-a");
        s.date_run(mon);
        s.apply(&AgentEvent::Usage { run: RunId(1), usage: Usage::new(100, 10) });
        s.apply(&AgentEvent::Usage { run: RunId(1), usage: Usage::new(20, 2) });
        s.apply(&AgentEvent::Completed { run: RunId(1) });
        s.submit("two", RunId(2)).unwrap();
        s.date_run(tue);
        s.apply(&AgentEvent::Usage { run: RunId(2), usage: Usage::new(5, 5) });
        s.apply(&AgentEvent::Completed { run: RunId(2) });
        // No day: counts in the total only.
        s.submit("three", RunId(3)).unwrap();
        s.apply(&AgentEvent::Usage { run: RunId(3), usage: Usage::new(1, 1) });

        let a = Some(("openai".to_owned(), "gpt-a".to_owned()));
        assert_eq!(
            s.by_day,
            [
                DayUsage { day: mon, model: a, usage: Usage::new(120, 12) },
                DayUsage { day: tue, model: None, usage: Usage::new(5, 5) },
            ]
        );
        assert_eq!(s.usage, Usage::new(126, 18));
    }

    #[test]
    fn live_output_grows_keeps_its_tail_and_gives_way_to_the_result() {
        let mut s = session();
        let run = RunId(1);
        s.submit("build", run).unwrap();
        let call = ToolCall { id: ToolCallId("c".into()), name: "run_command".into(), arguments: "{}".into() };
        s.apply(&AgentEvent::ToolCallStarted { run, call: call.clone() });
        s.apply(&AgentEvent::ToolOutputDelta { run, call: call.id.clone(), text: "Compiling a\n".into() });
        s.apply(&AgentEvent::ToolOutputDelta { run, call: call.id.clone(), text: "Compiling b\n".into() });
        assert_eq!(s.messages[1].live_output_for(&call), Some("Compiling a\nCompiling b\n"));

        let long = "line\n".repeat(crate::message::LIVE_OUTPUT_MAX / 4);
        s.apply(&AgentEvent::ToolOutputDelta { run, call: call.id.clone(), text: long });
        let kept = s.messages[1].live_output_for(&call).unwrap();
        assert!(
            kept.len() <= crate::message::LIVE_OUTPUT_MAX && kept.starts_with("line\n"),
            "the tail, from a line start"
        );

        s.apply(&AgentEvent::ToolCallFinished {
            run,
            result: ToolResult { call_id: call.id.clone(), output: "done".into(), is_error: false, image: None },
        });
        assert_eq!(s.messages[1].live_output_for(&call), None);
    }

    #[test]
    fn events_from_stale_runs_change_nothing() {
        let mut s = session();
        s.submit("one", RunId(1)).unwrap();
        s.apply(&AgentEvent::Cancelled { run: RunId(1) });
        assert_eq!(s.status, AgentStatus::Cancelled);
        let before = s.clone();
        assert!(!s.apply(&AgentEvent::TextDelta { run: RunId(1), text: "late".into() }));
        assert!(!s.apply(&AgentEvent::Completed { run: RunId(1) }));
        assert_eq!(s, before);
    }

    #[test]
    fn restored_sessions_number_after_their_messages_and_never_resume_a_run() {
        let messages = vec![Message::user(MessageId(3), "hi"), Message::assistant(MessageId(7), RunId(2))];
        let mut s = Session::restore(SessionId(5), "Saved".into(), messages, AgentStatus::Running, Usage::default());
        assert_eq!(s.status, AgentStatus::Cancelled);
        assert_eq!(s.active_run(), None);
        assert!(!s.apply(&AgentEvent::TextDelta { run: RunId(2), text: "late".into() }));
        assert_eq!(s.push_message(MessageRole::User, "again"), MessageId(8));
    }

    #[test]
    fn preview_is_the_last_non_empty_line() {
        let mut s = session();
        assert_eq!(s.preview(), None);
        s.push_message(MessageRole::User, "first line\nsecond");
        assert_eq!(s.preview(), Some("first line"));
    }

    #[test]
    fn numbering_goes_on_from_another_copy_and_never_reuses_an_id() {
        let mut s = Session::new(SessionId(1));
        s.push_message(MessageRole::User, "one");
        assert_eq!(s.next_message_id(), MessageId(2));
        s.number_from(MessageId(9));
        assert_eq!(s.push_message(MessageRole::User, "two"), MessageId(9));
        s.number_from(MessageId(3));
        assert_eq!(s.next_message_id(), MessageId(10), "an older number is ignored");
    }
}
