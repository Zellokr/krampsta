//! How an agent's event lands in the window: this machine's (from the `AgentHost`, in `pump`)
//! and another machine's (`remote.rs`) alike. What it leaves for `pump` to finish after every
//! event is in ([`Landing`]): the queues of runs that ended, the review panel to redraw.

use krampsta_agent::is_remote;
use krampsta_core::{AgentEvent, SessionId};

use crate::approvals::Asking;
use crate::queue::RunEnd;
use crate::state::KrampstaApp;

/// What landing events left for `pump`.
#[derive(Default)]
pub(crate) struct Landing {
    /// Something visible changed.
    pub(crate) changed: bool,
    /// The review panel needs its diff again.
    pub(crate) panel_dirty: bool,
    /// Runs that ended, for their queues: the session, how, and whether a draft came back first.
    pub(crate) ended: Vec<(SessionId, RunEnd, bool)>,
}

impl KrampstaApp {
    /// Lands `event` of `session`.
    pub(crate) fn land_event(&mut self, session: SessionId, event: AgentEvent, l: &mut Landing) {
        match event {
            // A proposal outlives its run: the tools already build on it.
            AgentEvent::ChangeProposed { call, change, .. } => {
                // Its card shows it (worked out once, here, never in the view).
                self.card_diffs.insert(call, crate::changes::diff_of(&change));
                // Another machine's is written there: it waits over its composer, never in a
                // review of this machine's folders.
                if is_remote(session) {
                    self.propose_remote(session, change);
                    l.changed = true;
                    return;
                }
                // Into its own workspace's review, on screen or not.
                let root = self.root_of(session);
                let staged = self.in_workspace(root.as_deref(), |s| s.stage_proposal_from(session, change));
                l.panel_dirty |= staged.unwrap_or(false);
                l.changed = true;
            }
            AgentEvent::NotSummarized { why, trimmed, .. } => {
                let notice = crate::session_view::NotSummarized { why, trimmed };
                self.view_mut(session).not_summarized = Some(notice);
                l.changed = true;
            }
            AgentEvent::ApprovalRequested { run, call, tool, what } => {
                let copy = crate::approvals::runs_commands(&tool)
                    && self.session(session).is_some_and(|x| crate::approvals::runs_in_copy(x, &call));
                self.ask_from(session, Asking { run, call, tool, what, copy });
                l.changed = true;
            }
            AgentEvent::QuestionAsked { run, call, question, options } => {
                let q = crate::questions::Questioning { run, call, question, options };
                self.question_from(session, q);
                l.changed = true;
            }
            event => {
                if let AgentEvent::ToolCallStarted { run, call } = &event
                    && crate::approvals::runs_commands(&call.name)
                    && self.has_proposals(self.root_of(session).as_deref())
                {
                    self.commands_with_pending_changes.insert((*run, call.id.clone()));
                }
                if event.is_terminal() {
                    self.forget_approvals(event.run());
                    self.forget_questions(event.run());
                    // A run spends from the plan: its limits are asked for again.
                    self.refresh_limits();
                }
                if matches!(event, AgentEvent::Started { .. }) {
                    self.view_mut(session).not_summarized = None;
                }
                if let AgentEvent::Steered { text, .. } = &event {
                    self.steered(session, text);
                }
                let applied = self.session_mut(session).is_some_and(|s| s.apply(&event));
                l.changed |= applied;
                if let AgentEvent::ToolCallFinished { result, .. } = &event {
                    self.call_ended(session, &result.call_id);
                }
                if applied && event.is_terminal() {
                    let failed = matches!(event, AgentEvent::Failed { .. });
                    let given_back = self.finish_image_send(session, event.run(), failed);
                    let end =
                        if matches!(event, AgentEvent::Completed { .. }) { RunEnd::Completed } else { RunEnd::Stopped };
                    l.ended.push((session, end, given_back));
                }
                // Saved at each step's end, not per word: a crash mid-run keeps the
                // finished steps, and no frame writes.
                let step_ended = matches!(event, AgentEvent::ToolCallFinished { .. } | AgentEvent::Steered { .. })
                    || event.is_terminal();
                if applied && event.is_terminal() {
                    // Behind, the window calls the person back.
                    self.needs_attention(session);
                    self.agent_ended(session);
                    // What the run wrote may match the search now.
                    self.sessions_changed();
                }
                if applied && step_ended {
                    self.persist(session);
                }
            }
        }
    }
}
