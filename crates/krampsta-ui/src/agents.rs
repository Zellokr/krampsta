//! The "Agents" view: every session that ran an agent since the app opened, at once, as live
//! cards (`views/agents.rs`), so many agents can be watched and steered without switching
//! between them. Here, which sessions it shows and what its buttons do, and the shortcut to the
//! next agent that waits for the person.

use std::collections::HashSet;

use krampsta_agent::Decision;
use krampsta_core::{Session, SessionId, ToolCall};

use crate::approvals::Asking;
use rune::{TextEdit, Tx};

use crate::center::Center;
use crate::state::{KrampstaApp, Screen, Source};

/// The view's state: the sessions that ran this launch (whether it is up is `KrampstaApp::center`).
#[derive(Debug, Default)]
pub struct Agents {
    /// The sessions that started a run since the app opened, the latest first.
    ran: Vec<SessionId>,
    /// The sessions whose run ended on its own or failed and that the person hasn't opened
    /// since: they wait for an answer.
    unanswered: HashSet<SessionId>,
    /// The card the last jump to a waiting agent went to, with the view up.
    pub jumped: Option<SessionId>,
    /// What each card's workspace has checked out (`card_branch.rs`).
    pub checkouts: crate::card_branch::CardBranches,
    /// Why the last message written on a card couldn't go, and whose card it was.
    pub problem: Option<(SessionId, String)>,
}

impl Agents {
    /// `start_run`: `session` started a run; its card goes first.
    pub(crate) fn ran(&mut self, session: SessionId) {
        self.ran.retain(|id| *id != session);
        self.ran.insert(0, session);
        self.unanswered.remove(&session);
    }

    /// `select`: the person opened `session`, so it no longer waits for them to look.
    pub(crate) fn opened(&mut self, session: SessionId) {
        self.unanswered.remove(&session);
    }
}

impl KrampstaApp {
    pub fn toggle_agents(&mut self) {
        self.toggle_center(Center::Agents);
        if self.agents_shown() {
            self.read_card_branches();
        }
    }

    /// Shows the view, from Settings too.
    pub fn show_agents(&mut self) {
        self.screen = Screen::Chat;
        self.center = Center::Agents;
        self.read_card_branches();
    }

    /// `pump`: `session`'s run ended. Unless the person stopped it or is looking at it, it waits
    /// for their answer.
    pub(crate) fn agent_ended(&mut self, session: SessionId) {
        let stopped = self.session(session).is_some_and(|x| matches!(x.status, krampsta_core::AgentStatus::Cancelled));
        let watching = self.attention.focused
            && self.screen == Screen::Chat
            && self.center == Center::Conversation
            && self.selected == session;
        if !stopped && !watching {
            self.agents.unanswered.insert(session);
        }
    }

    /// Whether `x` waits for the person: to allow a call, to answer its question, or to answer
    /// what it said.
    pub fn waits_for_you(&self, x: &Session) -> bool {
        self.asking_in(x).is_some()
            || self.questioned_in(x)
            || (!x.status.is_running() && self.agents.unanswered.contains(&x.id))
    }

    /// The next agent that waits for the person, in the cards' order: after the card last
    /// jumped to with the view up, else after the session on screen; round to the first.
    pub fn next_waiting(&self) -> Option<SessionId> {
        let shown = self.agent_sessions();
        let current = if self.agents_shown() { self.agents.jumped } else { Some(self.selected) };
        let from = current.and_then(|c| shown.iter().position(|x| x.id == c)).map_or(0, |i| i + 1);
        (0..shown.len()).map(|n| shown[(from + n) % shown.len()]).find(|x| self.waits_for_you(x)).map(|x| x.id)
    }

    /// The shortcut: to the next agent that waits for the person: its card with the view up
    /// (answered there), else its conversation.
    pub fn jump_to_waiting(&mut self, tx: &mut Tx) {
        let Some(id) = self.next_waiting() else {
            self.notice = Some("No agent is waiting for you.".into());
            return;
        };
        if self.screen == Screen::Chat && self.agents_shown() {
            self.agents.jumped = Some(id);
            tx.scroll_into_view(crate::keys::agent_card(id));
        } else {
            self.open_agent(id);
        }
    }

