//! The other machines Krampsta reaches (`krampsta-remote`, over ssh), as the UI shows them: how
//! each is reached, whether it answers and the sessions its `krampsta-server` keeps. The UI never
//! talks to a machine; it reads [`Machines::statuses`] when [`Machines::version`] moves, woken by
//! the notifier.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use krampsta_core::{AgentEvent, AgentStatus, RunId, Session, SessionId, ToolCallId};

use crate::ask::Reply;
use crate::{Decision, EffortLevel, Notifier, Provider};

/// Where the connection to a machine is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineState {
    Connecting,
    /// Its server answered: what it calls itself, and its version.
    Connected {
        name: String,
        server: String,
    },
    /// It couldn't be reached (no route, ssh failed, no server there): why. Tried again soon.
    Unreachable(String),
    /// It was reached and said no (a login refused, another protocol): why. Tried again soon.
    Refused(String),
}

impl MachineState {
    /// What went wrong, if something did.
    pub fn problem(&self) -> Option<&str> {
        match self {
            MachineState::Unreachable(why) | MachineState::Refused(why) => Some(why),
            _ => None,
        }
    }
}

/// A session a machine's server keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteSession {
    /// Its id on that machine.
    pub id: u64,
    pub title: String,
    /// The folder it works in, as that machine writes it.
    pub folder: Option<String>,
    pub status: AgentStatus,
    /// Something waits on the person (an approval, a question).
    pub waiting: bool,
}

/// One machine added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineStatus {
    /// How it was added and is reached (`ana@buildbox`, `buildbox`, `ana@buildbox:2222`).
    pub address: String,
    pub state: MachineState,
    /// Its sessions, newest first, as its server last said; kept while it is unreachable.
    pub sessions: Vec<RemoteSession>,
    /// The providers its server can run, as it last said (empty until it does).
    pub providers: Vec<Provider>,
    /// The models of each provider asked for ([`Machines::models`]), by provider id: the list, or
    /// why it couldn't be read there.
    pub models: HashMap<String, Result<Vec<RemoteModel>, String>>,
}

/// A model a provider of another machine offers, and the reasoning efforts it takes (empty when
/// its provider takes none or didn't say).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteModel {
    pub name: String,
    pub efforts: Vec<EffortLevel>,
}

impl MachineStatus {
    /// A machine just added: connecting, and nothing known of it yet.
    pub fn connecting(address: impl Into<String>) -> Self {
        MachineStatus {
            address: address.into(),
            state: MachineState::Connecting,
            sessions: Vec::new(),
            providers: Vec::new(),
            models: HashMap::new(),
        }
    }

    /// The name to show: what the machine calls itself once it answered, else its address.
    pub fn name(&self) -> &str {
        match &self.state {
            MachineState::Connected { name, .. } => name,
            _ => &self.address,
        }
    }
}

/// The machines added while Krampsta runs. Cheap to ask: no I/O, no waiting.
pub trait Machines: Send + Sync + 'static {
    /// Grows whenever a machine's state or its sessions change.
    fn version(&self) -> u64;

    /// Every machine, in the order added.
    fn statuses(&self) -> Vec<MachineStatus>;

    /// Called whenever something changes, from here on (the window's waker).
    fn set_notifier(&self, notify: Notifier);

    /// Adds the machine at `address` (`ssh://user@host:port`, `user@host` or a `~/.ssh/config`
    /// alias), starts connecting and saves it. Err: why it can't be added, before anything changes.
    fn add(&self, address: &str) -> Result<(), String> {
        Err(format!("`{address}` can't be added here"))
    }

    /// Forgets the machine at `address` (its sessions go on there) and saves that.
    fn remove(&self, address: &str) -> Result<(), String> {
        Err(format!("`{address}` can't be removed here"))
    }

    /// Follows the session `session` of the machine at `address`: the id it has here (from
    /// [`REMOTE_IDS`] up; the same while Krampsta runs), and then, by [`drain`](Self::drain), the
    /// session whole and its events. Following one already followed gives its id again.
    fn attach(&self, address: &str, session: u64) -> Result<SessionId, String> {
        let _ = session;
        Err(format!("{address}'s sessions can't be followed here"))
    }

    /// Stops following `session` (a tab closed); its agent goes on there.
    fn detach(&self, session: SessionId) {
        let _ = session;
    }

    /// Asks the machine to do `act` in `session`. Err: why it can't be asked now (not connected).
    /// What it answers comes by [`drain`](Self::drain).
    fn act(&self, session: SessionId, act: RemoteAct) -> Result<(), String> {
        let _ = (session, act);
        Err("this session's machine can't be reached from here".into())
    }

    /// What came from the machines for the sessions followed, since the last call.
    fn drain(&self) -> Vec<RemoteUpdate> {
        Vec::new()
    }

    /// Asks the machine at `address` for the folders in `path` (`~` is its home). They come by
    /// [`answers`](Self::answers). Err: why it can't be asked now (not connected).
    fn folders(&self, address: &str, path: &str) -> Result<(), String> {
        let _ = path;
        Err(format!("{address}'s folders can't be listed here"))
    }

    /// Asks the machine at `address` to start a session in its `folder`. It comes by
    /// [`answers`](Self::answers). Err: why it can't be asked now (not connected).
    fn open(&self, address: &str, folder: &str) -> Result<(), String> {
        let _ = folder;
        Err(format!("{address} can't start sessions from here"))
    }

    /// What the machines answered to [`folders`](Self::folders) and [`open`](Self::open),
    /// since the last call.
    fn answers(&self) -> Vec<MachineAnswer> {
        Vec::new()
    }

    /// Asks the machine at `address` for the models of its `provider`: they come in its
    /// [`MachineStatus::models`]. Err: why it can't be asked now (not connected).
    fn models(&self, address: &str, provider: &str) -> Result<(), String> {
        let _ = provider;
        Err(format!("{address}'s models can't be listed here"))
    }
}

