//! The server's one owner: its sessions, the [`AgentHost`] that runs their agents, the tools of
//! each folder and the clients following them. It lives on one thread and takes [`Input`]s in
//! order (a client's message, a connection that came or went, the host saying events wait), so
//! nothing in it needs a lock. Every client gets its lines through a bounded queue; one too far
//! behind is dropped, and the others never wait for it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError};

use krampsta_agent::{
    AgentError, AgentHost, Decision as Choice, Effort, EngineCatalog, MockAgent, MockConfig, ModelList, ProjectOpener,
    RunRequest, SessionStore, Toolbox, ask::Reply,
};
use krampsta_core::{AgentEvent, Day, RunEvent, RunId, Session, SessionId, ToolCallId};
use krampsta_remote::{
    ClientMsg, Decision, Level, Model, Provider, Selection, ServerMsg, SessionInfo, VERSION, WireEvent, WireSession,
    WireStatus, check_version, encode,
};

/// Lines a client may have waiting before it is dropped.
pub const CLIENT_QUEUE: usize = 256;

/// A connection, as the hub knows it.
pub type ClientId = u64;

/// What the hub acts on, one at a time.
pub enum Input {
    /// A client connected: its lines go to `lines`; `close` ends its connection.
    Connected {
        client: ClientId,
        lines: SyncSender<String>,
        close: Box<dyn FnOnce() + Send>,
    },
    Message {
        client: ClientId,
        message: ClientMsg,
    },
    /// A client sent something that isn't a message: it is told, and dropped.
    Garbled {
        client: ClientId,
        why: String,
    },
    Disconnected {
        client: ClientId,
    },
    /// The host has events, or the store has the history.
    Wake,
    /// Ends the hub (tests; the server runs until it is killed).
    Stop,
}

struct Client {
    lines: SyncSender<String>,
    close: Option<Box<dyn FnOnce() + Send>>,
    greeted: bool,
    attached: HashSet<SessionId>,
}

/// A session and what waits on the person in it.
struct Live {
    session: Session,
    /// Approvals and questions not answered, and changes not written nor discarded, as the
    /// events that asked: what a snapshot's `pending` carries.
    pending: Vec<WireEvent>,
}

pub struct Hub {
    host: AgentHost,
    catalog: Arc<dyn EngineCatalog>,
    store: Arc<dyn SessionStore>,
    opener: Arc<dyn ProjectOpener>,
    /// Newest first, as the list shows them.
    sessions: Vec<Live>,
    /// Each folder's tools, opened once and shared by its sessions.
    tools: HashMap<PathBuf, Arc<dyn Toolbox>>,
    clients: HashMap<ClientId, Client>,
    /// Who asked for each provider's models, while its list is on its way: client and id.
    models: HashMap<String, Vec<(ClientId, String)>>,
    machine: String,
    /// What day it is (tests fix it).
    today: Option<Day>,
}

impl Hub {
    /// A hub whose host wakes it through `wake`. It reads the saved sessions first.
    pub fn new(
        catalog: Arc<dyn EngineCatalog>,
        store: Arc<dyn SessionStore>,
        opener: Arc<dyn ProjectOpener>,
        wake: Sender<Input>,
    ) -> Self {
        // Each prompt sets its own engine; this one never runs.
        let mut host = AgentHost::new(Arc::new(MockAgent::new(MockConfig::instant())));
        let notify = {
            let wake = wake.clone();
            Arc::new(move || {
                // The hub gone, nothing waits for the wake.
                let _ = wake.send(Input::Wake);
            })
        };
        host.set_notifier(notify.clone());
        store.load(notify);
        Hub {
            host,
            catalog,
            store,
            opener,
            sessions: Vec::new(),
            tools: HashMap::new(),
            clients: HashMap::new(),
            models: HashMap::new(),
            machine: machine_name(),
            today: None,
        }
    }

    /// Counts tokens on `day` instead of the clock's (tests).
    #[must_use]
    pub fn with_today(mut self, day: Day) -> Self {
        self.today = Some(day);
        self
    }

    /// Takes inputs until [`Input::Stop`] or every sender is gone.
    pub fn run(mut self, inputs: &Receiver<Input>) {
        while let Ok(input) = inputs.recv() {
            if matches!(input, Input::Stop) {
                break;
            }
            self.handle(input);
        }
    }

