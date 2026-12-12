//! The domain as it travels: its own types, so `krampsta-core` changes without breaking the
//! protocol (and without serde), each with its conversion both ways. What only one side keeps
//! (a session's checkpoints of written files, its project folder as a local path) doesn't travel.

use std::sync::Arc;

use krampsta_core::{
    AgentEvent, AgentStatus, Day, DayUsage, FileChange, Message, MessageId, MessageRole, ModelUsage, RunId, Session,
    SessionId, ToolCall, ToolCallId, ToolImage, ToolResult, Usage, WritingCall,
};
use serde::{Deserialize, Serialize};

/// [`AgentStatus`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireStatus {
    Idle,
    Running,
    Completed,
    Failed { error: String },
    Cancelled,
}

impl From<&AgentStatus> for WireStatus {
    fn from(status: &AgentStatus) -> Self {
        match status {
            AgentStatus::Idle => WireStatus::Idle,
            AgentStatus::Running => WireStatus::Running,
            AgentStatus::Completed => WireStatus::Completed,
            AgentStatus::Failed { error } => WireStatus::Failed { error: error.clone() },
            AgentStatus::Cancelled => WireStatus::Cancelled,
        }
    }
}

impl From<WireStatus> for AgentStatus {
    fn from(status: WireStatus) -> Self {
        match status {
            WireStatus::Idle => AgentStatus::Idle,
            WireStatus::Running => AgentStatus::Running,
            WireStatus::Completed => AgentStatus::Completed,
            WireStatus::Failed { error } => AgentStatus::Failed { error },
            WireStatus::Cancelled => AgentStatus::Cancelled,
        }
    }
}

/// [`Usage`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireUsage {
    pub input: u64,
    pub output: u64,
    #[serde(default)]
    pub cached: u64,
    #[serde(default)]
    pub cache_write: u64,
}

impl From<Usage> for WireUsage {
    fn from(u: Usage) -> Self {
        WireUsage { input: u.input, output: u.output, cached: u.cached, cache_write: u.cache_write }
    }
}

impl From<WireUsage> for Usage {
    fn from(u: WireUsage) -> Self {
        Usage::new(u.input, u.output).with_cached(u.cached).with_cache_write(u.cache_write)
    }
}

/// [`ToolCall`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

impl From<&ToolCall> for WireCall {
    fn from(c: &ToolCall) -> Self {
        WireCall { id: c.id.0.clone(), name: c.name.clone(), arguments: c.arguments.clone() }
    }
}

impl From<WireCall> for ToolCall {
    fn from(c: WireCall) -> Self {
        ToolCall { id: ToolCallId(c.id), name: c.name, arguments: c.arguments }
    }
}

/// [`WritingCall`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireWriting {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    pub bytes: usize,
}

impl From<&WritingCall> for WireWriting {
    fn from(c: &WritingCall) -> Self {
        WireWriting { name: c.name.clone(), about: c.about.clone(), bytes: c.bytes }
    }
}

impl From<WireWriting> for WritingCall {
    fn from(c: WireWriting) -> Self {
        WritingCall { name: c.name, about: c.about, bytes: c.bytes }
    }
}

/// [`ToolImage`]: its media type and its bytes as base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireImage {
    pub media_type: String,
    pub data: String,
}

/// [`ToolResult`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireResult {
    pub call_id: String,
    pub output: String,
    #[serde(default)]
    pub is_error: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<WireImage>,
}

impl From<&ToolResult> for WireResult {
    fn from(r: &ToolResult) -> Self {
        WireResult {
            call_id: r.call_id.0.clone(),
            output: r.output.clone(),
            is_error: r.is_error,
            image: r.image.as_ref().map(|i| WireImage { media_type: i.media_type.clone(), data: i.data.to_string() }),
        }
    }
}

impl From<WireResult> for ToolResult {
    fn from(r: WireResult) -> Self {
        ToolResult {
            call_id: ToolCallId(r.call_id),
            output: r.output,
            is_error: r.is_error,
            image: r.image.map(|i| ToolImage { media_type: i.media_type, data: Arc::from(i.data) }),
        }
    }
}

/// [`FileChange`]: a file's proposed text beside what the remote folder holds. Its path is
/// relative to the session's folder, with `/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireChange {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub after: String,
}

