//! A session of another machine in a tab (`machines.rs` lists them): opened from the sidebar's
//! "Machines", followed through [`Machines`](krampsta_agent::Machines), and acted on there.
//!
//! The session here is a copy: what its machine sends ([`RemoteWhat`]) replaces it whole
//! (a snapshot) or goes through the same path as this machine's events (`landing.rs`). What
//! the person does in it (send, steer, stop, approve, answer, yolo, write a change) goes to the
//! machine as a [`RemoteAct`]; nothing of it is saved here. Its changes are written there, never
//! here: they wait in [`RemoteChanges`], over its composer, not in this machine's review panel.

use std::collections::HashMap;

use krampsta_agent::{RemoteAct, RemoteUpdate, RemoteWhat, is_remote};
use krampsta_core::{AgentEvent, FileChange, RunId, Session, SessionId};
use rune::TextEdit;

use crate::state::{KrampstaApp, SendError, Source};

/// What the remote sessions open here keep besides the session.
#[derive(Default)]
pub struct RemoteSessions {
    /// Each one's machine (its address) and its id there.
    pub opened: HashMap<SessionId, (String, u64)>,
    /// The changes each one's agent proposed, not yet written or rejected there.
    pub changes: HashMap<SessionId, RemoteChanges>,
    /// Each machine's provider, model and effort.
    pub engines: crate::remote_engine::MachineEngines,
}

/// A remote session's proposed changes, by file, in the order proposed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemoteChanges {
    pub files: Vec<FileChange>,
    /// The files being written there now.
    pub writing: Vec<String>,
}

impl KrampstaApp {
    /// Opens the session `there` of the machine at `address` in a tab, following it; a session
    /// already open is shown again.
    pub fn open_remote(&mut self, address: &str, there: u64, title: &str) {
        let Some(source) = self.machines.source.clone() else { return };
        let here = match source.attach(address, there) {
            Ok(here) => here,
            Err(why) => {
                self.notice = Some(why);
                return;
            }
        };
        if self.session(here).is_none() {
            // What it holds comes with its snapshot; until then, its title.
            self.sessions.push(Session::with_title(here, title));
            self.remote.opened.insert(here, (address.to_owned(), there));
        }
        self.select(here);
    }

    /// The machine `session` runs on, if it is another machine's.
    pub fn machine_of(&self, session: SessionId) -> Option<&str> {
        self.remote.opened.get(&session).map(|(address, _)| address.as_str())
    }

    /// The remote session that `run` belongs to, if one does.
    pub(crate) fn remote_of_run(&self, run: RunId) -> Option<SessionId> {
        let mine = |s: &&Session| is_remote(s.id) && s.active_run() == Some(run);
        self.sessions.iter().find(mine).map(|s| s.id)
    }

    /// For what only a session of this machine can do (fork, rewind, summarize, rename): true,
    /// with a notice, if `session` is another machine's.
    pub(crate) fn here_only(&mut self, session: SessionId) -> bool {
        let theirs = is_remote(session);
        if theirs {
            self.menu = None;
            let machine = self.machine_of(session).unwrap_or("another machine");
            self.notice = Some(format!("This session runs on {machine}: that can't be done in it from here yet."));
        }
        theirs
    }

    /// Asks `act` of `session`'s machine. False, with the reason as the composer's notice, if
    /// it can't be asked now.
    pub(crate) fn remote_act(&mut self, session: SessionId, act: RemoteAct) -> bool {
        let Some(source) = &self.machines.source else { return false };
        match source.act(session, act) {
            Ok(()) => true,
            Err(why) => {
                self.notice = Some(why);
                false
            }
        }
    }

    /// `start_run` for another machine's session: the message goes there, and comes back with
    /// the session whole once it is taken.
    pub(crate) fn send_remote(&mut self, id: SessionId, text: &str, source: Source) -> Result<(), SendError> {
        let command = krampsta_agent::command::parse(text).is_some();
        if text.trim().is_empty() {
            return Err(krampsta_core::SessionError::EmptyMessage.into());
        }
        if source == Source::Draft && self.views.get(&id).is_some_and(|v| !v.attachments.is_empty()) {
            return Err(SendError::Engine("Images can't be sent to another machine yet: remove them.".into()));
        }
        // A command runs there without a model: only a message needs the machine's selection.
        let choice = self.choice(&self.engines_of(id));
        if let Some(problem) = choice.problem.as_ref().filter(|_| !command) {
            return Err(SendError::Engine(problem.clone()));
        }
        let act = RemoteAct::Prompt {
            text: text.to_owned(),
            images: Vec::new(),
            provider: choice.selection.provider.clone(),
            model: choice.selection.model.clone(),
            effort: choice.effort.as_ref().map(|e| e.as_str().to_owned()),
            command,
        };
        if !self.remote_act(id, act) {
            return Err(SendError::Engine(self.notice.take().unwrap_or_default()));
        }
        if source == Source::Draft {
            let view = self.view_mut(id);
            view.draft = TextEdit::new("");
            view.pasted.clear();
            self.focus_composer(id);
        }
        self.copied_code = None;
        self.notice = None;
        Ok(())
    }