    pub fn handle(&mut self, input: Input) {
        match input {
            Input::Connected { client, lines, close } => {
                let entry = Client { lines, close: Some(close), greeted: false, attached: HashSet::new() };
                self.clients.insert(client, entry);
            }
            Input::Message { client, message } => self.message(client, message),
            Input::Garbled { client, why } => {
                self.send(client, &ServerMsg::Error { id: None, message: why });
                self.drop_client(client);
            }
            Input::Disconnected { client } => self.drop_client(client),
            Input::Wake => self.pump(),
            Input::Stop => {}
        }
    }

    fn message(&mut self, client: ClientId, message: ClientMsg) {
        let greeted = self.clients.get(&client).is_some_and(|c| c.greeted);
        if let ClientMsg::Hello { version, .. } = &message {
            match check_version(*version) {
                Ok(()) => {
                    if let Some(c) = self.clients.get_mut(&client) {
                        c.greeted = true;
                    }
                    let server = env!("CARGO_PKG_VERSION").to_owned();
                    let hello = ServerMsg::Hello { version: VERSION, server, machine: self.machine.clone() };
                    self.send(client, &hello);
                }
                Err(e) => {
                    self.send(client, &ServerMsg::Error { id: None, message: e.to_string() });
                    self.drop_client(client);
                }
            }
            return;
        }
        if !greeted {
            let message = "the first message must be hello".to_owned();
            self.send(client, &ServerMsg::Error { id: None, message });
            self.drop_client(client);
            return;
        }
        let answer = match message {
            ClientMsg::Hello { .. } => None,
            ClientMsg::List { id } => Some(ServerMsg::Sessions { id: Some(id), sessions: self.infos() }),
            ClientMsg::Open { id, folder, title } => {
                Some(answered(id.clone(), self.open(&folder, title), |session| ServerMsg::Opened { id, session }))
            }
            ClientMsg::Attach { id, session } => Some(self.attach(client, id, SessionId(session))),
            ClientMsg::Detach { session } => {
                if let Some(c) = self.clients.get_mut(&client) {
                    c.attached.remove(&SessionId(session));
                }
                None
            }
            ClientMsg::Prompt { id, session, text, images, selection, command } => {
                let started = self.prompt(SessionId(session), &text, images, &selection, command);
                Some(answered(id.clone(), started, |run| ServerMsg::Started { id, run: run.0 }))
            }
            ClientMsg::Steer { id, session, text } => {
                let steered = self
                    .running(SessionId(session))
                    .filter(|run| self.host.steer(*run, text))
                    .ok_or_else(|| "it isn't working now: send it as a message".to_owned());
                Some(answered(id.clone(), steered, |_| ServerMsg::Done { id }))
            }
            ClientMsg::Cancel { session } => {
                if let Some(run) = self.running(SessionId(session)) {
                    self.host.cancel(run);
                }
                None
            }
            ClientMsg::Approve { session, run, call, decision } => {
                self.approve(SessionId(session), RunId(run), &ToolCallId(call), decision);
                None
            }
            ClientMsg::Reply { session, run, call, answer } => {
                let reply = answer.map_or(Reply::Skipped, Reply::Answer);
                let call = ToolCallId(call);
                if self.host.reply(RunId(run), &call, reply) {
                    self.settle(SessionId(session), |e| asks(e, run, &call));
                }
                None
            }
            ClientMsg::Write { id, session, path, expected, content } => {
                let written = self.write(SessionId(session), &path, expected.as_deref(), &content);
                Some(answered(id.clone(), written, |()| ServerMsg::Done { id }))
            }
            ClientMsg::Discard { session, path } => {
                self.settle(SessionId(session), |e| proposes(e, &path));
                None
            }
            ClientMsg::SetYolo { session, on } => {
                self.set_yolo(SessionId(session), on);
                None
            }
            ClientMsg::Close { id, session } => {
                let closed = self.close(SessionId(session));
                Some(answered(id.clone(), closed, |()| ServerMsg::Done { id }))
            }
            ClientMsg::Providers { id } => {
                let providers = self.catalog.providers().iter().map(Provider::from).collect();
                Some(ServerMsg::Providers { id, providers })
            }
            ClientMsg::Models { id, provider } => self.ask_models(client, id, provider),
        };
        if let Some(answer) = answer {
            self.send(client, &answer);
        }
    }

