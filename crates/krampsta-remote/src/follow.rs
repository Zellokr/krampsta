//! The sessions of other machines that Krampsta follows (`machines.rs` keeps the machines): the
//! ids they have here, what is asked of them and what comes back.
//!
//! Ids: each session followed gets one from [`REMOTE_IDS`] up, kept while Krampsta runs. Runs
//! keep their machine's number, moved into a range of that machine's own ([`Runs`]), so the
//! runs of two machines (each counting from 1) never meet each other's nor this machine's.

use std::collections::HashMap;

use krampsta_agent::ask::Reply;
use krampsta_agent::{Decision as AgentDecision, REMOTE_IDS, RemoteAct, RemoteUpdate, RemoteWhat};
use krampsta_core::{RunId, SessionId};

use crate::{ClientMsg, Decision, Selection, ServerMsg};

/// How many bits of a machine's run number are kept: past 2⁴⁰ runs in one launch of its
/// server, two of them would share an id here.
const RUN_BITS: u32 = 40;

/// The ids here of one machine's runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Runs {
    base: u64,
}

impl Runs {
    /// The runs of the machine added `slot`-th (from 0).
    pub(crate) fn of(slot: u64) -> Self {
        Runs { base: REMOTE_IDS + ((slot + 1) << RUN_BITS) }
    }

    pub(crate) fn here(self, run: u64) -> RunId {
        RunId(self.base + (run & ((1 << RUN_BITS) - 1)))
    }

    pub(crate) fn there(self, run: RunId) -> u64 {
        run.0.wrapping_sub(self.base)
    }
}

/// A session followed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Followed {
    pub(crate) here: SessionId,
    pub(crate) address: String,
    pub(crate) there: u64,
}

/// What an answer with an `id` answers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Attach,
    Prompt,
    Steer,
    Write(String),
}

/// Every session followed, and the questions waiting for their answer.
#[derive(Default)]
pub(crate) struct Following {
    sessions: Vec<Followed>,
    asked: HashMap<String, (SessionId, Asked)>,
    count: u64,
    /// What came, for the window to take.
    pub(crate) updates: Vec<RemoteUpdate>,
}

impl Following {
    /// The id here of the session `there` of `address`, following it if it wasn't. True if new.
    pub(crate) fn follow(&mut self, address: &str, there: u64) -> (SessionId, bool) {
        if let Some(f) = self.sessions.iter().find(|f| f.address == address && f.there == there) {
            return (f.here, false);
        }
        self.count += 1;
        let here = SessionId(REMOTE_IDS + self.count);
        self.sessions.push(Followed { here, address: address.to_owned(), there });
        (here, true)
    }

    pub(crate) fn unfollow(&mut self, here: SessionId) -> Option<Followed> {
        let at = self.sessions.iter().position(|f| f.here == here)?;
        self.asked.retain(|_, (s, _)| *s != here);
        Some(self.sessions.remove(at))
    }

    pub(crate) fn get(&self, here: SessionId) -> Option<&Followed> {
        self.sessions.iter().find(|f| f.here == here)
    }

    fn here_of(&self, address: &str, there: u64) -> Option<SessionId> {
        self.sessions.iter().find(|f| f.address == address && f.there == there).map(|f| f.here)
    }

    /// The sessions followed on `address`.
    pub(crate) fn on(&self, address: &str) -> Vec<Followed> {
        self.sessions.iter().filter(|f| f.address == address).cloned().collect()
    }

    fn ask(&mut self, here: SessionId, asked: Asked) -> String {
        self.count += 1;
        let id = format!("f{}", self.count);
        self.asked.insert(id.clone(), (here, asked));
        id
    }

    /// The message that attaches `f`.
    pub(crate) fn attach(&mut self, f: &Followed) -> ClientMsg {
        ClientMsg::Attach { id: self.ask(f.here, Asked::Attach), session: f.there }
    }

    /// The message that asks `act` of `f`.
    pub(crate) fn act(&mut self, f: &Followed, runs: Runs, act: RemoteAct) -> ClientMsg {
        let session = f.there;
        match act {
            RemoteAct::Prompt { text, images, provider, model, effort, command } => ClientMsg::Prompt {
                id: self.ask(f.here, Asked::Prompt),
                session,
                text,
                images: images.iter().map(|i| i.to_string()).collect(),
                selection: Selection { provider, model, effort },
                command,
            },
            RemoteAct::Steer(text) => ClientMsg::Steer { id: self.ask(f.here, Asked::Steer), session, text },
            RemoteAct::Cancel => ClientMsg::Cancel { session },
            RemoteAct::Approve { run, call, decision } => {
                let decision = match decision {
                    AgentDecision::Deny => Decision::Deny,
                    // Yolo there is the server's: from here, it is a yes to this one.
                    AgentDecision::Once | AgentDecision::Yolo => Decision::Once,
                    AgentDecision::Always => Decision::Always,
                };
                ClientMsg::Approve { session, run: runs.there(run), call: call.0, decision }
            }
            RemoteAct::Reply { run, call, reply } => ClientMsg::Reply {
                session,
                run: runs.there(run),
                call: call.0,
                answer: match reply {
                    Reply::Answer(text) => Some(text),
                    Reply::Skipped => None,
                },
            },
            RemoteAct::Write { path, expected, content } => {
                ClientMsg::Write { id: self.ask(f.here, Asked::Write(path.clone())), session, path, expected, content }
            }
            RemoteAct::Discard { path } => ClientMsg::Discard { session, path },
            RemoteAct::SetYolo(on) => ClientMsg::SetYolo { session, on },
        }
    }

