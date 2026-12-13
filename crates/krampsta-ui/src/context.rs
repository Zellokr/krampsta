//! How much of the context a session's conversation takes, beside its composer: a ring with the
//! share of what the engines send at most (`replay::HISTORY_BUDGET`), from the last summary on.
//! The conversation is summed up by itself at 75 % (`compact::COMPACT_AT`); pressing the ring
//! sums it up now (`AgentHost::compact`), keeping the last turn whole.
//!
//! Worked out when the conversation changes (its messages, a run starting or ending), in `pump`
//! and when a session is shown, never in the view.

use krampsta_agent::{RunRequest, compact, replay};
use krampsta_core::{MessageRole, SessionId};

use crate::state::KrampstaApp;

/// A session's context, and what it was worked out from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextUse {
    stamp: Option<(usize, bool)>,
    /// From 0 to 1 (or past it: the engines then trim).
    pub used: f32,
    /// Something precedes the last turn: a summary can be made now.
    pub can_compact: bool,
    /// About how many bytes the engines send of it (`replay::estimated_bytes`).
    pub bytes: usize,
    /// The prompts sent since the last summary, the current one included.
    pub turns: usize,
    /// How many times it was summed up.
    pub summaries: usize,
    /// What those bytes are, by kind, in [`Kind`]'s order; a kind with none is left out.
    pub parts: Vec<Share>,
}

static NONE: ContextUse =
    ContextUse { stamp: None, used: 0.0, can_compact: false, bytes: 0, turns: 0, summaries: 0, parts: Vec::new() };

/// What a part of the context is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// What the user wrote.
    Prompts,
    /// What the agent wrote back.
    Replies,
    /// Tools called and what they returned, a skill's guide aside.
    Tools,
    /// The skills' guides the agent read.
    Skills,
    /// The summary that stands for the conversation before it.
    Summary,
    /// Instructions kept in the conversation.
    Other,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Prompts => "Your messages",
            Kind::Replies => "Replies",
            Kind::Tools => "Tools",
            Kind::Skills => "Skills",
            Kind::Summary => "Summary",
            Kind::Other => "Instructions",
        }
    }
}

/// One kind's bytes, and, for tools and skills, each one's (by name, the largest first).
#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub kind: Kind,
    pub bytes: usize,
    pub items: Vec<(String, usize)>,
}

/// `history`'s bytes as the engines send them, by kind.
fn shares(history: &[krampsta_core::Message]) -> Vec<Share> {
    let mut parts: Vec<Share> = Vec::new();
    for (piece, bytes) in replay::estimated_pieces(history) {
        let (kind, item) = match piece {
            replay::Piece::Message(m) => match m.role {
                MessageRole::User => (Kind::Prompts, None),
                MessageRole::Assistant => (Kind::Replies, None),
                MessageRole::Summary => (Kind::Summary, None),
                MessageRole::System | MessageRole::Tool => (Kind::Other, None),
            },
            replay::Piece::Call(call) => match crate::loaded_skills::names(call) {
                Some(names) => (Kind::Skills, Some(names)),
                None => (Kind::Tools, Some(call.name.clone())),
            },
        };
        let at = match parts.binary_search_by_key(&kind, |p| p.kind) {
            Ok(at) => at,
            Err(at) => {
                parts.insert(at, Share { kind, bytes: 0, items: Vec::new() });
                at
            }
        };
        let share = &mut parts[at];
        share.bytes += bytes;
        if let Some(name) = item {
            match share.items.iter_mut().find(|(n, _)| *n == name) {
                Some((_, b)) => *b += bytes,
                None => share.items.push((name, bytes)),
            }
        }
    }
    for share in &mut parts {
        share.items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    }
    parts
}

/// The share the conversation is summed up at by itself.
pub fn auto_at() -> f32 {
    ratio(compact::COMPACT_AT)
}

fn ratio(bytes: usize) -> f32 {
    #[expect(clippy::cast_precision_loss, reason = "a share shown as a whole percentage")]
    let share = bytes as f32 / replay::HISTORY_BUDGET as f32;
    share
}