    fn live(&mut self, id: SessionId) -> Result<&mut Live, String> {
        self.sessions.iter_mut().find(|l| l.session.id == id).ok_or_else(|| format!("there is no session {}", id.0))
    }

    fn running(&self, id: SessionId) -> Option<RunId> {
        self.sessions.iter().find(|l| l.session.id == id).and_then(|l| l.session.active_run())
    }

    /// Starts a session in `folder` of this machine (`~` is its home).
    fn open(&mut self, folder: &str, title: Option<String>) -> Result<u64, String> {
        let path = expand(folder);
        if !path.is_dir() {
            return Err(format!("{} isn't a folder on {}", path.display(), self.machine));
        }
        let root = self.tools_for(&path)?.0;
        let id = SessionId(fresh_id(|id| self.sessions.iter().any(|l| l.session.id.0 == id)));
        let mut session = match title {
            Some(title) => Session::with_title(id, title),
            None => Session::new(id),
        };
        session.project = Some(root);
        self.store.save(session.clone());
        self.sessions.insert(0, Live { session, pending: Vec::new() });
        self.broadcast_list();
        Ok(id.0)
    }

    /// The tools of `folder`, opened the first time, and the folder as they resolved it.
    fn tools_for(&mut self, folder: &Path) -> Result<(PathBuf, Arc<dyn Toolbox>), String> {
        if let Some(tools) = self.tools.get(folder) {
            return Ok((folder.to_path_buf(), tools.clone()));
        }
        let opened = self.opener.open(folder)?;
        self.tools.insert(opened.root.clone(), opened.tools.clone());
        Ok((opened.root, opened.tools))
    }

    fn attach(&mut self, client: ClientId, id: String, session: SessionId) -> ServerMsg {
        let Some(live) = self.sessions.iter().find(|l| l.session.id == session) else {
            return ServerMsg::Error { id: Some(id), message: format!("there is no session {}", session.0) };
        };
        let mut wire = WireSession::from_session(&live.session);
        wire.folder = live.session.project.as_deref().map(shown);
        let snapshot = ServerMsg::Snapshot { id: Some(id), session: wire, pending: live.pending.clone() };
        if let Some(c) = self.clients.get_mut(&client) {
            c.attached.insert(session);
        }
        snapshot
    }

    fn prompt(
        &mut self,
        id: SessionId,
        text: &str,
        images: Vec<String>,
        selection: &Selection,
        command: bool,
    ) -> Result<RunId, String> {
        let folder = self.live(id)?.session.project.clone();
        let tools = match folder {
            Some(folder) => Some(self.tools_for(&folder)?.1),
            None => None,
        };
        let model = if command { None } else { Some(self.engine(selection)?) };
        let run = self.host.next_run_id();
        let today = self.today.unwrap_or_else(local_today);
        let effort = selection.effort.clone().map(Effort::new);
        let live = self.live(id)?;
        live.session
            .submit_with_images(text, images.into_iter().map(Arc::from).collect(), run)
            .map_err(|e| e.to_string())?;
        if let Some(model) = &model {
            live.session.bill_to(&selection.provider, model);
        }
        live.session.date_run(today);
        let request = RunRequest { session: id, run, history: live.session.messages.clone(), effort };
        let started = if command { self.host.start_command(request, tools) } else { self.host.start(request, tools) };
        if let Err(e) = &started {
            self.land(RunEvent { session: id, event: AgentEvent::Failed { run, error: e.to_string() } });
        }
        self.save(id);
        self.resync(id);
        self.broadcast_list();
        started.map_err(|e| e.to_string())
    }

    /// Sends `id` whole to every client attached to it: what changed in it no event says (the
    /// person's message).
    fn resync(&mut self, id: SessionId) {
        let Some(live) = self.sessions.iter().find(|l| l.session.id == id) else { return };
        let mut wire = WireSession::from_session(&live.session);
        wire.folder = live.session.project.as_deref().map(shown);
        let message = ServerMsg::Snapshot { id: None, session: wire, pending: live.pending.clone() };
        let followers: Vec<ClientId> =
            self.clients.iter().filter(|(_, c)| c.attached.contains(&id)).map(|(k, _)| *k).collect();
        for client in followers {
            self.send(client, &message);
        }
    }