impl From<&FileChange> for WireChange {
    fn from(c: &FileChange) -> Self {
        WireChange { path: c.path.clone(), before: c.before.as_deref().map(str::to_owned), after: c.after.to_string() }
    }
}

impl From<WireChange> for FileChange {
    fn from(c: WireChange) -> Self {
        FileChange { path: c.path, before: c.before.map(Arc::from), after: Arc::from(c.after) }
    }
}

/// [`AgentEvent`], every one of them, named by `kind`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireEvent {
    Started { run: u64 },
    TextDelta { run: u64, text: String },
    ReasoningDelta { run: u64, text: String },
    ToolCallWriting { run: u64, call: WireWriting },
    ToolCallStarted { run: u64, call: WireCall },
    ToolCallFinished { run: u64, result: WireResult },
    ToolOutputDelta { run: u64, call: String, text: String },
    ApprovalRequested { run: u64, call: String, tool: String, what: String },
    QuestionAsked { run: u64, call: String, question: String, options: Vec<String> },
    ChangeProposed { run: u64, call: String, change: WireChange },
    Compacted { run: u64, summary: String, before: u64 },
    NotSummarized { run: u64, why: String, trimmed: bool },
    Steered { run: u64, text: String },
    Usage { run: u64, usage: WireUsage },
    Completed { run: u64 },
    Failed { run: u64, error: String },
    Cancelled { run: u64 },
}

impl From<&AgentEvent> for WireEvent {
    fn from(event: &AgentEvent) -> Self {
        let id = |r: &RunId| r.0;
        match event {
            AgentEvent::Started { run } => WireEvent::Started { run: id(run) },
            AgentEvent::TextDelta { run, text } => WireEvent::TextDelta { run: id(run), text: text.clone() },
            AgentEvent::ReasoningDelta { run, text } => WireEvent::ReasoningDelta { run: id(run), text: text.clone() },
            AgentEvent::ToolCallWriting { run, call } => WireEvent::ToolCallWriting { run: id(run), call: call.into() },
            AgentEvent::ToolCallStarted { run, call } => WireEvent::ToolCallStarted { run: id(run), call: call.into() },
            AgentEvent::ToolCallFinished { run, result } => {
                WireEvent::ToolCallFinished { run: id(run), result: result.into() }
            }
            AgentEvent::ToolOutputDelta { run, call, text } => {
                WireEvent::ToolOutputDelta { run: id(run), call: call.0.clone(), text: text.clone() }
            }
            AgentEvent::ApprovalRequested { run, call, tool, what } => WireEvent::ApprovalRequested {
                run: id(run),
                call: call.0.clone(),
                tool: tool.clone(),
                what: what.clone(),
            },
            AgentEvent::QuestionAsked { run, call, question, options } => WireEvent::QuestionAsked {
                run: id(run),
                call: call.0.clone(),
                question: question.clone(),
                options: options.clone(),
            },
            AgentEvent::ChangeProposed { run, call, change } => {
                WireEvent::ChangeProposed { run: id(run), call: call.0.clone(), change: change.into() }
            }
            AgentEvent::Compacted { run, summary, before } => {
                WireEvent::Compacted { run: id(run), summary: summary.clone(), before: before.0 }
            }
            AgentEvent::NotSummarized { run, why, trimmed } => {
                WireEvent::NotSummarized { run: id(run), why: why.clone(), trimmed: *trimmed }
            }
            AgentEvent::Steered { run, text } => WireEvent::Steered { run: id(run), text: text.clone() },
            AgentEvent::Usage { run, usage } => WireEvent::Usage { run: id(run), usage: (*usage).into() },
            AgentEvent::Completed { run } => WireEvent::Completed { run: id(run) },
            AgentEvent::Failed { run, error } => WireEvent::Failed { run: id(run), error: error.clone() },
            AgentEvent::Cancelled { run } => WireEvent::Cancelled { run: id(run) },
        }
    }
}

impl From<WireEvent> for AgentEvent {
    fn from(event: WireEvent) -> Self {
        event.into_event(&RunId)
    }
}

