//! A session as it is written to disk: one JSON document per session.
//!
//! The on-disk shape is its own set of types, so the domain model can change without breaking
//! saved history, and what only matters while a run is live (the run it accepts events from, a
//! running command's output) is never written.

use krampsta_core::{
    AgentStatus, Day, DayUsage, FileWrite, Message, MessageId, MessageRole, ModelUsage, RunId, Session, SessionId,
    ToolCall, ToolCallId, ToolResult, Usage,
};
use serde::{Deserialize, Serialize};

/// Bumped when the shape changes in a way older builds can't read. 2: the `summary` role.
pub const VERSION: u32 = 2;

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedSession {
    pub version: u32,
    pub id: u64,
    pub title: String,
    /// The project folder; absent in sessions saved before projects (they take the open one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<std::path::PathBuf>,
    pub status: SavedStatus,
    /// Yolo mode; absent when off, and in sessions saved before it existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub yolo: bool,
    #[serde(default)]
    pub usage: SavedUsage,
    /// The last request's tokens; absent when none, and in sessions saved before it was kept.
    #[serde(default, skip_serializing_if = "SavedUsage::is_empty")]
    pub last_usage: SavedUsage,
    /// The same tokens by model; absent in sessions saved before it was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_model: Vec<SavedModelUsage>,
    /// The same tokens by day (and model); absent in sessions saved before it was kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_day: Vec<SavedDayUsage>,
    pub messages: Vec<SavedMessage>,
    /// The files Krampsta wrote for the session, for a rewind; absent when none (and in
    /// sessions saved before checkpoints).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writes: Vec<SavedWrite>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedWrite {
    pub turn: u64,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub after: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedModelUsage {
    pub provider: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cached: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_write: u64,
}

/// Tokens used on a day, `day` as `2026-12-09`; `provider` and `model` absent when billed to none.
#[derive(Debug, Serialize, Deserialize)]
pub struct SavedDayUsage {
    pub day: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub input: u64,
    pub output: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cached: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_write: u64,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes the field by reference")]
fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// `2026-12-09` as a day; anything else is `None`.
fn parse_day(text: &str) -> Option<Day> {
    let mut parts = text.splitn(3, '-').map(str::parse::<u32>);
    let (Some(Ok(y)), Some(Ok(m)), Some(Ok(d))) = (parts.next(), parts.next(), parts.next()) else { return None };
    let day = Day::from_ymd(i32::try_from(y).ok()?, m, d);
    (day.ymd() == (i32::try_from(y).ok()?, m, d)).then_some(day)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavedStatus {
    Idle,
    Running,
    Completed,
    Failed { error: String },
    Cancelled,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SavedUsage {
    pub input: u64,
    pub output: u64,
    /// The part of `input` read from the provider's cache (absent in older files).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cached: u64,
    /// The part of `input` written to the provider's cache (absent in older files).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub cache_write: u64,
}

impl SavedUsage {
    fn from_usage(usage: Usage) -> Self {
        SavedUsage { input: usage.input, output: usage.output, cached: usage.cached, cache_write: usage.cache_write }
    }

    fn usage(&self) -> Usage {
        Usage::new(self.input, self.output).with_cached(self.cached).with_cache_write(self.cache_write)
    }

    fn is_empty(&self) -> bool {
        self.input == 0 && self.output == 0
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedRole {
    User,
    Assistant,
    System,
    Tool,
    Summary,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedMessage {
    pub id: u64,
    pub role: SavedRole,
    pub content: String,
    /// The files in `images/` that hold its images, in order (`images.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// The first of them, alone, as builds before several images read it (they ignore
    /// `images`, and still show that one). Read only when `images` is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// Its image as base64, as the first builds with images wrote it into the JSON; read, never
    /// written (the next save moves it to a file). Also where `read_session` puts the file's.
    #[serde(default, skip_serializing)]
    pub image_png: Option<String>,
    /// The images read from its files, as base64 (`read_session` fills it in).
    #[serde(skip)]
    pub loaded: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reasoning: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<SavedCall>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_results: Vec<SavedResult>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
    /// Where in the message's text it came (`Message::tool_text_at`); absent in sessions saved
    /// before it was kept, which show their calls before the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_at: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SavedResult {
    pub call_id: String,
    pub output: String,
    #[serde(default)]
    pub is_error: bool,
}

impl SavedSession {
    pub fn from_session(s: &Session) -> Self {
        SavedSession {
            version: VERSION,
            id: s.id.0,
            title: s.title.clone(),
            project: s.project.clone(),
            yolo: s.yolo,
            status: match &s.status {
                AgentStatus::Idle => SavedStatus::Idle,
                AgentStatus::Running => SavedStatus::Running,
                AgentStatus::Completed => SavedStatus::Completed,
                AgentStatus::Failed { error } => SavedStatus::Failed { error: error.clone() },
                AgentStatus::Cancelled => SavedStatus::Cancelled,
            },
            usage: SavedUsage::from_usage(s.usage),
            last_usage: SavedUsage::from_usage(s.last_usage),
            by_model: s
                .by_model
                .iter()
                .map(|m| SavedModelUsage {
                    provider: m.provider.clone(),
                    model: m.model.clone(),
                    input: m.usage.input,
                    output: m.usage.output,
                    cached: m.usage.cached,
                    cache_write: m.usage.cache_write,
                })
                .collect(),
            by_day: s
                .by_day
                .iter()
                .map(|d| SavedDayUsage {
                    day: d.day.to_string(),
                    provider: d.model.as_ref().map(|(p, _)| p.clone()),
                    model: d.model.as_ref().map(|(_, m)| m.clone()),
                    input: d.usage.input,
                    output: d.usage.output,
                    cached: d.usage.cached,
                    cache_write: d.usage.cache_write,
                })
                .collect(),
            messages: s.messages.iter().map(|m| SavedMessage::from_message(s.id, m)).collect(),
            writes: s
                .writes()
                .iter()
                .map(|w| SavedWrite {
                    turn: w.turn.0,
                    path: w.path.clone(),
                    before: w.before.as_deref().map(str::to_owned),
                    after: w.after.to_string(),
                })
                .collect(),
        }
    }

    pub fn into_session(self) -> Session {
        let status = match self.status {
            SavedStatus::Idle => AgentStatus::Idle,
            SavedStatus::Running => AgentStatus::Running,
            SavedStatus::Completed => AgentStatus::Completed,
            SavedStatus::Failed { error } => AgentStatus::Failed { error },
            SavedStatus::Cancelled => AgentStatus::Cancelled,
        };
        let usage = self.usage.usage();
        let messages = self.messages.into_iter().map(SavedMessage::into_message).collect();
        let mut session = Session::restore(SessionId(self.id), self.title, messages, status, usage);
        session.project = self.project;
        session.yolo = self.yolo;
        session.last_usage = self.last_usage.usage();
        for w in self.writes {
            session.record_write(FileWrite {
                turn: MessageId(w.turn),
                path: w.path,
                before: w.before.map(Into::into),
                after: w.after.into(),
            });
        }
        session.by_model = self
            .by_model
            .into_iter()
            .map(|m| ModelUsage {
                provider: m.provider,
                model: m.model,
                usage: Usage::new(m.input, m.output).with_cached(m.cached).with_cache_write(m.cache_write),
            })
            .collect();
        // A day that doesn't read (edited by hand) is dropped: its tokens still count in the totals.
        session.by_day = self
            .by_day
            .into_iter()
            .filter_map(|d| {
                let model = d.provider.zip(d.model);
                Some(DayUsage {
                    day: parse_day(&d.day)?,
                    model,
                    usage: Usage::new(d.input, d.output).with_cached(d.cached).with_cache_write(d.cache_write),
                })
            })
            .collect();
        session
    }
}

impl SavedMessage {
    fn from_message(session: SessionId, m: &Message) -> Self {
        SavedMessage {
            id: m.id.0,
            role: match m.role {
                MessageRole::User => SavedRole::User,
                MessageRole::Assistant => SavedRole::Assistant,
                MessageRole::System => SavedRole::System,
                MessageRole::Tool => SavedRole::Tool,
                MessageRole::Summary => SavedRole::Summary,
            },
            content: m.content.clone(),
            images: (0..m.images.len()).map(|i| crate::images::name(session, m.id, i)).collect(),
            image: (!m.images.is_empty()).then(|| crate::images::name(session, m.id, 0)),
            image_png: None,
            loaded: Vec::new(),
            reasoning: m.reasoning.clone(),
            run: m.run.map(|r| r.0),
            tool_calls: m
                .tool_calls
                .iter()
                .enumerate()
                .map(|(i, c)| SavedCall {
                    id: c.id.0.clone(),
                    name: c.name.clone(),
                    arguments: c.arguments.clone(),
                    text_at: m.tool_text_at.get(i).copied(),
                })
                .collect(),
            tool_results: m
                .tool_results
                .iter()
                .map(|r| SavedResult { call_id: r.call_id.0.clone(), output: r.output.clone(), is_error: r.is_error })
                .collect(),
        }
    }

    fn into_message(self) -> Message {
        let role = match self.role {
            SavedRole::User => MessageRole::User,
            SavedRole::Assistant => MessageRole::Assistant,
            SavedRole::System => MessageRole::System,
            SavedRole::Tool => MessageRole::Tool,
            SavedRole::Summary => MessageRole::Summary,
        };
        let mut message = Message::new(MessageId(self.id), role, self.content);
        message.images = self.image_png.into_iter().chain(self.loaded).map(Into::into).collect();
        message.reasoning = self.reasoning;
        message.run = self.run.map(RunId);
        // All or nothing: a message either knows where each call came or shows them first.
        message.tool_text_at =
            self.tool_calls.iter().map(|c| c.text_at).collect::<Option<Vec<_>>>().unwrap_or_default();
        message.tool_calls = self
            .tool_calls
            .into_iter()
            .map(|c| ToolCall { id: ToolCallId(c.id), name: c.name, arguments: c.arguments })
            .collect();
        message.tool_results = self
            .tool_results
            .into_iter()
            .map(|r| ToolResult { call_id: ToolCallId(r.call_id), output: r.output, is_error: r.is_error, image: None })
            .collect();
        message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_day_reads_back_and_a_wrong_one_does_not() {
        assert_eq!(parse_day("2026-12-09"), Some(Day::from_ymd(2026, 12, 9)));
        assert_eq!(parse_day(&Day::from_ymd(2024, 2, 29).to_string()), Some(Day::from_ymd(2024, 2, 29)));
        for wrong in ["", "2026-12", "2026-13-01", "2026-02-30", "yesterday", "2026-12-09-1"] {
            assert_eq!(parse_day(wrong), None, "{wrong}");
        }
    }
}