    /// Sets the engine `selection` names, and says which model it runs.
    fn engine(&mut self, selection: &Selection) -> Result<String, String> {
        let provider = self.catalog.providers().into_iter().find(|p| p.id == selection.provider);
        let Some(provider) = provider else {
            return Err(format!("this machine has no provider `{}`", selection.provider));
        };
        if let Some(missing) = provider.missing {
            return Err(format!("{} can't run on {}: {missing}", provider.label, self.machine));
        }
        let model = selection
            .model
            .clone()
            .or(provider.default_model)
            .ok_or_else(|| format!("choose a model for {}", provider.label))?;
        let engine = self.catalog.engine(&selection.provider, &model).map_err(|e| e.to_string())?;
        self.host.set_engine(engine);
        Ok(model)
    }

    /// Starts listing `provider`'s models for `client`, unless a listing is on its way already:
    /// every client that asked hears the same list ([`Hub::land_models`]). An answer now only
    /// when it can't be listed at all.
    fn ask_models(&mut self, client: ClientId, id: String, provider: String) -> Option<ServerMsg> {
        if !self.catalog.providers().iter().any(|p| p.id == provider) {
            return Some(ServerMsg::Error {
                id: Some(id),
                message: format!("this machine has no provider `{provider}`"),
            });
        }
        let waiting = self.models.entry(provider.clone()).or_default();
        waiting.push((client, id.clone()));
        if waiting.len() > 1 {
            return None;
        }
        let lookup = self.catalog.models(&provider);
        match self.host.fetch_models(&provider, lookup) {
            Ok(()) => None,
            Err(e) => {
                self.models.remove(&provider);
                Some(ServerMsg::Error { id: Some(id), message: e.to_string() })
            }
        }
    }

    /// A model list arrived: to everyone who asked for it, with the efforts each model takes.
    fn land_models(&mut self, ModelList { provider, models }: ModelList) {
        let Some(waiting) = self.models.remove(&provider) else { return };
        let effort = self.catalog.providers().iter().any(|p| p.id == provider && p.reasoning_effort);
        let models: Result<Vec<Model>, String> = match models {
            Ok(list) if list.is_empty() => Err("the server lists no models".into()),
            Ok(list) => Ok(list
                .into_iter()
                .map(|name| {
                    let efforts = if effort {
                        self.catalog.efforts(&provider, &name).iter().map(Level::from).collect()
                    } else {
                        Vec::new()
                    };
                    Model { name, efforts }
                })
                .collect()),
            Err(AgentError::Provider(message)) => Err(message),
            Err(e) => Err(e.to_string()),
        };
        for (client, id) in waiting {
            let answer = match &models {
                Ok(list) => ServerMsg::Models { id, provider: provider.clone(), models: list.clone() },
                Err(why) => ServerMsg::Error { id: Some(id), message: why.clone() },
            };
            self.send(client, &answer);
        }
    }

    fn approve(&mut self, session: SessionId, run: RunId, call: &ToolCallId, decision: Decision) {
        // The first answer wins: a later one finds nothing waiting.
        if self.host.answer(run, call, decision.into()) {
            self.settle(session, |e| asks(e, run.0, call));
        }
    }

    /// Writes a change the person accepted; the proposal it fulfils is settled.
    fn write(&mut self, id: SessionId, path: &str, expected: Option<&str>, content: &str) -> Result<(), String> {
        let folder = self.live(id)?.session.project.clone().ok_or("the session has no folder")?;
        let tools = self.tools_for(&folder)?.1;
        tools.write(path, expected, content)?;
        self.settle(
            id,
            |e| matches!(e, WireEvent::ChangeProposed { change, .. } if change.path == path && change.after == content),
        );
        Ok(())
    }

    fn set_yolo(&mut self, id: SessionId, on: bool) {
        let Ok(live) = self.live(id) else { return };
        live.session.yolo = on;
        if on {
            // What waited on the person no longer does.
            let waiting = std::mem::take(&mut live.pending);
            for event in waiting {
                self.allow_alone(id, event);
            }
        }
        self.save(id);
    }

