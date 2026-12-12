#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Krampsta following a session of the server, as the window does: through `RemoteMachines`
//! (here over the endpoint instead of ssh), the session whole and then its events, with the ids
//! it has here; a message, an approval and a change written there.

use std::io::{BufReader, Write as _};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::SCRIPT;
use krampsta_agent::{
    Decision, MOCK_PROVIDER, Machines, MemoryStore, REMOTE_IDS, RemoteAct, RemoteUpdate, RemoteWhat, is_remote,
};
use krampsta_core::{AgentEvent, MessageRole};
use krampsta_remote::machines::{Address, Connector, Control, Link, RemoteMachines};
use krampsta_remote::{ClientMsg, ServerMsg, VERSION, encode, read};
use krampsta_server::endpoint::{self, Knock};

mod common;

/// The server's endpoint on this machine, whatever the address.
struct Endpoint(PathBuf);

struct Closer(TcpStream);

impl Control for Closer {
    fn close(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
    fn why(&self) -> Option<String> {
        None
    }
}

impl Connector for Endpoint {
    fn connect(&self, _: &Address) -> std::io::Result<Link> {
        let address = endpoint::address(&self.0).ok_or_else(|| std::io::Error::other("no server running"))?;
        let mut stream = TcpStream::connect(("127.0.0.1", address.port))?;
        let knock = serde_json::to_string(&Knock { token: address.token }).map_err(std::io::Error::other)?;
        stream.write_all(format!("{knock}\n").as_bytes())?;
        Ok(Link {
            reader: Box::new(BufReader::new(stream.try_clone()?)),
            writer: Box::new(stream.try_clone()?),
            control: Box::new(Closer(stream)),
        })
    }
}

/// Opens a session in `folder` as another client would: its id there.
fn open_there(dir: &std::path::Path, folder: String) -> u64 {
    let link = Endpoint(dir.to_path_buf()).connect(&Address::parse("box").unwrap()).unwrap();
    let (mut reader, mut writer) = (link.reader, link.writer);
    let hello = ClientMsg::Hello { version: VERSION, client: "test".into() };
    let open = ClientMsg::Open { id: "o".into(), folder, title: None };
    for m in [hello, open] {
        writer.write_all(encode(&m).unwrap().as_bytes()).unwrap();
    }
    loop {
        match read::<ServerMsg>(&mut reader).unwrap() {
            Some(ServerMsg::Opened { session, .. }) => return session,
            Some(ServerMsg::Error { message, .. }) => panic!("{message}"),
            Some(_) => {}
            None => panic!("closed"),
        }
    }
}

/// What came and wasn't looked at yet, and everything that came (to say what did).
#[derive(Default)]
struct Inbox {
    unread: std::collections::VecDeque<RemoteUpdate>,
    seen: Vec<RemoteUpdate>,
}

/// Updates until one `found` matches; those before it are passed over.
fn until(machines: &RemoteMachines, inbox: &mut Inbox, found: impl Fn(&RemoteWhat) -> bool) -> RemoteWhat {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        while let Some(update) = inbox.unread.pop_front() {
            inbox.seen.push(update.clone());
            if found(&update.what) {
                return update.what;
            }
        }
        inbox.unread.extend(machines.drain());
        assert!(Instant::now() < deadline, "never came; seen: {:#?}", inbox.seen);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn prompt(text: &str) -> RemoteAct {
    RemoteAct::Prompt {
        text: text.into(),
        images: Vec::new(),
        provider: MOCK_PROVIDER.into(),
        model: Some(SCRIPT.into()),
        effort: None,
        command: false,
    }
}

#[test]
fn a_session_there_is_followed_asked_and_answered_from_here() {
    let (dir, project) = common::start(Arc::new(MemoryStore::new()));
    let there = open_there(dir.path(), project.path().to_string_lossy().into_owned());
    let machines = RemoteMachines::open(None, Arc::new(Endpoint(dir.path().to_path_buf()))).unwrap();
    machines.add("box").unwrap();
    let here = machines.attach("box", there).unwrap();
    assert!(is_remote(here));
    assert_eq!(machines.attach("box", there).unwrap(), here, "followed once");

    let mut seen = Inbox::default();
    let first = until(&machines, &mut seen, |w| matches!(w, RemoteWhat::Snapshot { .. }));
    let RemoteWhat::Snapshot { session, .. } = first else { unreachable!() };
    assert_eq!(session.id, here);

    // A command asks first; the person's message comes whole with the session.
    machines.act(here, prompt("run: echo hi")).unwrap();
    let RemoteWhat::Snapshot { session, .. } =
        until(&machines, &mut seen, |w| matches!(w, RemoteWhat::Snapshot { .. }))
    else {
        unreachable!()
    };
    let last = session.messages.iter().rfind(|m| m.role == MessageRole::User).unwrap();
    assert_eq!(last.content, "run: echo hi");
    let asked = until(&machines, &mut seen, |w| matches!(w, RemoteWhat::Event(AgentEvent::ApprovalRequested { .. })));
    let RemoteWhat::Event(AgentEvent::ApprovalRequested { run, call, .. }) = asked else { unreachable!() };
    assert!(run.0 > REMOTE_IDS, "its run has an id of here: {run}");
    machines.act(here, RemoteAct::Approve { run, call, decision: Decision::Deny }).unwrap();
    let ended = until(&machines, &mut seen, |w| matches!(w, RemoteWhat::Event(e) if e.is_terminal()));
    assert_eq!(ended, RemoteWhat::Event(AgentEvent::Completed { run }));

    // A change proposed there is written there.
    machines.act(here, prompt("edit: notes.txt")).unwrap();
    let proposed = until(&machines, &mut seen, |w| matches!(w, RemoteWhat::Event(AgentEvent::ChangeProposed { .. })));
    let RemoteWhat::Event(AgentEvent::ChangeProposed { change, .. }) = proposed else { unreachable!() };
    let write = RemoteAct::Write { path: change.path.clone(), expected: None, content: change.after.to_string() };
    machines.act(here, write).unwrap();
    let written =
        until(&machines, &mut seen, |w| matches!(w, RemoteWhat::Written { .. } | RemoteWhat::NotWritten { .. }));
    assert_eq!(written, RemoteWhat::Written { path: "notes.txt".into() });
    assert_eq!(std::fs::read_to_string(project.path().join("notes.txt")).unwrap(), "hello\n");

    machines.detach(here);
    assert!(machines.act(here, RemoteAct::Cancel).is_err(), "no longer followed");
}