impl WireEvent {
    /// The event, its run numbered as `id` says: a client gives the runs of each machine ids of
    /// its own (`machines.rs`).
    pub fn into_event(self, id: &dyn Fn(u64) -> RunId) -> AgentEvent {
        match self {
            WireEvent::Started { run } => AgentEvent::Started { run: id(run) },
            WireEvent::TextDelta { run, text } => AgentEvent::TextDelta { run: id(run), text },
            WireEvent::ReasoningDelta { run, text } => AgentEvent::ReasoningDelta { run: id(run), text },
            WireEvent::ToolCallWriting { run, call } => AgentEvent::ToolCallWriting { run: id(run), call: call.into() },
            WireEvent::ToolCallStarted { run, call } => AgentEvent::ToolCallStarted { run: id(run), call: call.into() },
            WireEvent::ToolCallFinished { run, result } => {
                AgentEvent::ToolCallFinished { run: id(run), result: result.into() }
            }
            WireEvent::ToolOutputDelta { run, call, text } => {
                AgentEvent::ToolOutputDelta { run: id(run), call: ToolCallId(call), text }
            }
            WireEvent::ApprovalRequested { run, call, tool, what } => {
                AgentEvent::ApprovalRequested { run: id(run), call: ToolCallId(call), tool, what }
            }
            WireEvent::QuestionAsked { run, call, question, options } => {
                AgentEvent::QuestionAsked { run: id(run), call: ToolCallId(call), question, options }
            }
            WireEvent::ChangeProposed { run, call, change } => {
                AgentEvent::ChangeProposed { run: id(run), call: ToolCallId(call), change: change.into() }
            }
            WireEvent::Compacted { run, summary, before } => {
                AgentEvent::Compacted { run: id(run), summary, before: MessageId(before) }
            }
            WireEvent::NotSummarized { run, why, trimmed } => AgentEvent::NotSummarized { run: id(run), why, trimmed },
            WireEvent::Steered { run, text } => AgentEvent::Steered { run: id(run), text },
            WireEvent::Usage { run, usage } => AgentEvent::Usage { run: id(run), usage: usage.into() },
            WireEvent::Completed { run } => AgentEvent::Completed { run: id(run) },
            WireEvent::Failed { run, error } => AgentEvent::Failed { run: id(run), error },
            WireEvent::Cancelled { run } => AgentEvent::Cancelled { run: id(run) },
        }
    }
}

/// [`MessageRole`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireRole {
    User,
    Assistant,
    System,
    Tool,
    Summary,
}

impl From<MessageRole> for WireRole {
    fn from(role: MessageRole) -> Self {
        match role {
            MessageRole::User => WireRole::User,
            MessageRole::Assistant => WireRole::Assistant,
            MessageRole::System => WireRole::System,
            MessageRole::Tool => WireRole::Tool,
            MessageRole::Summary => WireRole::Summary,
        }
    }
}

impl From<WireRole> for MessageRole {
    fn from(role: WireRole) -> Self {
        match role {
            WireRole::User => MessageRole::User,
            WireRole::Assistant => MessageRole::Assistant,
            WireRole::System => MessageRole::System,
            WireRole::Tool => MessageRole::Tool,
            WireRole::Summary => MessageRole::Summary,
        }
    }
}

/// [`Message`], its images inline as base64 and a running command's output included.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireMessage {
    pub id: u64,
    pub role: WireRole,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<WireCall>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_text_at: Vec<usize>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_results: Vec<WireResult>,
    /// Calls still running, and what they have shown so far.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub live_output: Vec<(String, String)>,
    /// The call being written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writing: Option<WireWriting>,
}

impl From<&Message> for WireMessage {
    fn from(m: &Message) -> Self {
        WireMessage {
            id: m.id.0,
            role: m.role.into(),
            content: m.content.clone(),
            images: m.images.iter().map(|i| i.to_string()).collect(),
            reasoning: m.reasoning.clone(),
            run: m.run.map(|r| r.0),
            tool_calls: m.tool_calls.iter().map(WireCall::from).collect(),
            tool_text_at: m.tool_text_at.clone(),
            tool_results: m.tool_results.iter().map(WireResult::from).collect(),
            live_output: m.live_output.iter().map(|(id, text)| (id.0.clone(), text.clone())).collect(),
            writing: m.writing.as_ref().map(WireWriting::from),
        }
    }
}

impl From<WireMessage> for Message {
    fn from(m: WireMessage) -> Self {
        m.into_message(&RunId)
    }
}