    /// What a yolo session does with something that would ask: allows it, or writes it. True when
    /// it was dealt with; false leaves it pending.
    fn allow_alone(&mut self, id: SessionId, event: WireEvent) -> bool {
        match &event {
            WireEvent::ApprovalRequested { run, call, .. } => {
                return self.host.answer(RunId(*run), &ToolCallId(call.clone()), Choice::Yolo);
            }
            WireEvent::ChangeProposed { change, .. } => {
                let before = change.before.clone();
                if self.write(id, &change.path, before.as_deref(), &change.after).is_ok() {
                    return true;
                }
            }
            _ => {}
        }
        // A question, or a change that couldn't be written: it waits.
        if let Ok(live) = self.live(id) {
            live.pending.push(event);
        }
        false
    }

    fn close(&mut self, id: SessionId) -> Result<(), String> {
        let at = self
            .sessions
            .iter()
            .position(|l| l.session.id == id)
            .ok_or_else(|| format!("there is no session {}", id.0))?;
        let live = self.sessions.remove(at);
        if let Some(run) = live.session.active_run() {
            self.host.cancel(run);
        }
        self.store.delete(id);
        for c in self.clients.values_mut() {
            c.attached.remove(&id);
        }
        self.broadcast_list();
        Ok(())
    }

    /// Drops what `settled` matches from `id`'s pending.
    fn settle(&mut self, id: SessionId, settled: impl Fn(&WireEvent) -> bool) {
        if let Ok(live) = self.live(id) {
            live.pending.retain(|e| !settled(e));
        }
    }

    /// Lands every event the host has, and the saved sessions once read.
    fn pump(&mut self) {
        if let Some(history) = self.store.take_history() {
            for session in history.sessions {
                if !self.sessions.iter().any(|l| l.session.id == session.id) {
                    self.sessions.push(Live { session, pending: Vec::new() });
                }
            }
            self.broadcast_list();
        }
        for list in self.host.drain_models() {
            self.land_models(list);
        }
        for event in self.host.drain() {
            self.land(event);
        }
    }

    /// One event: kept as pending if it waits on the person, folded into its session, and sent
    /// to every client following it.
    pub(crate) fn land(&mut self, RunEvent { session: id, event }: RunEvent) {
        let wire = WireEvent::from(&event);
        let Ok(live) = self.live(id) else { return };
        let yolo = live.session.yolo;
        let mut listed = false;
        match &event {
            AgentEvent::ApprovalRequested { .. }
            | AgentEvent::QuestionAsked { .. }
            | AgentEvent::ChangeProposed { .. } => {
                if let AgentEvent::ChangeProposed { change, .. } = &event {
                    // A newer proposal for the file replaces the older.
                    live.pending.retain(|e| !proposes(e, &change.path));
                }
                if yolo {
                    self.allow_alone(id, wire.clone());
                } else {
                    live.pending.push(wire.clone());
                }
                listed = true;
            }
            _ => {
                let applied = live.session.apply(&event);
                if applied && event.is_terminal() {
                    // What asked within the run no longer waits; its changes still do.
                    let run = event.run().0;
                    live.pending.retain(|e| !matches!(e, WireEvent::ApprovalRequested { run: r, .. } | WireEvent::QuestionAsked { run: r, .. } if *r == run));
                    listed = true;
                }
                let step_ended = matches!(event, AgentEvent::ToolCallFinished { .. } | AgentEvent::Steered { .. })
                    || event.is_terminal();
                if applied && step_ended {
                    self.save(id);
                }
            }
        }
        let message = ServerMsg::Event { session: id.0, event: wire };
        let followers: Vec<ClientId> =
            self.clients.iter().filter(|(_, c)| c.attached.contains(&id)).map(|(k, _)| *k).collect();
        for client in followers {
            self.send(client, &message);
        }
        if listed {
            self.broadcast_list();
        }
    }

    fn save(&self, id: SessionId) {
        if let Some(live) = self.sessions.iter().find(|l| l.session.id == id) {
            self.store.save(live.session.clone());
        }
    }

