//! The agent's plan at the top of the conversation: a pill with how far along it is ("Plan 2/4")
//! and the step at work, that unfolds into every step. It follows the latest `update_plan` call
//! since the user last wrote, while the agent works or steps remain.
//!
//! Worked out when the conversation changes, in `pump` and when a session is shown, never in
//! the view.

use krampsta_agent::plan::{self, Plan};
use krampsta_core::{MessageRole, Session, SessionId};
use rune::{El, col, icon, row, text};
use rune_kit::Kit;

use crate::components::{icons, tool_card};
use crate::keys;
use crate::state::KrampstaApp;

/// A session's plan, what it was worked out from, and whether its steps show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanPill {
    stamp: Option<(usize, usize, usize, bool)>,
    pub plan: Option<Plan>,
    /// The pill is unfolded into the steps.
    pub open: bool,
}

/// What the plan of `session` depends on: its messages, the calls and results of the last one,
/// and whether the agent works.
fn stamp(session: &Session) -> (usize, usize, usize, bool) {
    let last = session.messages.last();
    (
        session.messages.len(),
        last.map_or(0, |m| m.tool_calls.len()),
        last.map_or(0, |m| m.tool_results.len()),
        session.status.is_running(),
    )
}

/// The latest plan since the user last wrote, if the agent works or steps remain.
pub(crate) fn current_plan(session: &Session) -> Option<Plan> {
    // A message written during a run (a steer) doesn't start a turn.
    let turn =
        session.messages.iter().rposition(|m| m.role == MessageRole::User && m.run.is_none()).map_or(0, |i| i + 1);
    let latest = session.messages[turn..].iter().rev().find_map(|m| {
        m.tool_calls.iter().rev().filter(|c| c.name == plan::TOOL).find_map(|c| {
            let failed = m.tool_results.iter().any(|r| r.call_id == c.id && r.is_error);
            if failed { None } else { Plan::parse(&c.arguments).ok() }
        })
    })?;
    let unfinished = latest.completed() < latest.steps.len();
    (unfinished || session.status.is_running()).then_some(latest)
}

impl KrampstaApp {
    /// Works out again the plan of the sessions shown whose conversation changed. True if one
    /// did.
    pub(crate) fn refresh_plans(&mut self) -> bool {
        let shown: Vec<SessionId> = self.views.keys().copied().collect();
        let mut changed = false;
        for id in shown {
            let Some(x) = self.session(id) else { continue };
            let now = stamp(x);
            if self.views.get(&id).is_some_and(|v| v.plan.stamp == Some(now)) {
                continue;
            }
            let found = current_plan(x);
            let pill = &mut self.view_mut(id).plan;
            pill.stamp = Some(now);
            if pill.plan != found {
                // A plan gone folds the pill for the next one.
                pill.open &= found.is_some();
                pill.plan = found;
                changed = true;
            }
        }
        changed
    }

    /// `session`'s plan pill, as last worked out.
    pub fn plan_pill(&self, session: SessionId) -> Option<&PlanPill> {
        self.views.get(&session).filter(|v| v.plan.plan.is_some()).map(|v| &v.plan)
    }

    /// Unfolds the pill into the steps, or folds it.
    pub fn toggle_plan(&mut self, session: SessionId) {
        let pill = &mut self.view_mut(session).plan;
        pill.open = !pill.open && pill.plan.is_some();
    }
}

/// The pill, and under it the steps when unfolded, floating over the conversation's top edge.
pub fn view(s: &KrampstaApp, session: SessionId, k: &Kit) -> Option<El> {
    let pill = s.plan_pill(session)?;
    let plan = pill.plan.as_ref()?;
    let (done, total) = (plan.completed(), plan.steps.len());
    let mut button = row()
        .key(keys::PLAN_PILL)
        .role("button")
        .label(format!("Plan, {done} of {total} steps done"))
        .expanded(pill.open)
        .focusable(true)
        .focus_ring(2.0, 0.0, k.c.border_focus)
        .h(30.0)
        .max_w(460.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .radius(999.0)
        .fill(k.c.layer_01)
        .hover(k.c.hover)
        .border(1.0, k.c.border_weak)
        .on_press(move |s: &mut KrampstaApp| s.toggle_plan(session))
        .child(icon(&icons::CHECKLIST, 14.0).color(k.c.icon_muted))
        .child(text("Plan").font(k.ty.ui_medium).color(k.c.text_base))
        .child(text(format!("{done}/{total}")).font(k.ty.small).color(k.c.text_muted));
    if let Some(step) = plan.current().filter(|_| !pill.open) {
        button = button
            .child(text("·").font(k.ty.small).color(k.c.text_faint))
            .child(text(step.text.clone()).font(k.ty.small).color(k.c.text_muted).truncate().shrink().min_w(0.0));
    }
    let chevron = if pill.open { &icons::CHEVRON_DOWN } else { &icons::CHEVRON_RIGHT };
    button = button.child(icon(chevron, 12.0).color(k.c.icon_muted));
    let mut column = col().items_center().gap(6.0).child(k.elevate(button, &k.elevation.raised));
    if pill.open {
        let card = col()
            .key(keys::PLAN_STEPS)
            .role("list")
            .label("Plan steps")
            .w(420.0)
            .padding(12.0)
            .gap(6.0)
            .radius(k.radius.md)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_weak)
            .children(tool_card::plan_steps(plan, k));
        column = column.child(k.elevate(card, &k.elevation.md));
    }
    Some(row().pin(Some(0.0), Some(10.0), Some(0.0), None).justify_center().child(column))
}