impl KrampstaApp {
    /// Works out again the context of the sessions shown whose conversation changed. True if
    /// one did.
    pub(crate) fn refresh_context(&mut self) -> bool {
        let shown: Vec<SessionId> = self.views.keys().copied().collect();
        let mut changed = false;
        for id in shown {
            let Some(x) = self.session(id) else { continue };
            let stamp = (x.messages.len(), x.status.is_running());
            if self.views.get(&id).is_some_and(|v| v.context.stamp == Some(stamp)) {
                continue;
            }
            let bytes = replay::estimated_bytes(&x.messages);
            let from = replay::start(&x.messages);
            let role = |m: &&krampsta_core::Message, role| m.role == role;
            let worked = ContextUse {
                stamp: Some(stamp),
                used: ratio(bytes),
                can_compact: compact::now(&x.messages).is_some(),
                bytes,
                turns: x.messages[from..].iter().filter(|m| role(m, MessageRole::User)).count(),
                summaries: x.messages.iter().filter(|m| role(m, MessageRole::Summary)).count(),
                parts: shares(&x.messages),
            };
            let context = &mut self.view_mut(id).context;
            changed |= ContextUse { stamp: context.stamp, ..worked.clone() } != *context;
            *context = worked;
        }
        changed
    }

    /// `session`'s context, as last worked out.
    pub fn context_use(&self, session: SessionId) -> &ContextUse {
        self.views.get(&session).map_or(&NONE, |v| &v.context)
    }

    /// Sums up `session`'s conversation now, keeping its last turn whole (the ring's press).
    pub fn compact_now(&mut self, session: SessionId) {
        if self.here_only(session) {
            return;
        }
        self.view_mut(session).context_open = false;
        if !self.context_use(session).can_compact {
            return;
        }
        if let Some(problem) = &self.engine.problem {
            self.notice = Some(problem.to_string());
            return;
        }
        let run = self.agent.next_run_id();
        let Some(x) = self.session_mut(session) else { return };
        if x.reserve(run).is_err() {
            return;
        }
        let request = RunRequest { session, run, history: x.messages.clone(), effort: None };
        if let Err(e) = self.agent.compact(request) {
            if let Some(x) = self.session_mut(session) {
                x.apply(&krampsta_core::AgentEvent::Failed { run, error: e.to_string() });
            }
            self.notice = Some(e.to_string());
        }
    }
}

/// The `context` scene: a long conversation at 60 % of its context, the ring beside the composer.
pub(crate) fn scene(s: &mut KrampstaApp) {
    let id = s.new_session();
    let Some(x) = s.session_mut(id) else { return };
    x.title = "Trace the slow startup".into();
    // About a tenth of the budget per answer: a trace of the startup, line by line.
    let line = "startup: load_history read 1 session file, parsed its messages and its images in 4.2 ms\n";
    let turn = line.repeat(replay::HISTORY_BUDGET / 10 / line.len());
    for n in 0..6 {
        x.push_message(MessageRole::User, format!("Step {n}: look at the next part of the startup."));
        x.push_message(MessageRole::Assistant, format!("Read it.\n\n```text\n{turn}\n```"));
    }
    x.push_message(MessageRole::User, "Where does the time go?");
    x.push_message(MessageRole::Assistant, "Most of it is spent loading the history before the first frame.");
    s.refresh_context();
}