impl WireMessage {
    /// The message, its run numbered as `id` says ([`WireEvent::into_event`]).
    pub fn into_message(self, id: &dyn Fn(u64) -> RunId) -> Message {
        let m = self;
        Message {
            id: MessageId(m.id),
            role: m.role.into(),
            content: m.content,
            images: m.images.into_iter().map(Arc::from).collect(),
            reasoning: m.reasoning,
            run: m.run.map(id),
            tool_calls: m.tool_calls.into_iter().map(ToolCall::from).collect(),
            tool_text_at: m.tool_text_at,
            tool_results: m.tool_results.into_iter().map(ToolResult::from).collect(),
            live_output: m.live_output.into_iter().map(|(id, text)| (ToolCallId(id), text)).collect(),
            writing: m.writing.map(WritingCall::from),
        }
    }
}

/// Tokens one model used ([`ModelUsage`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireModelUsage {
    pub provider: String,
    pub model: String,
    pub usage: WireUsage,
}

/// Tokens used on a day ([`DayUsage`]), `day` counted as [`Day`] counts it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireDayUsage {
    pub day: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub usage: WireUsage,
}

/// A whole [`Session`], as the server has it: an attached client starts from it and applies
/// the events that follow.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireSession {
    pub id: u64,
    pub title: String,
    /// The folder it works in, on the server's machine, as that machine writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub status: WireStatus,
    #[serde(default)]
    pub yolo: bool,
    #[serde(default)]
    pub usage: WireUsage,
    #[serde(default)]
    pub last_usage: WireUsage,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_model: Vec<WireModelUsage>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_day: Vec<WireDayUsage>,
    pub messages: Vec<WireMessage>,
    /// The run it follows, while one works: the events that come next belong to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_run: Option<u64>,
    /// The id its next message gets, so both sides number the same messages alike.
    pub next_message: u64,
}

impl WireSession {
    pub fn from_session(s: &Session) -> Self {
        WireSession {
            id: s.id.0,
            title: s.title.clone(),
            folder: s.project.as_ref().map(|p| p.to_string_lossy().into_owned()),
            status: (&s.status).into(),
            yolo: s.yolo,
            usage: s.usage.into(),
            last_usage: s.last_usage.into(),
            by_model: s
                .by_model
                .iter()
                .map(|m| WireModelUsage { provider: m.provider.clone(), model: m.model.clone(), usage: m.usage.into() })
                .collect(),
            by_day: s
                .by_day
                .iter()
                .map(|d| WireDayUsage {
                    day: d.day.0,
                    provider: d.model.as_ref().map(|(p, _)| p.clone()),
                    model: d.model.as_ref().map(|(_, m)| m.clone()),
                    usage: d.usage.into(),
                })
                .collect(),
            messages: s.messages.iter().map(WireMessage::from).collect(),
            active_run: s.active_run().map(|r| r.0),
            next_message: s.next_message_id().0,
        }
    }

    /// The session, following its active run if it has one. It has no project folder here:
    /// `folder` is a path on the other machine, never one of this one.
    pub fn into_session(self) -> Session {
        let id = SessionId(self.id);
        self.into_session_as(id, &RunId)
    }

    /// The session as `id`, its runs numbered as `run` says: how a client keeps the sessions of
    /// each machine apart from its own and from each other's (`machines.rs`).
    pub fn into_session_as(self, id: SessionId, run: &dyn Fn(u64) -> RunId) -> Session {
        let status: AgentStatus = self.status.into();
        let running = status.is_running();
        let messages = self.messages.into_iter().map(|m| m.into_message(run)).collect();
        let mut s = Session::restore(id, self.title, messages, status, self.usage.into());
        if let (true, Some(active)) = (running, self.active_run) {
            // Restored, it isn't running: this makes it follow the run again.
            s.status = AgentStatus::Idle;
            let reserved = s.reserve(run(active));
            debug_assert!(reserved.is_ok(), "an idle session takes a run");
        }
        s.yolo = self.yolo;
        s.last_usage = self.last_usage.into();
        s.by_model = self
            .by_model
            .into_iter()
            .map(|m| ModelUsage { provider: m.provider, model: m.model, usage: m.usage.into() })
            .collect();
        s.by_day = self
            .by_day
            .into_iter()
            .map(|d| DayUsage { day: Day(d.day), model: d.provider.zip(d.model), usage: d.usage.into() })
            .collect();
        s.number_from(MessageId(self.next_message));
        s
    }
}
