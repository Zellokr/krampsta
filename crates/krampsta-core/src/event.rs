//! What an agent run reports while it works.

use crate::{FileChange, MessageId, RunId, SessionId, ToolCallId};

/// The state of a session's agent. A plain enum: each variant carries only what is valid in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AgentStatus {
    /// Nothing has run yet in this session.
    #[default]
    Idle,
    /// A run is in progress.
    Running,
    /// The last run finished normally.
    Completed,
    /// The last run stopped with an error.
    Failed { error: String },
    /// The last run was cancelled by the user.
    Cancelled,
}

impl AgentStatus {
    pub fn is_running(&self) -> bool {
        matches!(self, AgentStatus::Running)
    }

    /// A short label for status indicators.
    pub fn label(&self) -> &'static str {
        match self {
            AgentStatus::Idle => "Idle",
            AgentStatus::Running => "Running",
            AgentStatus::Completed => "Completed",
            AgentStatus::Failed { .. } => "Failed",
            AgentStatus::Cancelled => "Cancelled",
        }
    }
}

/// A tool the model asked to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub id: ToolCallId,
    /// The tool's name, such as `read_file`.
    pub name: String,
    /// Arguments as the provider sent them (JSON text).
    pub arguments: String,
}

/// A call the model is still writing: its arguments arrive in pieces, and a whole file to write
/// takes a while. What can be said of it before [`AgentEvent::ToolCallStarted`] brings it whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WritingCall {
    /// The tool's name.
    pub name: String,
    /// What it is about (a path, a command's first line), once that argument has arrived.
    pub about: Option<String>,
    /// How much of its arguments has arrived, in bytes.
    pub bytes: usize,
}

/// What a tool returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolResult {
    pub call_id: ToolCallId,
    pub output: String,
    pub is_error: bool,
    /// An image for the model to look at (`read_file` of a picture). Sent with the result in
    /// the run that made it; not saved with the history, nor sent again in later turns.
    pub image: Option<ToolImage>,
}

/// An image a tool hands the model: its media type (`image/png`) and its bytes as base64.
#[derive(Clone, PartialEq, Eq)]
pub struct ToolImage {
    pub media_type: String,
    pub data: std::sync::Arc<str>,
}

impl std::fmt::Debug for ToolImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolImage")
            .field("media_type", &self.media_type)
            .field("base64_bytes", &self.data.len())
            .finish()
    }
}

/// Tokens a provider counted: what it read (the prompt, history included), how much of that it
/// read from its prompt cache, and what it wrote (reply and reasoning).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    /// The part of `input` the provider read from its cache (billed at a fraction).
    pub cached: u64,
    /// The part of `input` the provider wrote to its cache (billed above the base price).
    pub cache_write: u64,
}

impl Usage {
    /// `input` read and `output` written, none of it from or to the cache.
    pub const fn new(input: u64, output: u64) -> Self {
        Usage { input, output, cached: 0, cache_write: 0 }
    }

    /// The same, with `cached` of the input read from the cache (at most all of it).
    #[must_use]
    pub fn with_cached(self, cached: u64) -> Self {
        Usage { cached: cached.min(self.input), ..self }
    }

    /// The same, with `written` of the input written to the cache (at most all of it).
    #[must_use]
    pub fn with_cache_write(self, written: u64) -> Self {
        Usage { cache_write: written.min(self.input), ..self }
    }

    /// The share of the input read from the cache, from 0 to 1 (0 when nothing was read).
    pub fn cache_hit(self) -> f32 {
        if self.input == 0 {
            return 0.0;
        }
        #[expect(clippy::cast_precision_loss, reason = "a share shown as a percentage")]
        let hit = self.cached as f32 / self.input as f32;
        hit
    }

    pub fn is_empty(self) -> bool {
        self.input == 0 && self.output == 0
    }
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, other: Usage) {
        self.input = self.input.saturating_add(other.input);
        self.output = self.output.saturating_add(other.output);
        self.cached = self.cached.saturating_add(other.cached);
        self.cache_write = self.cache_write.saturating_add(other.cache_write);
    }
}