    /// Takes in what came from the machines for the sessions open here; what changed is told in
    /// `landing`.
    pub(crate) fn land_remote(&mut self, landing: &mut crate::landing::Landing) {
        let Some(source) = &self.machines.source else { return };
        let updates = source.drain();
        for RemoteUpdate { session, what } in updates {
            // Closed meanwhile: what comes for it has nowhere to go.
            if !self.remote.opened.contains_key(&session) {
                continue;
            }
            landing.changed = true;
            match what {
                RemoteWhat::Snapshot { session: fresh, pending } => self.take_snapshot(*fresh, pending, landing),
                RemoteWhat::Event(event) => self.land_event(session, event, landing),
                RemoteWhat::Written { path } => self.remote_written(session, &path, None),
                RemoteWhat::NotWritten { path, why } => self.remote_written(session, &path, Some(why)),
                RemoteWhat::Problem(why) => self.notice = Some(why),
            }
        }
    }

    /// The session whole, as its machine has it now: it replaces the copy here, and what waits
    /// on the person is asked again.
    fn take_snapshot(&mut self, fresh: Session, pending: Vec<AgentEvent>, landing: &mut crate::landing::Landing) {
        let id = fresh.id;
        let Some(at) = self.sessions.iter().position(|s| s.id == id) else { return };
        // What the old copy was asking is asked again from `pending`, or no longer waits.
        let runs: Vec<RunId> = self.sessions[at].active_run().into_iter().collect();
        for run in runs {
            self.forget_approvals(run);
            self.forget_questions(run);
        }
        self.sessions[at] = fresh;
        self.remote.changes.entry(id).or_default().files.clear();
        for event in pending {
            self.land_event(id, event, landing);
        }
        self.sessions_changed();
    }

    /// A change proposed in a remote session: it waits over its composer.
    pub(crate) fn propose_remote(&mut self, session: SessionId, change: FileChange) {
        let changes = self.remote.changes.entry(session).or_default();
        match changes.files.iter_mut().find(|c| c.path == change.path) {
            Some(old) => *old = change,
            None => changes.files.push(change),
        }
    }

    /// The changes `session`'s agent proposed there, if any wait.
    pub fn remote_changes(&self, session: SessionId) -> Option<&RemoteChanges> {
        self.remote.changes.get(&session).filter(|c| !c.files.is_empty())
    }

    /// Writes the change to `path` there.
    pub fn accept_remote(&mut self, session: SessionId, path: &str) {
        let Some(changes) = self.remote.changes.get(&session) else { return };
        let Some(change) = changes.files.iter().find(|c| c.path == path).cloned() else { return };
        if changes.writing.iter().any(|p| p == path) {
            return;
        }
        let act = RemoteAct::Write {
            path: change.path.clone(),
            expected: change.before.as_deref().map(str::to_owned),
            content: change.after.to_string(),
        };
        if self.remote_act(session, act) {
            self.remote.changes.entry(session).or_default().writing.push(change.path);
        }
    }

    /// Rejects the change to `path` there.
    pub fn reject_remote(&mut self, session: SessionId, path: &str) {
        if self.remote_act(session, RemoteAct::Discard { path: path.to_owned() })
            && let Some(changes) = self.remote.changes.get_mut(&session)
        {
            changes.files.retain(|c| c.path != path);
        }
    }

    fn remote_written(&mut self, session: SessionId, path: &str, failed: Option<String>) {
        let Some(changes) = self.remote.changes.get_mut(&session) else { return };
        changes.writing.retain(|p| p != path);
        match failed {
            None => changes.files.retain(|c| c.path != path),
            Some(why) => self.notice = Some(format!("{path} wasn't written: {why}")),
        }
    }

    /// Turns yolo on or off there. On, its server allows what its run waits on: those dialogs
    /// close here.
    pub(crate) fn toggle_remote_yolo(&mut self, session: SessionId) {
        let Some(s) = self.session(session) else { return };
        let (on, run) = (!s.yolo, s.active_run());
        if !self.remote_act(session, RemoteAct::SetYolo(on)) {
            return;
        }
        if let Some(s) = self.session_mut(session) {
            s.yolo = on;
        }
        if let (true, Some(run)) = (on, run) {
            self.forget_approvals(run);
        }
    }

    /// A remote session's tab closed: it is no longer followed (its agent goes on there).
    pub(crate) fn close_remote(&mut self, session: SessionId) {
        if self.remote.opened.remove(&session).is_none() {
            return;
        }
        self.remote.changes.remove(&session);
        if let Some(source) = &self.machines.source {
            source.detach(session);
        }
        self.sessions.retain(|s| s.id != session);
        self.views.remove(&session);
    }
}

impl RemoteSessions {
    /// The id here of the session `there` of `address`, if it is open in a tab.
    pub fn here(&self, address: &str, there: u64) -> Option<SessionId> {
        self.opened.iter().find(|(_, (a, t))| a == address && *t == there).map(|(here, _)| *here)
    }
}