/// The `plan-pill` scene: the agent at the second of four steps, the pill unfolded.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::scenes::plan(s);
    let id = s.selected;
    s.refresh_plans();
    s.toggle_plan(id);
}

#[cfg(test)]
mod tests {
    use krampsta_core::{AgentEvent, RunId, SessionId, ToolCall, ToolCallId, ToolResult};

    use super::*;

    fn call(n: u32, steps: &[(&str, &str)]) -> ToolCall {
        let steps: Vec<_> = steps.iter().map(|(t, st)| serde_json::json!({"step": t, "status": st})).collect();
        ToolCall {
            id: ToolCallId(format!("p{n}")),
            name: plan::TOOL.into(),
            arguments: serde_json::json!({ "steps": steps }).to_string(),
        }
    }

    fn running() -> (Session, RunId) {
        let mut s = Session::new(SessionId(1));
        s.push_message(MessageRole::User, "Speed it up");
        let run = RunId(7);
        s.reserve(run).unwrap();
        s.apply(&AgentEvent::Started { run });
        (s, run)
    }

    #[test]
    fn the_latest_plan_of_the_turn_shows_while_steps_remain() {
        let (mut s, run) = running();
        assert_eq!(current_plan(&s), None);
        s.apply(&AgentEvent::ToolCallStarted { run, call: call(1, &[("a", "in_progress"), ("b", "pending")]) });
        s.apply(&AgentEvent::ToolCallStarted { run, call: call(2, &[("a", "completed"), ("b", "in_progress")]) });
        let plan = current_plan(&s).unwrap();
        assert_eq!((plan.completed(), plan.current().unwrap().text.as_str()), (1, "b"));

        s.apply(&AgentEvent::ToolCallStarted { run, call: call(3, &[("a", "completed"), ("b", "completed")]) });
        assert!(current_plan(&s).is_some(), "all done, but the agent still works");
        s.apply(&AgentEvent::Completed { run });
        assert_eq!(current_plan(&s), None, "done and finished: it goes");
    }

    #[test]
    fn a_new_prompt_or_a_failed_call_leaves_no_plan() {
        let (mut s, run) = running();
        let failed = call(1, &[("a", "in_progress")]);
        s.apply(&AgentEvent::ToolCallStarted { run, call: failed.clone() });
        s.apply(&AgentEvent::ToolCallFinished {
            run,
            result: ToolResult { call_id: failed.id, output: "bad".into(), is_error: true, image: None },
        });
        assert_eq!(current_plan(&s), None);

        s.apply(&AgentEvent::ToolCallStarted { run, call: call(2, &[("a", "in_progress")]) });
        s.apply(&AgentEvent::Cancelled { run });
        assert!(current_plan(&s).is_some(), "stopped half way: the steps left still show");
        s.push_message(MessageRole::User, "Something else");
        assert_eq!(current_plan(&s), None, "a new prompt starts afresh");
    }

    #[test]
    fn the_pill_follows_the_plan_and_unfolds_into_its_steps() {
        use std::sync::Arc;

        use krampsta_agent::{MockCatalog, MockConfig};

        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        crate::scenes::plan(&mut app);
        let id = app.selected;
        assert!(app.refresh_plans(), "the scene's plan was found");
        assert!(!app.refresh_plans(), "nothing changed since");
        let pill = app.plan_pill(id).unwrap();
        assert_eq!((pill.plan.as_ref().unwrap().completed(), pill.open), (1, false));
        app.toggle_plan(id);
        assert!(app.plan_pill(id).unwrap().open);

        app.session_mut(id).unwrap().push_message(MessageRole::User, "Now the docs");
        assert!(app.refresh_plans());
        assert!(app.plan_pill(id).is_none(), "a new prompt: no plan yet");
        assert!(!app.views[&id].plan.open, "and the next one starts folded");
    }
}
