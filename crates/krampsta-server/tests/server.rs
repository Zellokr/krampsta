#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The server as a client meets it: through its endpoint, with the token, speaking the protocol.
//! Its agent is the simulated one, its history in memory, its folder a temporary one.

use std::io::{BufReader, Write as _};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use common::SCRIPT;
use krampsta_agent::{MOCK_PROVIDER, MemoryStore};
use krampsta_remote::{ClientMsg, Decision, Kind, Selection, ServerMsg, VERSION, WireEvent, WireStatus, encode, read};
use krampsta_server::endpoint::{self, Knock};

mod common;

struct Server {
    dir: tempfile::TempDir,
    project: tempfile::TempDir,
    store: Arc<MemoryStore>,
}

impl Server {
    fn start(store: Arc<MemoryStore>) -> Server {
        let (dir, project) = common::start(store.clone());
        Server { dir, project, store }
    }

    fn folder(&self) -> String {
        self.project.path().to_string_lossy().into_owned()
    }

    fn connect(&self) -> Client {
        let address = endpoint::address(self.dir.path()).unwrap();
        let stream = TcpStream::connect(("127.0.0.1", address.port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut client = Client { reader: BufReader::new(stream.try_clone().unwrap()), stream };
        client.line(&serde_json::to_string(&Knock { token: address.token }).unwrap());
        client
    }
}

struct Client {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Client {
    fn line(&mut self, line: &str) {
        self.stream.write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    fn send(&mut self, message: &ClientMsg) {
        self.stream.write_all(encode(message).unwrap().as_bytes()).unwrap();
    }

    /// The next message, or `None` once the server closed the connection.
    fn next(&mut self) -> Option<ServerMsg> {
        read(&mut self.reader).unwrap()
    }

    /// Messages until one `found` matches; the session lists that come on their own are skipped.
    fn until(&mut self, found: impl Fn(&ServerMsg) -> bool) -> ServerMsg {
        loop {
            let message = self.next().expect("the server closed the connection");
            if found(&message) {
                return message;
            }
        }
    }

    fn hello(server: &Server) -> Client {
        let mut client = server.connect();
        client.send(&ClientMsg::Hello { version: VERSION, client: "test".into() });
        assert!(matches!(client.next(), Some(ServerMsg::Hello { version: VERSION, .. })));
        client
    }

    fn open(&mut self, folder: String) -> u64 {
        self.send(&ClientMsg::Open { id: "o".into(), folder, title: None });
        let ServerMsg::Opened { session, .. } =
            self.until(|m| matches!(m, ServerMsg::Opened { .. } | ServerMsg::Error { .. }))
        else {
            panic!("not opened")
        };
        session
    }

    fn prompt(&mut self, session: u64, text: &str) -> u64 {
        // `run:` and `edit:` go to the scripted engine; anything else, to the simulated agent.
        let model = (text.starts_with("run:") || text.starts_with("edit:")).then(|| SCRIPT.to_owned());
        let selection = Selection { provider: MOCK_PROVIDER.into(), model, effort: None };
        let command = text.starts_with('!');
        self.send(&ClientMsg::Prompt {
            id: "p".into(),
            session,
            text: text.into(),
            images: Vec::new(),
            selection,
            command,
        });
        match self.until(|m| matches!(m, ServerMsg::Started { .. } | ServerMsg::Error { .. })) {
            ServerMsg::Started { run, .. } => run,
            other => panic!("{other:?}"),
        }
    }

    /// The events of `session` until its run ends.
    fn events_to_end(&mut self, session: u64) -> Vec<WireEvent> {
        let mut events = Vec::new();
        loop {
            if let ServerMsg::Event { session: s, event } = self.until(|m| matches!(m, ServerMsg::Event { .. })) {
                assert_eq!(s, session);
                let end = matches!(
                    event,
                    WireEvent::Completed { .. } | WireEvent::Failed { .. } | WireEvent::Cancelled { .. }
                );
                events.push(event);
                if end {
                    return events;
                }
            }
        }
    }
}

#[test]
fn a_connection_without_the_token_or_hello_is_refused() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let address = endpoint::address(server.dir.path()).unwrap();
    let stream = TcpStream::connect(("127.0.0.1", address.port)).unwrap();
    let mut client = Client { reader: BufReader::new(stream.try_clone().unwrap()), stream };
    client.line(r#"{"token":"guessed"}"#);
    assert!(matches!(client.next(), Some(ServerMsg::Error { message, .. }) if message.contains("token")));
    assert_eq!(client.next(), None, "and closed");

    let mut client = server.connect();
    client.send(&ClientMsg::List { id: "l".into() });
    assert!(matches!(client.next(), Some(ServerMsg::Error { message, .. }) if message.contains("hello")));
    assert_eq!(client.next(), None);

    let mut client = server.connect();
    client.send(&ClientMsg::Hello { version: VERSION + 1, client: "future".into() });
    assert!(
        matches!(client.next(), Some(ServerMsg::Error { message, .. }) if message.contains("update the older one"))
    );
}

#[test]
fn a_session_opens_runs_and_streams_to_who_follows_it() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let mut client = Client::hello(&server);
    let session = client.open(server.folder());

    client.send(&ClientMsg::Attach { id: "a".into(), session });
    let ServerMsg::Snapshot { session: snapshot, pending, .. } =
        client.until(|m| matches!(m, ServerMsg::Snapshot { .. }))
    else {
        unreachable!()
    };
    assert!(snapshot.messages.is_empty() && pending.is_empty());

    client.prompt(session, "Explain the retry policy");
    let events = client.events_to_end(session);
    assert!(matches!(events.first(), Some(WireEvent::Started { .. })));
    assert!(matches!(events.last(), Some(WireEvent::Completed { .. })), "{events:?}");
    assert!(events.iter().any(|e| matches!(e, WireEvent::TextDelta { .. })));

    // Another client, attaching now, gets the whole conversation, finished.
    let mut other = Client::hello(&server);
    other.send(&ClientMsg::List { id: "l".into() });
    let ServerMsg::Sessions { sessions, .. } = other.until(|m| matches!(m, ServerMsg::Sessions { id: Some(_), .. }))
    else {
        unreachable!()
    };
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].title, "Explain the retry policy");
    assert_eq!(sessions[0].status, WireStatus::Completed);
    other.send(&ClientMsg::Attach { id: "a".into(), session });
    let ServerMsg::Snapshot { session: snapshot, .. } = other.until(|m| matches!(m, ServerMsg::Snapshot { .. })) else {
        unreachable!()
    };
    let session = snapshot.into_session();
    assert_eq!(session.messages.len(), 2, "the question and the reply");
    assert!(!session.messages[1].content.is_empty());
    // And the history holds it, for the next start.
    assert!(server.store.sessions().iter().any(|s| s.title == "Explain the retry policy"));
}

#[test]
fn a_command_asks_first_and_a_denial_runs_nothing() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let mut client = Client::hello(&server);
    let session = client.open(server.folder());
    client.send(&ClientMsg::Attach { id: "a".into(), session });
    client.prompt(session, "run: echo hello");
    let ServerMsg::Event { event: WireEvent::ApprovalRequested { run, call, what, .. }, .. } =
        client.until(|m| matches!(m, ServerMsg::Event { event: WireEvent::ApprovalRequested { .. }, .. }))
    else {
        unreachable!()
    };
    assert!(what.contains("echo hello"), "{what}");