/// The `context-menu` scene: a conversation that read two skills and used several tools, its menu
/// open, with what the provider said of its last request and of the whole session (most of it
/// read from the cache).
pub(crate) fn menu_scene(s: &mut KrampstaApp) {
    use krampsta_core::{AgentEvent, RunId, ToolCall, ToolCallId, ToolResult};
    /// A tool, its arguments and what it returned.
    type Call = (&'static str, String, String);
    let id = s.new_session();
    let Some(x) = s.session_mut(id) else { return };
    x.title = "Trace the slow startup".into();
    let read = |path: &str| serde_json::json!({ "path": path }).to_string();
    let skill = |name: &str| read(&format!(".agents/skills/{name}/SKILL.md"));
    let line = "startup: load_history read 1 session file, parsed its messages and its images in 4.2 ms\n";
    let sized = |kb: usize| line.repeat(kb * 1024 / line.len());
    let turns: [(&str, Vec<Call>); 3] = [
        (
            "Why does the window take a second to show up?",
            vec![
                ("read_file", skill("verify-ui"), sized(6)),
                ("read_file", read("crates/krampsta-app/src/main.rs"), sized(7)),
                ("read_file", read("crates/krampsta-store/src/lib.rs"), sized(7)),
                ("grep", r#"{"pattern":"load_history"}"#.into(), sized(4)),
            ],
        ),
        (
            "Measure it, then move the history load off the first frame.",
            vec![
                ("read_file", skill("rune-api"), sized(3)),
                ("run_command", r#"{"command":"cargo run --release -- --profile perf"}"#.into(), sized(8)),
                ("read_file", read("crates/krampsta-ui/src/state.rs"), sized(8)),
                ("edit_file", r#"{"path":"crates/krampsta-ui/src/state.rs"}"#.into(), sized(1)),
            ],
        ),
        ("Check it again.", vec![("run_command", r#"{"command":"cargo test -p krampsta-store"}"#.into(), sized(5))]),
    ];
    for (n, (prompt, calls)) in (1..).zip(turns) {
        let run = RunId(n);
        if x.submit(prompt, run).is_err() {
            return;
        }
        x.apply(&AgentEvent::Started { run });
        for (i, (name, arguments, output)) in calls.into_iter().enumerate() {
            let call_id = ToolCallId(format!("{n}-{i}"));
            let call = ToolCall { id: call_id.clone(), name: name.into(), arguments };
            x.apply(&AgentEvent::ToolCallStarted { run, call });
            let result = ToolResult { call_id, output, is_error: false, image: None };
            x.apply(&AgentEvent::ToolCallFinished { run, result });
        }
        let text = "Most of the startup goes to loading the history before the first frame. ".repeat(20);
        x.apply(&AgentEvent::TextDelta { run, text });
        x.apply(&AgentEvent::Completed { run });
    }
    s.refresh_context();
    if let Some(x) = s.session_mut(id) {
        x.usage = krampsta_core::Usage::new(184_200, 6_310).with_cached(151_040);
        x.last_usage = krampsta_core::Usage::new(21_480, 412).with_cached(20_992);
    }
    s.view_mut(id).context_open = true;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::MessageRole;

    use super::*;

    #[test]
    fn the_share_follows_the_conversation_and_a_summary_needs_an_earlier_turn() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let id = app.new_session();
        app.refresh_context();
        assert!(!app.context_use(id).can_compact, "empty: nothing to sum up");
        let x = app.session_mut(id).unwrap();
        x.push_message(MessageRole::User, "first");
        x.push_message(MessageRole::Assistant, "x".repeat(replay::HISTORY_BUDGET / 4));
        x.push_message(MessageRole::User, "second");
        x.push_message(MessageRole::Assistant, "ok");
        assert!(app.refresh_context());
        let context = app.context_use(id);
        assert!(context.can_compact, "the first turn can go into a summary");
        assert!((0.25..0.3).contains(&context.used), "{}", context.used);
        assert!(!app.refresh_context(), "nothing changed since");
        assert!((auto_at() - 0.75).abs() < f32::EPSILON);
    }

    #[test]
    fn the_context_is_split_by_kind_and_a_skills_guide_is_not_a_tool() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        menu_scene(&mut app);
        let context = app.context_use(app.selected).clone();
        let kinds: Vec<Kind> = context.parts.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [Kind::Prompts, Kind::Replies, Kind::Tools, Kind::Skills]);
        assert_eq!(context.parts.iter().map(|p| p.bytes).sum::<usize>(), context.bytes, "the parts add up");
        let names = |kind| -> Vec<String> {
            let part = context.parts.iter().find(|p| p.kind == kind).unwrap();
            part.items.iter().map(|(n, _)| n.clone()).collect()
        };
        assert_eq!(names(Kind::Skills), ["verify-ui", "rune-api"], "by name, the largest first");
        assert_eq!(names(Kind::Tools)[0], "read_file");
        assert!(!names(Kind::Tools).contains(&"verify-ui".to_owned()));
    }
}