/// A folder of another machine, as that machine writes its paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteFolder {
    /// Whole, from its root.
    pub path: String,
    /// The folder it is in; `None` for a root.
    pub parent: Option<String>,
    /// The folders in it, by name: name and whole path. Hidden ones are left out.
    pub folders: Vec<(String, String)>,
    /// How many more it has than `folders` lists.
    pub more: usize,
}

/// What the machine at `address` answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineAnswer {
    pub address: String,
    pub what: MachineSaid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MachineSaid {
    /// The folders in `path`, as it was asked; or why they can't be listed.
    Folders { path: String, listed: Result<RemoteFolder, String> },
    /// The session started in `folder`, as it was asked: its id there; or why none was.
    Opened { folder: String, session: Result<u64, String> },
}

/// The ids of the sessions and runs of other machines start here, so they never meet this
/// machine's (which count from 1, or from the clock) nor each other's.
pub const REMOTE_IDS: u64 = 1 << 62;

/// Whether `session` is one of another machine's.
pub fn is_remote(session: SessionId) -> bool {
    session.0 >= REMOTE_IDS
}

/// What the person does in another machine's session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteAct {
    /// A message (or, with `command`, a command to run there), with the model to answer it.
    Prompt {
        text: String,
        images: Vec<Arc<str>>,
        provider: String,
        model: Option<String>,
        effort: Option<String>,
        command: bool,
    },
    /// Words for the agent at work, read at its next step.
    Steer(String),
    Cancel,
    Approve {
        run: RunId,
        call: ToolCallId,
        decision: Decision,
    },
    Reply {
        run: RunId,
        call: ToolCallId,
        reply: Reply,
    },
    /// Writes a proposed change there, if the file still holds `expected`.
    Write {
        path: String,
        expected: Option<String>,
        content: String,
    },
    /// Rejects the change proposed for `path`.
    Discard {
        path: String,
    },
    SetYolo(bool),
}

/// Something from a machine for a session followed.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteUpdate {
    pub session: SessionId,
    pub what: RemoteWhat,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RemoteWhat {
    /// The session whole, as `session` here: it replaces what was shown. `pending` is what still
    /// waits on the person (approvals, questions, changes), as the events that asked.
    Snapshot {
        session: Box<Session>,
        pending: Vec<AgentEvent>,
    },
    Event(AgentEvent),
    /// A change was written there.
    Written {
        path: String,
    },
    /// A change couldn't be written there: why.
    NotWritten {
        path: String,
        why: String,
    },
    /// Something asked couldn't be done, or the connection dropped: why, for the person.
    Problem(String),
}

/// A fixed list, for scenes and tests.
#[derive(Default)]
pub struct FixedMachines {
    statuses: Mutex<Vec<MachineStatus>>,
    notify: Mutex<Option<Notifier>>,
    version: std::sync::atomic::AtomicU64,
    /// The sessions followed: their machine and id there, by their id here.
    followed: Mutex<Vec<(SessionId, String, u64)>>,
    /// What was asked of them, in order.
    acts: Mutex<Vec<(SessionId, RemoteAct)>>,
    /// What `drain` gives next.
    updates: Mutex<Vec<RemoteUpdate>>,
    /// The model lists asked for: machine and provider, in order.
    models_asked: Mutex<Vec<(String, String)>>,
    /// The folders listed and the sessions asked for: machine and path, in order.
    folders_asked: Mutex<Vec<(String, String)>>,
    opens_asked: Mutex<Vec<(String, String)>>,
    /// What `answers` gives next.
    answers: Mutex<Vec<MachineAnswer>>,
}

