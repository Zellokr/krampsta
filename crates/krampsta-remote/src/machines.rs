//! The machines Krampsta reaches, as [`krampsta_agent::Machines`]: each added by its address,
//! saved in `machines.json`, followed by a thread of its own that connects ([`Connector`]: the
//! system's `ssh` running `krampsta-server stdio` there), greets the server, asks for its sessions
//! and keeps them as they come. A connection that fails or drops is tried again every
//! [`RETRY`]; meanwhile the machine keeps the sessions it last listed.

use std::io::{BufRead, BufReader, Read as _, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use krampsta_agent::{MachineState, MachineStatus, Machines, Notifier, RemoteSession};
use serde::{Deserialize, Serialize};

use crate::{ClientMsg, ProtocolError, ServerMsg, SessionInfo, VERSION, encode, read};

/// How long a machine that failed waits before the next try.
pub const RETRY: Duration = Duration::from_secs(5);

/// Where a machine is: what `ssh` is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    /// `user@host`, `host` or a `~/.ssh/config` alias.
    pub destination: String,
    pub port: Option<u16>,
}

impl Address {
    /// `ssh://user@host:port`, `user@host:port`, `user@host` or an alias. Only what a host name and
    /// a user name hold: never a leading `-`, which `ssh` would read as an option.
    pub fn parse(text: &str) -> Result<Address, String> {
        let text = text.trim();
        let bare = text.strip_prefix("ssh://").unwrap_or(text).trim_end_matches('/');
        let (destination, port) = match bare.rsplit_once(':') {
            Some((destination, port)) => {
                let port =
                    port.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("`{port}` isn't a port"))?;
                (destination, Some(port))
            }
            None => (bare, None),
        };
        let ok = |part: &str| {
            !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        };
        let valid = match destination.split_once('@') {
            Some((user, host)) => ok(user) && ok(host),
            None => ok(destination),
        };
        if !valid || destination.starts_with('-') {
            return Err(format!(
                "`{text}` isn't a machine's address: give one such as ana@buildbox, buildbox:2222 or an alias of ~/.ssh/config"
            ));
        }
        Ok(Address { destination: destination.to_owned(), port })
    }

    /// As it is shown and saved.
    pub fn shown(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.destination),
            None => self.destination.clone(),
        }
    }
}

/// A connection to a machine's server: its lines both ways, and how it ended.
pub struct Link {
    pub reader: Box<dyn BufRead + Send>,
    pub writer: Box<dyn Write + Send>,
    pub control: Box<dyn Control>,
}

/// What a [`Link`] can do besides talk.
pub trait Control: Send + Sync {
    /// Ends it now (the machine was removed): a read waiting on it returns.
    fn close(&self);
    /// Why it ended, once it did, in words a person can act on (`None`: nothing to add).
    fn why(&self) -> Option<String>;
}

/// Opens connections to machines.
pub trait Connector: Send + Sync + 'static {
    fn connect(&self, address: &Address) -> std::io::Result<Link>;
}

/// The system's `ssh`, in batch mode: a login that would ask for a password fails with a reason
/// instead of waiting. The person's keys, agent, `~/.ssh/config` and `known_hosts` apply.
pub struct Ssh;

impl Connector for Ssh {
    fn connect(&self, address: &Address) -> std::io::Result<Link> {
        let mut command = Command::new("ssh");
        command.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=15"]);
        if let Some(port) = address.port {
            command.arg("-p").arg(port.to_string());
        }
        command
            .arg("--")
            .arg(&address.destination)
            .args(["krampsta-server", "stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window flashing up for it.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => std::io::Error::other("ssh isn't installed on this computer"),
            _ => e,
        })?;
        let (Some(stdout), Some(stdin), Some(mut stderr)) =
            (child.stdout.take(), child.stdin.take(), child.stderr.take())
        else {
            return Err(std::io::Error::other("ssh started without its pipes"));
        };
        let said = Arc::new(Mutex::new(String::new()));
        let heard = said.clone();
        std::thread::spawn(move || {
            let mut text = String::new();
            // What it said before the read failed is still worth keeping.
            let _ = stderr.read_to_string(&mut text);
            *heard.lock().unwrap_or_else(PoisonError::into_inner) = text;
        });
        Ok(Link {
            reader: Box::new(BufReader::new(stdout)),
            writer: Box::new(stdin),
            control: Box::new(SshControl { child: Mutex::new(child), said }),
        })
    }
}

