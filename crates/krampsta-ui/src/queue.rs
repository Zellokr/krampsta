//! Writing while the agent works. Enter on a running session queues the message instead of
//! refusing it; once the run completes, the queue goes out as the next message (several are
//! joined, a blank line apart). A run that fails or is stopped gives the queue back to the
//! composer, unsent. Escape twice within [`STOP_WINDOW`] stops the run: the first press only
//! says so under the composer, and any other key, a held key or the window passing starts over.

use std::time::Duration;

use krampsta_core::SessionId;
use rune::{Key, KeyEvent, TextEdit, Tx};

use crate::state::{KrampstaApp, Source};

/// How long after a first Escape a second one stops the run, in seconds.
pub const STOP_WINDOW: f64 = 0.7;

/// Under the composer while a first Escape waits for the second.
pub const STOP_HINT: &str = "Press Esc again to stop the agent";
/// Under the composer while the agent runs.
pub const RUNNING_HINT: &str = "Enter queues a message · Ctrl+Enter sends it now · Esc twice stops the agent";
/// An image can't wait in the queue: it is read and checked when sent.
const IMAGE_WAITS: &str = "Send images once the agent finishes: only text can wait in the queue.";

/// How a run ended, for its session's queue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunEnd {
    Completed,
    /// Failed or cancelled: the queue goes back to the composer.
    Stopped,
}

impl KrampstaApp {
    /// Enter while `session` runs: its draft joins the queue.
    pub(crate) fn queue_draft(&mut self, session: SessionId) {
        // Its folded pastes wait with it (`pastes.rs`).
        let text = self.draft_message(session);
        let view = self.view_mut(session);
        if !view.attachments.is_empty() || view.attaching > 0 {
            self.notice = Some(IMAGE_WAITS.into());
            return;
        }
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        view.queued.push(text.to_owned());
        view.draft = TextEdit::new("");
        view.pasted.clear();
        self.focus_composer(session);
        self.notice = None;
    }

    /// The messages waiting for `session`'s run to end, oldest first.
    pub fn queued(&self, session: SessionId) -> &[String] {
        self.views.get(&session).map_or(&[], |v| &v.queued)
    }

    /// The queued messages sent to the agent that it hasn't read yet, oldest first.
    pub fn steering(&self, session: SessionId) -> &[String] {
        self.views.get(&session).map_or(&[], |v| &v.steering)
    }

    /// Sends queued message `index` to the agent now: its engine reads it before its next step
    /// (`AgentHost::steer`), without stopping. It waits, marked, until then.
    pub fn steer_queued(&mut self, session: SessionId, index: usize) {
        let Some(run) = self.session(session).and_then(krampsta_core::Session::active_run) else { return };
        let Some(view) = self.views.get_mut(&session).filter(|v| index < v.queued.len()) else { return };
        let text = view.queued.remove(index);
        let steered = if krampsta_agent::is_remote(session) {
            self.remote_act(session, krampsta_agent::RemoteAct::Steer(text.clone()))
        } else {
            self.agent.steer(run, text.clone())
        };
        if steered {
            self.view_mut(session).steering.push(text);
        } else {
            self.view_mut(session).queued.insert(index, text);
        }
    }

    /// Ctrl+Enter while `session` runs: the draft goes to the agent now.
    pub(crate) fn steer_draft(&mut self, session: SessionId) {
        let before = self.queued(session).len();
        self.queue_draft(session);
        if self.queued(session).len() > before {
            self.steer_queued(session, before);
        }
    }

    /// The agent read `text` (`AgentEvent::Steered`): it no longer waits.
    pub(crate) fn steered(&mut self, session: SessionId, text: &str) {
        if let Some(view) = self.views.get_mut(&session)
            && let Some(i) = view.steering.iter().position(|t| t == text)
        {
            view.steering.remove(i);
        }
    }

    /// Takes one message out of the queue (its × button).
    pub fn unqueue(&mut self, session: SessionId, index: usize) {
        if let Some(view) = self.views.get_mut(&session)
            && index < view.queued.len()
        {
            view.queued.remove(index);
        }
    }