impl FixedMachines {
    pub fn new(statuses: Vec<MachineStatus>) -> Self {
        FixedMachines { statuses: Mutex::new(statuses), ..Self::default() }
    }
}

impl FixedMachines {
    /// What `drain` gives next, as if a machine sent it.
    pub fn push(&self, update: RemoteUpdate) {
        lock(&self.updates).push(update);
    }

    /// What was asked of the sessions followed, in order, taken.
    pub fn take_acts(&self) -> Vec<(SessionId, RemoteAct)> {
        std::mem::take(&mut *lock(&self.acts))
    }

    /// The model lists asked for (machine, provider), in order, taken.
    pub fn take_models_asked(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *lock(&self.models_asked))
    }

    /// The folders asked for (machine, path), in order, taken.
    pub fn take_folders_asked(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *lock(&self.folders_asked))
    }

    /// The sessions asked for (machine, folder), in order, taken.
    pub fn take_opens_asked(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *lock(&self.opens_asked))
    }

    /// What `answers` gives next, as if a machine sent it.
    pub fn answer(&self, address: &str, what: MachineSaid) {
        lock(&self.answers).push(MachineAnswer { address: address.to_owned(), what });
    }

    /// Sets what a machine says of its `provider`'s models, as if it answered.
    pub fn set_models(&self, address: &str, provider: &str, models: Result<Vec<RemoteModel>, String>) {
        if let Some(status) = lock(&self.statuses).iter_mut().find(|s| s.address == address) {
            status.models.insert(provider.to_owned(), models);
        }
        self.version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Machines for FixedMachines {
    fn version(&self) -> u64 {
        self.version.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn statuses(&self) -> Vec<MachineStatus> {
        self.statuses.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn set_notifier(&self, notify: Notifier) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }

    /// Adds it as connecting (it never connects); an address with a space is refused, as ssh would.
    fn add(&self, address: &str) -> Result<(), String> {
        if address.trim().is_empty() || address.contains(char::is_whitespace) {
            return Err(format!("`{address}` isn't a machine's address"));
        }
        let mut statuses = self.statuses.lock().unwrap_or_else(PoisonError::into_inner);
        if statuses.iter().any(|s| s.address == address) {
            return Err(format!("{address} is already added"));
        }
        statuses.push(MachineStatus::connecting(address));
        self.version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn remove(&self, address: &str) -> Result<(), String> {
        self.statuses.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.address != address);
        self.version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// Follows it (it never connects: what it sends is what [`FixedMachines::push`] was given).
    fn attach(&self, address: &str, session: u64) -> Result<SessionId, String> {
        let mut followed = lock(&self.followed);
        if let Some((here, ..)) = followed.iter().find(|(_, a, t)| a == address && *t == session) {
            return Ok(*here);
        }
        let here = SessionId(REMOTE_IDS + followed.len() as u64 + 1);
        followed.push((here, address.to_owned(), session));
        Ok(here)
    }

    fn detach(&self, session: SessionId) {
        lock(&self.followed).retain(|(here, ..)| *here != session);
    }

    fn act(&self, session: SessionId, act: RemoteAct) -> Result<(), String> {
        if !lock(&self.followed).iter().any(|(here, ..)| *here == session) {
            return Err("this session isn't followed".into());
        }
        lock(&self.acts).push((session, act));
        Ok(())
    }

    fn drain(&self) -> Vec<RemoteUpdate> {
        std::mem::take(&mut *lock(&self.updates))
    }

    /// Notes it (the answer is what [`FixedMachines::answer`] is given).
    fn folders(&self, address: &str, path: &str) -> Result<(), String> {
        lock(&self.folders_asked).push((address.to_owned(), path.to_owned()));
        Ok(())
    }

    /// Notes it, as `folders`.
    fn open(&self, address: &str, folder: &str) -> Result<(), String> {
        lock(&self.opens_asked).push((address.to_owned(), folder.to_owned()));
        Ok(())
    }

    fn answers(&self) -> Vec<MachineAnswer> {
        std::mem::take(&mut *lock(&self.answers))
    }

    /// Notes it (the answer is what [`FixedMachines::set_models`] sets).
    fn models(&self, address: &str, provider: &str) -> Result<(), String> {
        lock(&self.models_asked).push((address.to_owned(), provider.to_owned()));
        Ok(())
    }
}