struct SshControl {
    child: Mutex<Child>,
    said: Arc<Mutex<String>>,
}

impl Control for SshControl {
    fn close(&self) {
        // Gone already is as good as stopped.
        let _ = self.child.lock().unwrap_or_else(PoisonError::into_inner).kill();
    }

    fn why(&self) -> Option<String> {
        let status = self.child.lock().unwrap_or_else(PoisonError::into_inner).wait().ok();
        // Its stderr closes as it exits: what it said is in by now, or soon.
        std::thread::sleep(Duration::from_millis(50));
        let said = self.said.lock().unwrap_or_else(PoisonError::into_inner).clone();
        ssh_reason(&said, status.and_then(|s| s.code()))
    }
}

/// Why `ssh` ended, from what it said on stderr and its exit code.
fn ssh_reason(said: &str, code: Option<i32>) -> Option<String> {
    let last = said.lines().map(str::trim).rfind(|l| !l.is_empty());
    let lower = said.to_lowercase();
    if code == Some(127)
        || lower.contains("krampsta-server: not found")
        || lower.contains("command not found")
        || lower.contains("is not recognized")
    {
        return Some("krampsta-server isn't installed there, or isn't on the PATH ssh gives it".into());
    }
    last.map(str::to_owned)
}

/// What `machines.json` holds.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    machines: Vec<String>,
}

struct Entry {
    status: MachineStatus,
    stop: Arc<AtomicBool>,
    /// The connection now open, to end it when the machine is removed.
    link: Arc<Mutex<Option<Arc<dyn Control>>>>,
}

struct Shared {
    entries: Mutex<Vec<Entry>>,
    version: AtomicU64,
    notify: Mutex<Option<Notifier>>,
}

impl Shared {
    /// Changes the machine at `address`, if it is still there, and wakes the window.
    fn update(&self, address: &str, change: impl FnOnce(&mut MachineStatus)) {
        {
            let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(entry) = entries.iter_mut().find(|e| e.status.address == address) else { return };
            change(&mut entry.status);
        }
        self.version.fetch_add(1, Ordering::Relaxed);
        if let Some(notify) = self.notify.lock().unwrap_or_else(PoisonError::into_inner).clone() {
            notify();
        }
    }
}

/// The machines, each followed by a thread of its own.
pub struct RemoteMachines {
    shared: Arc<Shared>,
    connector: Arc<dyn Connector>,
    /// `machines.json`; `None`: nothing is saved (tests).
    file: Option<PathBuf>,
}

impl RemoteMachines {
    /// The machines saved in `file`, reached with `connector`, connecting at once.
    pub fn open(file: Option<PathBuf>, connector: Arc<dyn Connector>) -> Result<Self, String> {
        let saved = match &file {
            Some(file) => load(file)?,
            None => Saved::default(),
        };
        let shared =
            Arc::new(Shared { entries: Mutex::new(Vec::new()), version: AtomicU64::new(0), notify: Mutex::new(None) });
        let machines = RemoteMachines { shared, connector, file };
        for text in saved.machines {
            match Address::parse(&text) {
                Ok(address) => machines.follow(address),
                Err(e) => return Err(format!("machines.json: {e}")),
            }
        }
        Ok(machines)
    }

    fn follow(&self, address: Address) {
        let stop = Arc::new(AtomicBool::new(false));
        let link = Arc::new(Mutex::new(None));
        let status = MachineStatus { address: address.shown(), state: MachineState::Connecting, sessions: Vec::new() };
        self.shared.entries.lock().unwrap_or_else(PoisonError::into_inner).push(Entry {
            status,
            stop: stop.clone(),
            link: link.clone(),
        });
        let (shared, connector) = (self.shared.clone(), self.connector.clone());
        std::thread::spawn(move || follow(&shared, connector.as_ref(), &address, &stop, &link));
    }

    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        let machines = self.statuses().into_iter().map(|s| s.address).collect();
        let text = serde_json::to_string_pretty(&Saved { machines }).map_err(|e| e.to_string())?;
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{} can't be made: {e}", dir.display()))?;
        }
        std::fs::write(file, text).map_err(|e| format!("{} can't be written: {e}", file.display()))
    }
}