    /// Takes in what `address` (its runs numbered by `runs`) said. False: it isn't about a
    /// session followed.
    pub(crate) fn heard(&mut self, address: &str, runs: Runs, message: ServerMsg) -> bool {
        let (session, what) = match message {
            ServerMsg::Snapshot { id, session, pending } => {
                if let Some(id) = id {
                    self.asked.remove(&id);
                }
                let Some(here) = self.here_of(address, session.id) else { return false };
                let id = |run| runs.here(run);
                let pending = pending.into_iter().map(|e| e.into_event(&id)).collect();
                let session = Box::new(session.into_session_as(here, &id));
                (here, RemoteWhat::Snapshot { session, pending })
            }
            ServerMsg::Event { session, event } => {
                let Some(here) = self.here_of(address, session) else { return false };
                (here, RemoteWhat::Event(event.into_event(&|run| runs.here(run))))
            }
            ServerMsg::Started { id, .. } => return self.asked.remove(&id).is_some(),
            ServerMsg::Done { id } => match self.asked.remove(&id) {
                Some((here, Asked::Write(path))) => (here, RemoteWhat::Written { path }),
                Some(_) => return true,
                None => return false,
            },
            ServerMsg::Error { id: Some(id), message } => match self.asked.remove(&id) {
                Some((here, Asked::Write(path))) => (here, RemoteWhat::NotWritten { path, why: message }),
                Some((here, _)) => (here, RemoteWhat::Problem(message)),
                None => return false,
            },
            _ => return false,
        };
        self.updates.push(RemoteUpdate { session, what });
        true
    }

    /// `address` dropped: what was asked there won't be answered, and its sessions say so.
    pub(crate) fn lost(&mut self, address: &str, why: &str) {
        let gone: Vec<SessionId> = self.on(address).iter().map(|f| f.here).collect();
        for (_, (here, asked)) in self.asked.extract_if(|_, (s, _)| gone.contains(s)) {
            if let Asked::Write(path) = asked {
                let why = format!("{address} disconnected before it was written");
                self.updates.push(RemoteUpdate { session: here, what: RemoteWhat::NotWritten { path, why } });
            }
        }
        for here in gone {
            let problem = format!("{address} disconnected ({why}); reconnecting");
            self.updates.push(RemoteUpdate { session: here, what: RemoteWhat::Problem(problem) });
        }
    }
}

#[cfg(test)]
mod tests {
    use krampsta_agent::REMOTE_IDS;
    use krampsta_core::{AgentEvent, ToolCallId};

    use super::*;
    use crate::{WireEvent, WireSession};

    #[test]
    fn runs_of_two_machines_never_meet_and_go_back_as_they_came() {
        let (a, b) = (Runs::of(0), Runs::of(1));
        assert_ne!(a.here(1), b.here(1));
        assert!(a.here(1).0 > REMOTE_IDS);
        assert_eq!(a.there(a.here(7)), 7);
    }

    #[test]
    fn a_session_followed_keeps_its_id_and_its_answers_find_it() {
        let mut following = Following::default();
        let (here, new) = following.follow("box", 42);
        assert!(new);
        assert_eq!(following.follow("box", 42), (here, false));
        assert_ne!(following.follow("other", 42).0, here);
        let f = following.get(here).unwrap().clone();
        let runs = Runs::of(0);

        let ClientMsg::Write { id, .. } =
            following.act(&f, runs, RemoteAct::Write { path: "a.txt".into(), expected: None, content: "x".into() })
        else {
            panic!("a write")
        };
        assert!(following.heard("box", runs, ServerMsg::Done { id }));
        let ClientMsg::Approve { run, decision, .. } = following.act(
            &f,
            runs,
            RemoteAct::Approve { run: runs.here(5), call: ToolCallId("c".into()), decision: AgentDecision::Yolo },
        ) else {
            panic!("an approval")
        };
        assert_eq!((run, decision), (5, Decision::Once));

        let event = ServerMsg::Event { session: 42, event: WireEvent::Started { run: 5 } };
        assert!(following.heard("box", runs, event));
        assert!(!following.heard("box", runs, ServerMsg::Event { session: 9, event: WireEvent::Started { run: 5 } }));
        let mut session = krampsta_core::Session::new(SessionId(42));
        session.title = "There".into();
        let snapshot = ServerMsg::Snapshot { id: None, session: WireSession::from_session(&session), pending: vec![] };
        assert!(following.heard("box", runs, snapshot));
        following.lost("box", "eof");

        let whats: Vec<_> = following.updates.drain(..).map(|u| (u.session, u.what)).collect();
        assert_eq!(whats[0], (here, RemoteWhat::Written { path: "a.txt".into() }));
        assert_eq!(whats[1], (here, RemoteWhat::Event(AgentEvent::Started { run: runs.here(5) })));
        let RemoteWhat::Snapshot { session, .. } = &whats[2].1 else { panic!("{:?}", whats[2]) };
        assert_eq!((session.id, session.title.as_str()), (here, "There"));
        assert!(matches!(&whats[3].1, RemoteWhat::Problem(p) if p.contains("disconnected")));
    }
}
