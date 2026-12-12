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
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
            };
            let context = &mut self.view_mut(id).context;
            changed |= ContextUse { stamp: context.stamp, ..worked } != *context;
            *context = worked;
        }
        changed
    }

    /// `session`'s context, as last worked out.
    pub fn context_use(&self, session: SessionId) -> ContextUse {
        self.views.get(&session).map(|v| v.context).unwrap_or_default()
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

/// The `context-menu` scene: the same conversation, its menu open, with what the provider said
/// of its last request and of the whole session (most of it read from the cache).
pub(crate) fn menu_scene(s: &mut KrampstaApp) {
    scene(s);
    let id = s.selected;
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
}