    // A client attaching meanwhile sees what waits, and the list says so.
    let mut other = Client::hello(&server);
    other.send(&ClientMsg::List { id: "l".into() });
    let ServerMsg::Sessions { sessions, .. } = other.until(|m| matches!(m, ServerMsg::Sessions { id: Some(_), .. }))
    else {
        unreachable!()
    };
    assert!(sessions[0].waiting);
    other.send(&ClientMsg::Attach { id: "a".into(), session });
    let ServerMsg::Snapshot { pending, session: snapshot, .. } =
        other.until(|m| matches!(m, ServerMsg::Snapshot { .. }))
    else {
        unreachable!()
    };
    assert!(matches!(pending.as_slice(), [WireEvent::ApprovalRequested { .. }]));
    assert_eq!(snapshot.active_run, Some(run));

    other.send(&ClientMsg::Approve { session, run, call, decision: Decision::Deny });
    let events = client.events_to_end(session);
    assert!(
        events.iter().any(|e| matches!(e, WireEvent::ToolCallFinished { result, .. } if result.is_error)),
        "denied: {events:?}"
    );
    other.send(&ClientMsg::Attach { id: "b".into(), session });
    let ServerMsg::Snapshot { pending, .. } =
        other.until(|m| matches!(m, ServerMsg::Snapshot { id, .. } if id.as_deref() == Some("b")))
    else {
        unreachable!()
    };
    assert!(pending.is_empty(), "nothing waits once the run ended");
}

#[test]
fn a_new_server_starts_from_the_saved_sessions() {
    let store = Arc::new(MemoryStore::new());
    let first = Server::start(store.clone());
    let mut client = Client::hello(&first);
    let session = client.open(first.folder());
    client.send(&ClientMsg::Attach { id: "a".into(), session });
    client.prompt(session, "Remember this");
    client.events_to_end(session);

    let saved = Arc::new(MemoryStore::with_sessions(store.sessions()));
    let second = Server::start(saved);
    let mut client = Client::hello(&second);
    client.send(&ClientMsg::List { id: "l".into() });
    let ServerMsg::Sessions { sessions, .. } = client.until(|m| matches!(m, ServerMsg::Sessions { id: Some(_), .. }))
    else {
        unreachable!()
    };
    assert!(sessions.iter().any(|s| s.session == session && s.title == "Remember this"), "{sessions:?}");
}

#[test]
fn a_folder_that_isnt_there_says_so() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let mut client = Client::hello(&server);
    client.send(&ClientMsg::Open { id: "o".into(), folder: "/no/such/folder/here".into(), title: None });
    let ServerMsg::Error { id, message } = client.until(|m| matches!(m, ServerMsg::Error { .. })) else {
        unreachable!()
    };
    assert_eq!(id.as_deref(), Some("o"));
    assert!(message.contains("isn't a folder on"), "{message}");
}