fn load(file: &Path) -> Result<Saved, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{} can't be read: {e}", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Saved::default()),
        Err(e) => Err(format!("{} can't be read: {e}", file.display())),
    }
}

impl Machines for RemoteMachines {
    fn version(&self) -> u64 {
        self.shared.version.load(Ordering::Relaxed)
    }

    fn statuses(&self) -> Vec<MachineStatus> {
        self.shared.entries.lock().unwrap_or_else(PoisonError::into_inner).iter().map(|e| e.status.clone()).collect()
    }

    fn set_notifier(&self, notify: Notifier) {
        *self.shared.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }

    fn add(&self, text: &str) -> Result<(), String> {
        let address = Address::parse(text)?;
        if self.statuses().iter().any(|s| s.address == address.shown()) {
            return Err(format!("{} is already added", address.shown()));
        }
        self.follow(address);
        self.shared.version.fetch_add(1, Ordering::Relaxed);
        self.save()
    }

    fn remove(&self, address: &str) -> Result<(), String> {
        let removed = {
            let mut entries = self.shared.entries.lock().unwrap_or_else(PoisonError::into_inner);
            let at = entries
                .iter()
                .position(|e| e.status.address == address)
                .ok_or_else(|| format!("{address} isn't added"))?;
            entries.remove(at)
        };
        removed.stop.store(true, Ordering::Relaxed);
        if let Some(link) = removed.link.lock().unwrap_or_else(PoisonError::into_inner).take() {
            link.close();
        }
        self.shared.version.fetch_add(1, Ordering::Relaxed);
        self.save()
    }
}

/// A machine's thread: connects, follows, and tries again, until it is removed.
fn follow(
    shared: &Shared,
    connector: &dyn Connector,
    address: &Address,
    stop: &AtomicBool,
    open: &Mutex<Option<Arc<dyn Control>>>,
) {
    let shown = address.shown();
    while !stop.load(Ordering::Relaxed) {
        shared.update(&shown, |s| s.state = MachineState::Connecting);
        let ended = match connector.connect(address) {
            Ok(link) => {
                let control: Arc<dyn Control> = Arc::from(link.control);
                *open.lock().unwrap_or_else(PoisonError::into_inner) = Some(control.clone());
                let ended = talk(shared, &shown, link.reader, link.writer);
                *open.lock().unwrap_or_else(PoisonError::into_inner) = None;
                match ended {
                    Ended::Refused(why) => MachineState::Refused(why),
                    Ended::Dropped(said) => {
                        let why = control.why().or(said).unwrap_or_else(|| "the connection closed".into());
                        if refusal(&why) { MachineState::Refused(why) } else { MachineState::Unreachable(why) }
                    }
                }
            }
            Err(e) => MachineState::Unreachable(e.to_string()),
        };
        if stop.load(Ordering::Relaxed) {
            return;
        }
        shared.update(&shown, |s| s.state = ended);
        let mut waited = Duration::ZERO;
        while waited < RETRY && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(100));
            waited += Duration::from_millis(100);
        }
    }
}

enum Ended {
    /// The server said no, and why.
    Refused(String),
    /// The connection ended; what the server said last, if it said why.
    Dropped(Option<String>),
}