    /// When `session`'s run ends: a completed one sends the queue, any other gives it back to the
    /// composer. `draft_first` says the draft holds an earlier message (a failed send's, given
    /// back), so the queue goes after it rather than ahead. True when anything changed.
    pub(crate) fn release_queue(&mut self, session: SessionId, end: RunEnd, draft_first: bool) -> bool {
        let Some(view) = self.views.get_mut(&session) else { return false };
        view.stop_armed = None;
        // Sent to the agent but never read (no step came after): they go first, as written first.
        let unread = std::mem::take(&mut view.steering);
        view.queued.splice(0..0, unread);
        if view.queued.is_empty() {
            return false;
        }
        let text = view.queued.join("\n\n");
        view.queued.clear();
        if end == RunEnd::Completed {
            match self.start_run(session, &text, Source::Queue) {
                Ok(_) => return true,
                // Why it couldn't go: the composer says so, with the text back in it.
                Err(e) => self.notice = Some(e.to_string()),
            }
        }
        let view = self.view_mut(session);
        let draft = view.draft.text.trim();
        let joined = match (draft.is_empty(), draft_first) {
            (true, _) => text,
            (false, true) => format!("{draft}\n\n{text}"),
            (false, false) => format!("{text}\n\n{draft}"),
        };
        let focused = view.draft.focused;
        view.draft = TextEdit::new(&joined);
        view.draft.focused = focused;
        true
    }