#[test]
fn a_proposed_change_waits_until_written_or_discarded() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let mut client = Client::hello(&server);
    let session = client.open(server.folder());
    client.send(&ClientMsg::Attach { id: "a".into(), session });
    client.prompt(session, "edit: notes.md");
    let events = client.events_to_end(session);
    let Some(WireEvent::ChangeProposed { change, .. }) =
        events.iter().find(|e| matches!(e, WireEvent::ChangeProposed { .. })).cloned()
    else {
        panic!("no change proposed: {events:?}")
    };
    assert_eq!((change.path.as_str(), change.after.as_str()), ("notes.md", "hello\n"));
    let notes = server.project.path().join("notes.md");
    assert!(!notes.exists(), "proposed, not written");

    // It outlives its run: a client attaching now is shown it.
    client.send(&ClientMsg::Attach { id: "b".into(), session });
    let ServerMsg::Snapshot { pending, .. } =
        client.until(|m| matches!(m, ServerMsg::Snapshot { id, .. } if id.as_deref() == Some("b")))
    else {
        unreachable!()
    };
    assert!(matches!(pending.as_slice(), [WireEvent::ChangeProposed { .. }]));

    // Written as accepted, and settled.
    let write = |id: &str| ClientMsg::Write {
        id: id.into(),
        session,
        path: "notes.md".into(),
        expected: None,
        content: "hello\n".into(),
    };
    client.send(&write("w"));
    assert!(matches!(
        client.until(|m| matches!(m, ServerMsg::Done { .. } | ServerMsg::Error { .. })),
        ServerMsg::Done { .. }
    ));
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "hello\n");
    // Again, the file is no longer as it was proposed: nothing is overwritten.
    client.send(&write("w2"));
    assert!(matches!(
        client.until(|m| matches!(m, ServerMsg::Done { .. } | ServerMsg::Error { .. })),
        ServerMsg::Error { .. }
    ));
    client.send(&ClientMsg::Attach { id: "c".into(), session });
    let ServerMsg::Snapshot { pending, .. } =
        client.until(|m| matches!(m, ServerMsg::Snapshot { id, .. } if id.as_deref() == Some("c")))
    else {
        unreachable!()
    };
    assert!(pending.is_empty());

    // Another proposal, discarded: never written, no longer pending.
    client.prompt(session, "edit: other.md");
    client.events_to_end(session);
    client.send(&ClientMsg::Discard { session, path: "other.md".into() });
    client.send(&ClientMsg::Attach { id: "d".into(), session });
    let ServerMsg::Snapshot { pending, .. } =
        client.until(|m| matches!(m, ServerMsg::Snapshot { id, .. } if id.as_deref() == Some("d")))
    else {
        unreachable!()
    };
    assert!(pending.is_empty());
    assert!(!server.project.path().join("other.md").exists());
}

#[test]
fn in_yolo_a_command_runs_and_a_change_is_written_without_asking() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let mut client = Client::hello(&server);
    let session = client.open(server.folder());
    client.send(&ClientMsg::SetYolo { session, on: true });
    client.send(&ClientMsg::Attach { id: "a".into(), session });
    client.prompt(session, "edit: notes.md");
    client.events_to_end(session);
    // Written by the time the run ended: the proposal came before its end.
    assert_eq!(std::fs::read_to_string(server.project.path().join("notes.md")).unwrap(), "hello\n");

    client.prompt(session, "run: echo hello");
    let events = client.events_to_end(session);
    assert!(
        events.iter().any(|e| matches!(e, WireEvent::ToolCallFinished { result, .. } if !result.is_error)),
        "{events:?}"
    );
}

#[test]
fn the_providers_say_their_kind_and_list_their_models() {
    let server = Server::start(Arc::new(MemoryStore::new()));
    let mut client = Client::hello(&server);
    client.send(&ClientMsg::Providers { id: "p".into() });
    let ServerMsg::Providers { providers, .. } = client.until(|m| matches!(m, ServerMsg::Providers { .. })) else {
        unreachable!()
    };
    let mock = providers.iter().find(|p| p.id == MOCK_PROVIDER).expect("the simulated agent");
    assert_eq!(mock.kind, Kind::Simulated);

    client.send(&ClientMsg::Models { id: "m".into(), provider: MOCK_PROVIDER.into() });
    let answer = client.until(|m| matches!(m, ServerMsg::Models { .. } | ServerMsg::Error { .. }));
    let ServerMsg::Models { id, provider, models } = answer else { panic!("{answer:?}") };
    assert_eq!((id.as_str(), provider.as_str()), ("m", MOCK_PROVIDER));
    assert_eq!(models.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), [krampsta_agent::MOCK_MODEL]);

    client.send(&ClientMsg::Models { id: "n".into(), provider: "nope".into() });
    let answer = client.until(|m| matches!(m, ServerMsg::Models { .. } | ServerMsg::Error { .. }));
    assert!(matches!(&answer, ServerMsg::Error { id: Some(id), message } if id == "n" && message.contains("nope")));
}