/// One step of a run, in the order the engine produced it.
///
/// A run always starts with [`AgentEvent::Started`] and ends with exactly one of
/// [`AgentEvent::Completed`], [`AgentEvent::Failed`] or [`AgentEvent::Cancelled`]. In between,
/// an engine streams text and reports tool calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentEvent {
    Started {
        run: RunId,
    },
    /// More of the assistant's reply (streaming). Appended to the run's assistant message.
    TextDelta {
        run: RunId,
        text: String,
    },
    /// More of the model's reasoning (streaming): what it thinks before answering, as the
    /// provider reports it (a summary, for OpenAI's reasoning models). Appended to the run's
    /// assistant message, apart from its reply.
    ReasoningDelta {
        run: RunId,
        text: String,
    },
    /// The model is writing a call, as far as it has got. Each replaces the one before.
    ToolCallWriting {
        run: RunId,
        call: WritingCall,
    },
    ToolCallStarted {
        run: RunId,
        call: ToolCall,
    },
    ToolCallFinished {
        run: RunId,
        result: ToolResult,
    },
    /// More output from a running call (a command's), before its result.
    ToolOutputDelta {
        run: RunId,
        call: ToolCallId,
        text: String,
    },
    /// A call waits for the user to allow it: `what` is what they decide on (a command line).
    ApprovalRequested {
        run: RunId,
        call: ToolCallId,
        tool: String,
        what: String,
    },
    /// The model asks the person (`ask_user`) and its call waits for the reply.
    QuestionAsked {
        run: RunId,
        call: ToolCallId,
        question: String,
        /// What they may pick; they may also write their own answer.
        options: Vec<String>,
    },
    /// A tool proposed a change to a file (not written: the user reviews it). `call` is the
    /// tool call that proposed it, whose card shows it.
    ChangeProposed {
        run: RunId,
        call: ToolCallId,
        change: FileChange,
    },
    /// The conversation before message `before` was summed up to fit the model's context: the
    /// summary goes in just before it, and the model is sent it instead of what it covers.
    Compacted {
        run: RunId,
        summary: String,
        before: MessageId,
    },
    /// The conversation was long and couldn't be summed up (`why`). `trimmed`: it is past what the
    /// engine sends, which drops its oldest turns; otherwise it is sent whole, nothing left out yet.
    /// The app tells the person; the session keeps nothing.
    NotSummarized {
        run: RunId,
        why: String,
        trimmed: bool,
    },
    /// The user wrote to the agent while it worked, and the engine read it before its next
    /// step: it goes in the conversation as the user's, where the model saw it.
    Steered {
        run: RunId,
        text: String,
    },
    /// Tokens one request to the provider used. A run that makes several requests reports each.
    Usage {
        run: RunId,
        usage: Usage,
    },
    Completed {
        run: RunId,
    },
    Failed {
        run: RunId,
        error: String,
    },
    Cancelled {
        run: RunId,
    },
}

impl AgentEvent {
    pub fn run(&self) -> RunId {
        match self {
            AgentEvent::Started { run }
            | AgentEvent::TextDelta { run, .. }
            | AgentEvent::ReasoningDelta { run, .. }
            | AgentEvent::ToolCallWriting { run, .. }
            | AgentEvent::ToolCallStarted { run, .. }
            | AgentEvent::ToolCallFinished { run, .. }
            | AgentEvent::Usage { run, .. }
            | AgentEvent::Compacted { run, .. }
            | AgentEvent::NotSummarized { run, .. }
            | AgentEvent::Steered { run, .. }
            | AgentEvent::ChangeProposed { run, .. }
            | AgentEvent::ToolOutputDelta { run, .. }
            | AgentEvent::ApprovalRequested { run, .. }
            | AgentEvent::QuestionAsked { run, .. }
            | AgentEvent::Completed { run }
            | AgentEvent::Failed { run, .. }
            | AgentEvent::Cancelled { run } => *run,
        }
    }

    /// Whether this event ends its run.
    pub fn is_terminal(&self) -> bool {
        matches!(self, AgentEvent::Completed { .. } | AgentEvent::Failed { .. } | AgentEvent::Cancelled { .. })
    }
}

/// An [`AgentEvent`] addressed to the session whose run produced it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunEvent {
    pub session: SessionId,
    pub event: AgentEvent,
}