    /// The composer's keys before its editor: ↑ and ↓ bring back earlier prompts, and Escape
    /// twice stops a running agent. True when the key was taken.
    pub(crate) fn composer_key(&mut self, session: SessionId, ev: &KeyEvent, tx: &mut Tx) -> bool {
        // The `@` list takes its keys first (`mentions.rs`).
        if self.mention_key(session, ev) {
            return true;
        }
        // And the `/` list (`slash.rs`).
        if self.slash_key(session, ev, tx) {
            return true;
        }
        // Ctrl+Enter while the agent works: the draft goes to it now, not after.
        let running = self.session(session).is_some_and(|s| s.status.is_running());
        if running && ev.key == Key::Enter && (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.shift {
            self.steer_draft(session);
            return true;
        }
        // ↑ and ↓ bring back earlier prompts (`recall.rs`).
        if self.recall_key(session, ev) {
            return true;
        }
        let m = ev.mods;
        let plain_escape = ev.key == Key::Escape && !(m.shift || m.cmd || m.alt || m.ctrl || m.logo);
        // An open picker or palette takes Escape first, and nothing stops while idle.
        let running = self.session(session).is_some_and(|s| s.status.is_running());
        if !plain_escape || !running || self.engine.open.is_some() || self.palette.open {
            if let Some(view) = self.views.get_mut(&session) {
                view.stop_armed = None;
            }
            return false;
        }
        // Holding the key doesn't count as a second press.
        if tx.key_repeat() {
            return true;
        }
        let now = tx.clock();
        match self.view_mut(session).stop_armed.take() {
            Some(at) if now - at <= STOP_WINDOW => {
                self.focus_session(session);
                self.cancel();
            }
            _ => {
                self.view_mut(session).stop_armed = Some(now);
                // `poll` takes the hint away once the window has passed.
                tx.wake_after(Duration::from_secs_f64(STOP_WINDOW));
            }
        }
        true
    }

    /// Whether a first Escape is waiting for the second in `session`.
    pub fn stop_armed(&self, session: SessionId) -> bool {
        self.views.get(&session).is_some_and(|v| v.stop_armed.is_some())
    }

    /// `poll`: a first Escape whose window has passed no longer stops. True when one expired.
    pub(crate) fn expire_stop(&mut self, clock: f64) -> bool {
        let mut changed = false;
        for view in self.views.values_mut() {
            if view.stop_armed.is_some_and(|at| clock - at > STOP_WINDOW) {
                view.stop_armed = None;
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::{AgentStatus, MessageRole};

    use super::*;

    /// A run that waits long enough to be stopped or queued on (the status stays running until
    /// `pump` applies its end anyway).
    fn slow() -> MockConfig {
        MockConfig { think: Duration::from_secs(5), ..MockConfig::instant() }
    }

    fn app(config: MockConfig) -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(config)))
    }

    fn pump_until_idle(app: &mut KrampstaApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.current().is_some_and(|s| s.status.is_running()) {
            assert!(Instant::now() < deadline, "the run never finished");
            app.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn users(app: &KrampstaApp) -> Vec<String> {
        let session = app.current().expect("a session");
        session.messages.iter().filter(|m| m.role == MessageRole::User).map(|m| m.content.clone()).collect()
    }

    #[test]
    fn enter_while_running_queues_and_the_queue_goes_out_when_the_run_completes() {
        let mut app = app(MockConfig::instant());
        app.set_draft("first");
        app.submit();
        let session = app.selected;
        assert!(app.current().is_some_and(|s| s.status.is_running()));

        app.set_draft("  second  ");
        app.submit();
        app.set_draft("third");
        app.submit();
        assert_eq!(app.queued(session), ["second", "third"]);
        assert!(app.draft().text.is_empty(), "the draft went to the queue");
        assert_eq!(app.notice, None, "no 'already running' error");

        // The first run ends; the queue goes out as one message and runs too.
        pump_until_idle(&mut app);
        assert!(app.queued(session).is_empty());
        assert_eq!(users(&app), ["first", "second\n\nthird"]);
        assert_eq!(app.current().map(|s| s.status.clone()), Some(AgentStatus::Completed));
    }

    #[test]
    fn send_now_reaches_the_agent_before_its_next_step_without_stopping_it() {
        let mut app = app(MockConfig { think: Duration::from_millis(150), ..MockConfig::instant() });
        app.set_draft("Find the config");
        app.submit();
        let session = app.selected;
        app.set_draft("only crates/");
        app.submit();
        app.steer_queued(session, 0);
        assert!(app.queued(session).is_empty());
        assert_eq!(app.steering(session), ["only crates/"], "sent, not read yet");

        pump_until_idle(&mut app);
        assert!(app.steering(session).is_empty(), "read");
        assert_eq!(users(&app), ["Find the config", "only crates/"], "in the conversation, in one run");
        let reply = app.current().unwrap().messages.last().unwrap().content.clone();
        assert!(reply.starts_with("Noted: only crates/."), "{reply}");
        assert_eq!(app.current().map(|s| s.status.clone()), Some(AgentStatus::Completed));
    }

    #[test]
    fn a_message_sent_now_but_never_read_goes_out_after_the_run() {
        // Stopped before its next step: what was sent was never read, and comes back with the rest.
        let mut app = app(slow());
        app.set_draft("first");
        app.submit();
        let session = app.selected;
        app.set_draft("then this");
        app.submit();
        app.steer_queued(session, 0);
        app.set_draft("and this");
        app.submit();
        let run = app.current().and_then(krampsta_core::Session::active_run).unwrap();
        // The run ends before the agent's next step.
        app.agent.cancel(run);
        pump_until_idle(&mut app);
        assert!(app.steering(session).is_empty());
        assert_eq!(app.draft().text, "then this\n\nand this", "back, oldest first");
    }

    #[test]
    fn a_stopped_run_gives_the_queue_back_ahead_of_the_draft() {
        let mut app = app(slow());
        app.set_draft("first");
        app.submit();
        let session = app.selected;
        app.set_draft("queued");
        app.submit();
        app.set_draft("still typing");

        assert!(app.cancel());
        pump_until_idle(&mut app);
        assert_eq!(app.current().map(|s| s.status.clone()), Some(AgentStatus::Cancelled));
        assert!(app.queued(session).is_empty());
        assert_eq!(app.draft().text, "queued\n\nstill typing", "back, unsent, before the newer draft");
        assert_eq!(users(&app), ["first"]);
    }

    #[test]
    fn a_queued_message_can_be_taken_out() {
        let mut app = app(slow());
        app.set_draft("first");
        app.submit();
        let session = app.selected;
        for text in ["a", "b", "c"] {
            app.set_draft(text);
            app.submit();
        }
        app.unqueue(session, 1);
        app.unqueue(session, 9);
        assert_eq!(app.queued(session), ["a", "c"]);
        assert!(app.cancel());
    }

    #[test]
    fn the_first_escape_only_arms_the_stop_and_its_window_expires() {
        let mut app = app(slow());
        app.set_draft("first");
        app.submit();
        let session = app.selected;
        app.view_mut(session).stop_armed = Some(10.0);
        assert!(!app.expire_stop(10.0 + STOP_WINDOW), "still inside the window");
        assert!(app.stop_armed(session));
        assert!(app.expire_stop(10.0 + STOP_WINDOW + 0.01));
        assert!(!app.stop_armed(session));
        assert!(app.cancel());
    }
}