    fn infos(&self) -> Vec<SessionInfo> {
        self.sessions
            .iter()
            .map(|l| SessionInfo {
                session: l.session.id.0,
                title: l.session.title.clone(),
                folder: l.session.project.as_deref().map(shown),
                status: WireStatus::from(&l.session.status),
                waiting: l
                    .pending
                    .iter()
                    .any(|e| matches!(e, WireEvent::ApprovalRequested { .. } | WireEvent::QuestionAsked { .. })),
                preview: l.session.preview().map(str::to_owned),
            })
            .collect()
    }

    fn broadcast_list(&mut self) {
        let message = ServerMsg::Sessions { id: None, sessions: self.infos() };
        let greeted: Vec<ClientId> = self.clients.iter().filter(|(_, c)| c.greeted).map(|(k, _)| *k).collect();
        for client in greeted {
            self.send(client, &message);
        }
    }

    /// Queues `message` for `client`; one that can't take it (too far behind, gone) is dropped.
    fn send(&mut self, client: ClientId, message: &ServerMsg) {
        let Some(c) = self.clients.get(&client) else { return };
        let line = match encode(message) {
            Ok(line) => line,
            Err(e) => {
                crate::log::say(format_args!("a message couldn't be written: {e}"));
                return;
            }
        };
        match c.lines.try_send(line) {
            Ok(()) => {}
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => self.kick(client),
        }
    }

    /// Lets `client` go: what it was told still goes out, then its connection ends.
    fn drop_client(&mut self, client: ClientId) {
        self.clients.remove(&client);
    }

    /// Ends `client`'s connection at once, whatever it has not read.
    fn kick(&mut self, client: ClientId) {
        if let Some(mut c) = self.clients.remove(&client)
            && let Some(close) = c.close.take()
        {
            close();
        }
    }
}

/// `result` as the answer to request `id`: `ok` of its value, or `error`.
fn answered<T>(id: String, result: Result<T, String>, ok: impl FnOnce(T) -> ServerMsg) -> ServerMsg {
    match result {
        Ok(value) => ok(value),
        Err(message) => ServerMsg::Error { id: Some(id), message },
    }
}

/// Whether `event` asked the person about `call` of `run`.
fn asks(event: &WireEvent, run: u64, call: &ToolCallId) -> bool {
    matches!(event, WireEvent::ApprovalRequested { run: r, call: c, .. } | WireEvent::QuestionAsked { run: r, call: c, .. } if *r == run && *c == call.0)
}

/// Whether `event` proposed a change to `path`.
fn proposes(event: &WireEvent, path: &str) -> bool {
    matches!(event, WireEvent::ChangeProposed { change, .. } if change.path == path)
}

/// `folder` with a leading `~` as the home folder.
fn expand(folder: &str) -> PathBuf {
    let rest = folder.strip_prefix("~/").or_else(|| (folder == "~").then_some(""));
    match (rest, dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(folder),
    }
}

/// A session id no session has: random, so one that is gone is never taken for another.
fn fresh_id(taken: impl Fn(u64) -> bool) -> u64 {
    use std::hash::{BuildHasher, RandomState};
    loop {
        let id = RandomState::new().hash_one(std::time::SystemTime::now()) >> 1;
        if id != 0 && !taken(id) {
            return id;
        }
    }
}

fn local_today() -> Day {
    use chrono::Datelike;
    let now = chrono::Local::now().date_naive();
    Day::from_ymd(now.year(), now.month(), now.day())
}

/// This machine's name, as it calls itself.
fn machine_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|n| n.trim().to_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "this machine".into())
}

/// `path` as a person reads it: without the `\\?\` Windows puts before a path it resolved.
fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_owned(),
        _ => text.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resolved_windows_path_is_shown_plain() {
        assert_eq!(shown(Path::new(r"\\?\C:\Users\ana\app")), r"C:\Users\ana\app");
        assert_eq!(shown(Path::new(r"\\?\UNC\server\share")), r"\\?\UNC\server\share");
        assert_eq!(shown(Path::new("/home/ana/app")), "/home/ana/app");
    }

    #[test]
    fn a_folder_starting_with_a_tilde_is_in_the_home() {
        let home = dirs::home_dir().unwrap();
        assert_eq!(expand("~/code/app"), home.join("code/app"));
        assert_eq!(expand("~"), home);
        assert_eq!(expand("/srv/app"), PathBuf::from("/srv/app"));
    }
}