/// One connection: hello, the list, and the lists that follow until it ends.
fn talk(shared: &Shared, shown: &str, mut reader: Box<dyn BufRead + Send>, mut writer: Box<dyn Write + Send>) -> Ended {
    let hello = ClientMsg::Hello { version: VERSION, client: format!("Krampsta {}", env!("CARGO_PKG_VERSION")) };
    let list = ClientMsg::List { id: "machines".into() };
    let sent = [hello, list].iter().try_for_each(|m| {
        let line = encode(m).map_err(|e| std::io::Error::other(e.to_string()))?;
        writer.write_all(line.as_bytes())?;
        writer.flush()
    });
    if let Err(e) = sent {
        return Ended::Dropped(Some(format!("the connection failed: {e}")));
    }
    loop {
        match read::<ServerMsg>(&mut reader) {
            Ok(Some(ServerMsg::Hello { version, server, machine })) => {
                if let Err(e) = crate::check_version(version) {
                    return Ended::Refused(e.to_string());
                }
                shared.update(shown, |s| s.state = MachineState::Connected { name: machine, server });
            }
            Ok(Some(ServerMsg::Sessions { sessions, .. })) => {
                shared.update(shown, |s| s.sessions = sessions.into_iter().map(remote).collect());
            }
            Ok(Some(ServerMsg::Error { id: None, message })) => return Ended::Refused(message),
            // Answers to what this connection never asks: nothing to do.
            Ok(Some(_)) => {}
            Ok(None) | Err(ProtocolError::Io(_)) => return Ended::Dropped(None),
            Err(e) => return Ended::Dropped(Some(format!("its server said something that can't be read: {e}"))),
        }
    }
}

fn remote(info: SessionInfo) -> RemoteSession {
    RemoteSession {
        id: info.session,
        title: info.title,
        folder: info.folder,
        status: info.status.into(),
        waiting: info.waiting,
    }
}

/// Whether `why` says the machine was reached but said no.
fn refusal(why: &str) -> bool {
    let lower = why.to_lowercase();
    ["permission denied", "host key verification failed", "authentication", "too many authentication failures"]
        .iter()
        .any(|w| lower.contains(w))
}

#[cfg(test)]
mod tests {
    use std::net::{TcpListener, TcpStream};
    use std::time::Instant;

    use krampsta_core::AgentStatus;

    use super::*;
    use crate::WireStatus;

    /// What the fake server does with a connection.
    #[derive(Clone, Copy)]
    enum Plays {
        /// Greets, lists one session, then a second, and stays.
        Serves,
        /// Says no.
        Refuses,
    }

    /// Connections to a fake server on this machine, whatever the address.
    struct Fake(u16);

    struct Closer(TcpStream);

    impl Control for Closer {
        fn close(&self) {
            let _ = self.0.shutdown(std::net::Shutdown::Both);
        }
        fn why(&self) -> Option<String> {
            None
        }
    }

    impl Connector for Fake {
        fn connect(&self, _: &Address) -> std::io::Result<Link> {
            let stream = TcpStream::connect(("127.0.0.1", self.0))?;
            Ok(Link {
                reader: Box::new(BufReader::new(stream.try_clone()?)),
                writer: Box::new(stream.try_clone()?),
                control: Box::new(Closer(stream)),
            })
        }
    }

    fn info(session: u64, title: &str) -> SessionInfo {
        SessionInfo {
            session,
            title: title.into(),
            folder: Some("/home/ana/app".into()),
            status: WireStatus::Running,
            waiting: session == 2,
            preview: None,
        }
    }