    /// Leaves the view for `session`'s conversation.
    pub fn open_agent(&mut self, session: SessionId) {
        self.select(session);
        self.center = Center::Conversation;
    }

    /// The sessions the view shows: those that ran this launch and still exist, the ones that
    /// ask for permission first, then those at work, those waiting for an answer, then the rest;
    /// the latest first within each.
    pub fn agent_sessions(&self) -> Vec<&Session> {
        let mut shown: Vec<&Session> = self.agents.ran.iter().filter_map(|id| self.session(*id)).collect();
        // Stable: the latest first stays within each kind.
        shown.sort_by_key(|x| {
            if self.asking_in(x).is_some() || self.questioned_in(x) {
                0
            } else if x.status.is_running() {
                1
            } else if self.agents.unanswered.contains(&x.id) {
                2
            } else {
                3
            }
        });
        shown
    }

    /// The call `x`'s run waits on the person for, if any.
    pub fn asking_in(&self, x: &Session) -> Option<&Asking> {
        let run = x.active_run()?;
        self.approvals.iter().find(|a| a.run == run)
    }

    /// Answers the first call `session`'s run waits on, from its card rather than the dialog.
    pub fn answer_in(&mut self, session: SessionId, decision: Decision) {
        if self.validating_changes() && !matches!(decision, Decision::Deny) {
            return;
        }
        let Some(run) = self.session(session).and_then(Session::active_run) else { return };
        if let Some(at) = self.approvals.iter().position(|a| a.run == run)
            && let Some(a) = self.approvals.remove(at)
        {
            // False when the run already ended: nothing waits, nothing to do.
            self.agent.answer(a.run, &a.call, decision);
        }
    }

    /// Enter on `session`'s card: while its agent works, what was typed goes to it now and it
    /// reads it before its next step (as Ctrl+Enter in the composer); else it is the next message.
    pub fn send_from_card(&mut self, session: SessionId) {
        let text = self.views.get(&session).map(|v| v.card_draft.text.trim().to_owned()).unwrap_or_default();
        if text.is_empty() {
            return;
        }
        self.agents.problem = None;
        if self.session(session).is_some_and(|x| x.status.is_running()) {
            // Through the queue: if the agent can't take it now, it goes when the run ends.
            let view = self.view_mut(session);
            view.queued.push(text);
            let last = view.queued.len() - 1;
            self.steer_queued(session, last);
        } else if let Err(why) = self.start_run(session, &text, Source::Queue) {
            // The text stays on the card, with why under it.
            self.agents.problem = Some((session, why.to_string()));
            return;
        }
        self.view_mut(session).card_draft = TextEdit::new("");
    }

    /// Stops `session`'s run. Returns whether one was running.
    pub fn stop_agent(&mut self, session: SessionId) -> bool {
        match self.session(session).and_then(Session::active_run) {
            Some(run) => self.agent.cancel(run),
            None => false,
        }
    }
}

/// The call `x`'s run is making now: the last one of its latest message with no result yet.
pub fn current_call(x: &Session) -> Option<&ToolCall> {
    let run = x.active_run()?;
    let m = x.messages.iter().rev().find(|m| m.run == Some(run))?;
    m.tool_calls.iter().rev().find(|c| !m.tool_results.iter().any(|r| r.call_id == c.id))
}

/// The change `x`'s agent made last (the latest call with a diff), as its card shows it: each new
/// edit takes its place, so the card follows the work as it goes.
pub fn latest_change<'a>(s: &'a KrampstaApp, x: &Session) -> Option<&'a rune_kit::diff::FileDiff> {
    x.messages.iter().rev().flat_map(|m| m.tool_calls.iter().rev()).find_map(|c| s.card_diffs.get(&c.id))
}

/// The last line `x`'s agent wrote, for its card: of its latest reply, trimmed.
pub fn last_line(x: &Session) -> Option<&str> {
    let m = x.messages.iter().rev().find(|m| m.role == krampsta_core::MessageRole::Assistant)?;
    m.content.lines().rev().map(str::trim).find(|l| !l.is_empty())
}

