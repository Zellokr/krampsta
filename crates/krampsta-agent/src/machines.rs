//! The other machines Krampsta reaches (`krampsta-remote`, over ssh), as the UI shows them: how
//! each is reached, whether it answers and the sessions its `krampsta-server` keeps. The UI never
//! talks to a machine; it reads [`Machines::statuses`] when [`Machines::version`] moves, woken by
//! the notifier.

use std::sync::{Mutex, PoisonError};

use krampsta_core::AgentStatus;

use crate::Notifier;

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
}

impl MachineStatus {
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
}

/// A fixed list, for scenes and tests.
#[derive(Default)]
pub struct FixedMachines {
    statuses: Mutex<Vec<MachineStatus>>,
    notify: Mutex<Option<Notifier>>,
    version: std::sync::atomic::AtomicU64,
}

impl FixedMachines {
    pub fn new(statuses: Vec<MachineStatus>) -> Self {
        FixedMachines { statuses: Mutex::new(statuses), ..Self::default() }
    }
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
        statuses.push(MachineStatus { address: address.into(), state: MachineState::Connecting, sessions: Vec::new() });
        self.version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn remove(&self, address: &str) -> Result<(), String> {
        self.statuses.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| s.address != address);
        self.version.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }
}