    fn fake(plays: Plays) -> Fake {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                std::thread::spawn(move || {
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut out = stream;
                    let mut say = |m: &ServerMsg| out.write_all(encode(m).unwrap().as_bytes());
                    let Ok(Some(ClientMsg::Hello { .. })) = read::<ClientMsg>(&mut reader) else { return };
                    if let Plays::Refuses = plays {
                        let _ = say(&ServerMsg::Error { id: None, message: "not you".into() });
                        return;
                    }
                    let hello =
                        ServerMsg::Hello { version: VERSION, server: "0.1.0".into(), machine: "buildbox".into() };
                    let _ = say(&hello);
                    let Ok(Some(ClientMsg::List { id })) = read::<ClientMsg>(&mut reader) else { return };
                    let _ = say(&ServerMsg::Sessions { id: Some(id), sessions: vec![info(1, "Fix the tests")] });
                    let more = vec![info(2, "Ship it"), info(1, "Fix the tests")];
                    let _ = say(&ServerMsg::Sessions { id: None, sessions: more });
                    // Stays until the other side goes.
                    let _ = read::<ClientMsg>(&mut reader);
                });
            }
        });
        Fake(port)
    }

    fn until(machines: &RemoteMachines, done: impl Fn(&[MachineStatus]) -> bool) -> Vec<MachineStatus> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let statuses = machines.statuses();
            if done(&statuses) {
                return statuses;
            }
            assert!(Instant::now() < deadline, "never: {statuses:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn addresses_are_what_ssh_takes_and_nothing_else() {
        let parse = |t: &str| Address::parse(t).map(|a| (a.destination, a.port));
        assert_eq!(parse("ssh://ana@buildbox:2222/"), Ok(("ana@buildbox".into(), Some(2222))));
        assert_eq!(parse(" buildbox "), Ok(("buildbox".into(), None)));
        assert_eq!(parse("ana@10.0.0.7"), Ok(("ana@10.0.0.7".into(), None)));
        assert_eq!(Address::parse("ana@buildbox:2222").unwrap().shown(), "ana@buildbox:2222");
        for bad in ["", "-oProxyCommand=evil", "ana@", "@box", "a b", "box:port", "box:0", "ana@box;rm"] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_machine_connects_and_keeps_its_sessions_as_they_come() {
        let machines = RemoteMachines::open(None, Arc::new(fake(Plays::Serves))).unwrap();
        let woken = Arc::new(AtomicU64::new(0));
        let counter = woken.clone();
        machines.set_notifier(Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        }));
        machines.add("ana@buildbox").unwrap();
        let statuses = until(&machines, |s| s[0].sessions.len() == 2);
        let machine = &statuses[0];
        assert_eq!(machine.state, MachineState::Connected { name: "buildbox".into(), server: "0.1.0".into() });
        assert_eq!(machine.name(), "buildbox");
        assert_eq!(machine.sessions[0].title, "Ship it");
        assert!(machine.sessions[0].waiting);
        assert_eq!(machine.sessions[0].status, AgentStatus::Running);
        assert!(woken.load(Ordering::Relaxed) > 0, "the window is woken");
        assert!(machines.add("ana@buildbox").unwrap_err().contains("already added"));

        machines.remove("ana@buildbox").unwrap();
        assert!(machines.statuses().is_empty());
    }

    #[test]
    fn a_machine_that_says_no_is_refused_and_one_not_there_unreachable() {
        let machines = RemoteMachines::open(None, Arc::new(fake(Plays::Refuses))).unwrap();
        machines.add("ana@buildbox").unwrap();
        let statuses = until(&machines, |s| matches!(s[0].state, MachineState::Refused(_)));
        assert_eq!(statuses[0].state.problem(), Some("not you"));

        // A port nothing listens on.
        let free = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let machines = RemoteMachines::open(None, Arc::new(Fake(free))).unwrap();
        machines.add("buildbox").unwrap();
        until(&machines, |s| matches!(s[0].state, MachineState::Unreachable(_)));
    }

    #[test]
    fn machines_are_saved_and_come_back() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("machines.json");
        let fake = Arc::new(fake(Plays::Serves));
        let machines = RemoteMachines::open(Some(file.clone()), fake.clone()).unwrap();
        machines.add("ana@buildbox").unwrap();
        machines.add("ssh://ci:2222").unwrap();
        machines.remove("ana@buildbox").unwrap();
        let again = RemoteMachines::open(Some(file.clone()), fake).unwrap();
        assert_eq!(again.statuses().iter().map(|s| s.address.clone()).collect::<Vec<_>>(), ["ci:2222"]);
        std::fs::write(&file, "{").unwrap();
        assert!(RemoteMachines::open(Some(file), Arc::new(Fake(1))).is_err());
    }

    #[test]
    fn what_ssh_said_becomes_a_reason() {
        assert_eq!(
            ssh_reason("bash: krampsta-server: command not found\n", Some(127)).unwrap(),
            "krampsta-server isn't installed there, or isn't on the PATH ssh gives it"
        );
        let denied = ssh_reason("Warning: …\nana@buildbox: Permission denied (publickey).\n", Some(255)).unwrap();
        assert!(refusal(&denied), "{denied}");
        assert_eq!(ssh_reason("", Some(255)), None);
    }
}