/// The `agents` scene: four agents that ran this launch, in two workspaces: one waits for a
/// command, two are at work, one is done.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use krampsta_core::{AgentEvent, RunId, ToolCallId};

    s.project = Some(crate::sample::project());
    let rune = std::path::PathBuf::from("/Users/you/code/rune");
    let stage =
        |s: &mut KrampstaApp, run: u64, prompt: &str, said: &str, call: Option<(&str, &str)>, elsewhere: bool| {
            let id = s.new_session();
            let run = RunId(run);
            if let Some(x) = s.session_mut(id) {
                x.title = prompt.to_owned();
                if elsewhere {
                    x.project = Some(rune.clone());
                }
                if x.submit(prompt, run).is_ok() {
                    x.apply(&AgentEvent::Started { run });
                    x.apply(&AgentEvent::TextDelta { run, text: said.to_owned() });
                    if let Some((name, arguments)) = call {
                        let call = ToolCall {
                            id: ToolCallId(format!("scene-agents-{}", run.0)),
                            name: name.to_owned(),
                            arguments: arguments.to_owned(),
                        };
                        x.apply(&AgentEvent::ToolCallStarted { run, call });
                    }
                }
            }
            s.agents.ran(id);
            (id, run)
        };
    let (done, run) = stage(
        s,
        41,
        "Add jitter to the retry backoff",
        "Done: the backoff now adds up to 20% jitter, and the tests pass.",
        None,
        false,
    );
    // Two changes it proposed, waiting for review: its card lists both and shows the latest.
    for (i, change) in crate::sample::changes().into_iter().take(2).enumerate() {
        let call = ToolCall {
            id: ToolCallId(format!("scene-agents-edit-{i}")),
            name: "edit_file".into(),
            arguments: format!(r#"{{"path": "{}"}}"#, change.path),
        };
        let result = krampsta_core::ToolResult {
            call_id: call.id.clone(),
            output: format!("Proposed a change to {} for review.", change.path),
            is_error: false,
            image: None,
        };
        if let Some(x) = s.session_mut(done) {
            x.apply(&AgentEvent::ToolCallStarted { run, call: call.clone() });
            x.apply(&AgentEvent::ToolCallFinished { run, result });
        }
        s.card_diffs.insert(call.id, crate::changes::diff_of(&change));
        s.stage_proposal_from(done, change);
    }
    if let Some(x) = s.session_mut(done) {
        x.apply(&AgentEvent::Completed { run });
    }
    // Finished while the person looked elsewhere: its turn to be answered.
    s.agents.unanswered.insert(done);
    s.refresh_touched();
    stage(
        s,
        42,
        "Fade the scroll bar at rest",
        "The bar now fades after 800 ms. Checking the other scroll views next.",
        Some(("read_file", r#"{"path": "crates/rune-kit/src/scroll_bar.rs"}"#)),
        true,
    );
    let (asked, _) = stage(
        s,
        43,
        "Find where the configuration is loaded",
        "It starts in `main.rs`, which calls `Config::load`.",
        Some(("search", r#"{"query": "fn load"}"#)),
        false,
    );
    // Told something from its card, not read yet.
    s.view_mut(asked).steering.push("Only the user's settings, not the defaults".into());
    // It works in a worktree of its own; the others on their repository's branch.
    let home = s.session(done).and_then(|x| x.project.clone());
    let worktree = std::path::PathBuf::from("/Users/you/code/krampsta.worktrees/config-loading");
    if let Some(x) = s.session_mut(asked) {
        x.project = Some(worktree.clone());
    }
    if !s.is_open(&worktree) {
        s.parked.push(crate::workspaces::Workspace {
            project: Some(crate::projects::ProjectInfo { root: worktree.clone(), name: "config-loading".into() }),
            ..Default::default()
        });
    }
    let checkouts = &mut s.agents.checkouts;
    checkouts.set(worktree, crate::card_branch::Checkout::Branch("config-loading".into()));
    checkouts.set("/Users/you/code/rune".into(), crate::card_branch::Checkout::Branch("fade-scroll-bar".into()));
    if let Some(home) = home {
        checkouts.set(home, crate::card_branch::Checkout::Branch("main".into()));
    }
    let (_, run) = stage(
        s,
        44,
        "Clean the build and run the tests",
        "I will clean the build first, so nothing stale is tested.",
        Some(("run_command", r#"{"command": "cargo clean && cargo test --workspace"}"#)),
        false,
    );
    s.ask(Asking {
        copy: false,
        run,
        call: ToolCallId(format!("scene-agents-{}", run.0)),
        tool: "run_command".into(),
        what: "cargo clean && cargo test --workspace".into(),
    });
    s.refresh_context();
    // The changes panel folded, as one would to watch several: two cards fit side by side.
    if s.changes.is_open() {
        s.toggle_changes();
    }
    s.center = crate::center::Center::Agents;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::{AgentStatus, RunId, ToolCallId};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    /// A session with a run under way, as if it had started this launch.
    fn running(app: &mut KrampstaApp, run: u64) -> SessionId {
        let id = app.new_session();
        if let Some(x) = app.session_mut(id) {
            x.submit("Fix the parser", RunId(run)).unwrap();
            x.status = AgentStatus::Running;
        }
        app.agents.ran(id);
        id
    }

    #[test]
    fn only_sessions_that_ran_show_those_waiting_first() {
        let mut app = app();
        let idle = app.selected;
        let first = running(&mut app, 1);
        let second = running(&mut app, 2);
        assert_eq!(app.agent_sessions().iter().map(|x| x.id).collect::<Vec<_>>(), [second, first]);
        app.approvals.push_back(Asking {
            copy: false,
            run: RunId(1),
            call: ToolCallId("c1".into()),
            tool: "run_command".into(),
            what: "cargo test".into(),
        });
        let shown: Vec<SessionId> = app.agent_sessions().iter().map(|x| x.id).collect();
        assert_eq!(shown, [first, second], "the one waiting comes first");
        assert!(!shown.contains(&idle), "a session that never ran isn't shown");
    }

    #[test]
    fn a_card_answers_its_own_sessions_call_not_the_first_in_line() {
        let mut app = app();
        let first = running(&mut app, 1);
        let second = running(&mut app, 2);
        for (run, what) in [(1, "ls"), (2, "cargo test")] {
            app.approvals.push_back(Asking {
                copy: false,
                run: RunId(run),
                call: ToolCallId(format!("c{run}")),
                tool: "run_command".into(),
                what: what.into(),
            });
        }
        app.answer_in(second, Decision::Deny);
        assert_eq!(app.approvals.len(), 1);
        assert_eq!(app.approvals[0].run, RunId(1), "the first session's call still waits");
        assert!(app.asking_in(app.session(first).unwrap()).is_some());
    }

    #[test]
    fn a_message_on_a_working_agents_card_goes_to_it_and_the_field_clears() {
        let mut app = app();
        let id = running(&mut app, 1);
        app.view_mut(id).card_draft = TextEdit::new("  Use the new API instead  ");
        app.send_from_card(id);
        // No run is really going here, so the agent can't take it: it waits for the run's end.
        assert_eq!(app.queued(id), ["Use the new API instead"]);
        assert!(app.views[&id].card_draft.text.is_empty());
    }

    #[test]
    fn a_message_on_a_finished_agents_card_is_its_next_prompt() {
        let mut app = app();
        let id = app.selected;
        app.view_mut(id).card_draft = TextEdit::new("Now add a test for it");
        app.send_from_card(id);
        let x = app.session(id).unwrap();
        assert_eq!(x.messages.first().map(|m| m.content.as_str()), Some("Now add a test for it"));
        assert!(x.status.is_running(), "a run started");
        assert!(app.views[&id].card_draft.text.is_empty());
        assert_eq!(app.agent_sessions().first().map(|x| x.id), Some(id), "its card shows");
    }

    #[test]
    fn a_working_agent_reads_what_its_card_sent_before_its_next_step() {
        use std::time::{Duration, Instant};
        let slow = MockConfig { think: Duration::ZERO, tool: Duration::from_millis(300), chunk: Duration::ZERO };
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(slow)));
        let id = app.selected;
        app.view_mut(id).card_draft = TextEdit::new("Fix the parser");
        app.send_from_card(id);
        app.view_mut(id).card_draft = TextEdit::new("Use the new API");
        app.send_from_card(id);
        assert!(app.queued(id).is_empty(), "it went to the agent, not to the queue");
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.session(id).is_some_and(|x| x.status.is_running()) {
            assert!(Instant::now() < deadline, "the run never ended");
            app.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        let reply = &app.session(id).unwrap().messages.last().unwrap().content;
        assert!(reply.starts_with("Noted: Use the new API"), "{reply}");
        assert!(app.steering(id).is_empty(), "read");
    }

    #[test]
    fn the_latest_change_is_the_last_call_with_a_diff() {
        use rune_kit::diff::FileDiff;
        let mut app = app();
        let id = running(&mut app, 1);
        assert!(latest_change(&app, app.session(id).unwrap()).is_none());
        for (n, path) in [(1, "a.rs"), (2, "b.rs")] {
            let call = ToolCall { id: ToolCallId(format!("c{n}")), name: "edit_file".into(), arguments: String::new() };
            if let Some(x) = app.session_mut(id) {
                x.apply(&krampsta_core::AgentEvent::ToolCallStarted { run: RunId(1), call: call.clone() });
            }
            app.card_diffs.insert(call.id, FileDiff::between(None, Some(path.into()), "", "fn x() {}\n"));
        }
        let latest = latest_change(&app, app.session(id).unwrap()).unwrap();
        assert_eq!(latest.new_path.as_deref(), Some("b.rs"));
    }

    #[test]
    fn an_empty_card_message_sends_nothing() {
        let mut app = app();
        let id = app.selected;
        app.view_mut(id).card_draft = TextEdit::new("   ");
        app.send_from_card(id);
        assert!(app.session(id).unwrap().messages.is_empty());
    }

    #[test]
    fn a_run_that_ends_unseen_waits_for_an_answer_until_opened() {
        let mut app = app();
        let id = running(&mut app, 1);
        let other = running(&mut app, 2);
        app.select(other);
        app.session_mut(id).unwrap().apply(&krampsta_core::AgentEvent::Completed { run: RunId(1) });
        app.agent_ended(id);
        assert!(app.waits_for_you(app.session(id).unwrap()));
        app.select(id);
        assert!(!app.waits_for_you(app.session(id).unwrap()), "opened");

        // Looked at as it ends, or stopped by the person: nothing waits.
        app.session_mut(id).unwrap().status = krampsta_core::AgentStatus::Completed;
        app.agent_ended(id);
        assert!(!app.waits_for_you(app.session(id).unwrap()), "on screen");
        app.select(other);
        app.session_mut(id).unwrap().status = krampsta_core::AgentStatus::Cancelled;
        app.agent_ended(id);
        assert!(!app.waits_for_you(app.session(id).unwrap()), "stopped");
    }

    #[test]
    fn the_jump_goes_round_the_waiting_agents_in_the_cards_order() {
        let mut app = app();
        let idle = app.selected;
        let asking = running(&mut app, 1);
        let done = running(&mut app, 2);
        let working = running(&mut app, 3);
        app.approvals.push_back(Asking {
            copy: false,
            run: RunId(1),
            call: ToolCallId("c1".into()),
            tool: "run_command".into(),
            what: "cargo test".into(),
        });
        app.session_mut(done).unwrap().status = krampsta_core::AgentStatus::Completed;
        app.agent_ended(done);
        let shown: Vec<SessionId> = app.agent_sessions().iter().map(|x| x.id).collect();
        assert_eq!(shown, [asking, working, done], "asking, at work, then waiting for an answer");

        let mut tx = Tx::default();
        app.select(idle);
        app.jump_to_waiting(&mut tx);
        assert_eq!(app.selected, asking, "from a conversation: the first, opened");
        app.jump_to_waiting(&mut tx);
        assert_eq!(app.selected, done, "past the one at work");

        // With the view up, the jump goes from card to card and opens none.
        app.show_agents();
        app.jump_to_waiting(&mut tx);
        assert_eq!(app.agents.jumped, Some(asking), "done was opened: only the one asking waits");
        app.jump_to_waiting(&mut tx);
        assert_eq!(app.agents.jumped, Some(asking), "round to it again");
        assert!(app.agents_shown());

        app.approvals.clear();
        app.jump_to_waiting(&mut tx);
        assert_eq!(app.notice.as_deref(), Some("No agent is waiting for you."));
    }

    #[test]
    fn opening_a_card_leaves_the_view_for_its_conversation() {
        let mut app = app();
        let id = running(&mut app, 1);
        app.select(app.sessions.last().unwrap().id);
        app.toggle_agents();
        app.open_agent(id);
        assert!(!app.agents_shown());
        assert_eq!(app.selected, id);
    }
}
