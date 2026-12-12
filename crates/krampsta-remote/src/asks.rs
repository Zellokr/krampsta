//! What is asked of a machine itself, not of a session followed there (`follow.rs`): the folders
//! of one, and a new session in one. Every question is answered once: by the machine, or by its
//! connection ending.

use std::collections::HashMap;

use krampsta_agent::{MachineAnswer, MachineSaid, RemoteFolder};

use crate::{ClientMsg, ServerMsg};

enum Asked {
    /// The folders in this path.
    Folders(String),
    /// A session in this folder.
    Open(String),
}

impl Asked {
    fn failed(self, why: String) -> MachineSaid {
        match self {
            Asked::Folders(path) => MachineSaid::Folders { path, listed: Err(why) },
            Asked::Open(folder) => MachineSaid::Opened { folder, session: Err(why) },
        }
    }
}

/// The questions waiting, by the `id` they went with, and the answers for the window to take.
#[derive(Default)]
pub(crate) struct Asks {
    waiting: HashMap<String, (String, Asked)>,
    count: u64,
    pub(crate) answers: Vec<MachineAnswer>,
}

impl Asks {
    fn ask(&mut self, address: &str, asked: Asked) -> String {
        self.count += 1;
        let id = format!("a{}", self.count);
        self.waiting.insert(id.clone(), (address.to_owned(), asked));
        id
    }

    /// The message that asks `address` for the folders in `path`, and its id.
    pub(crate) fn folders(&mut self, address: &str, path: &str) -> (String, ClientMsg) {
        let id = self.ask(address, Asked::Folders(path.to_owned()));
        (id.clone(), ClientMsg::Folders { id, path: path.to_owned() })
    }

    /// The message that asks `address` for a session in `folder`, and its id.
    pub(crate) fn open(&mut self, address: &str, folder: &str) -> (String, ClientMsg) {
        let id = self.ask(address, Asked::Open(folder.to_owned()));
        (id.clone(), ClientMsg::Open { id, folder: folder.to_owned(), title: None })
    }

    /// Question `id` couldn't be sent: nothing will answer it.
    pub(crate) fn unsent(&mut self, id: &str) {
        self.waiting.remove(id);
    }

    /// Takes in `message` if it answers a question here; else gives it back.
    pub(crate) fn heard(&mut self, message: ServerMsg) -> Option<ServerMsg> {
        let id = match &message {
            ServerMsg::Folders { id, .. } | ServerMsg::Opened { id, .. } | ServerMsg::Error { id: Some(id), .. } => id,
            _ => return Some(message),
        };
        let Some((address, asked)) = self.waiting.remove(id) else { return Some(message) };
        let what = match (asked, message) {
            (Asked::Folders(asked), ServerMsg::Folders { path, parent, folders, more, .. }) => {
                let folders = folders.into_iter().map(|f| (f.name, f.path)).collect();
                MachineSaid::Folders { path: asked, listed: Ok(RemoteFolder { path, parent, folders, more }) }
            }
            (Asked::Open(folder), ServerMsg::Opened { session, .. }) => {
                MachineSaid::Opened { folder, session: Ok(session) }
            }
            (asked, ServerMsg::Error { message, .. }) => asked.failed(message),
            (asked, _) => asked.failed("its server answered something else".into()),
        };
        self.answers.push(MachineAnswer { address, what });
        None
    }

    /// `address` dropped: what was asked there fails.
    pub(crate) fn lost(&mut self, address: &str, why: &str) {
        for (_, (address, asked)) in self.waiting.extract_if(|_, (a, _)| a == address) {
            let what = asked.failed(format!("{address} disconnected before it answered ({why})"));
            self.answers.push(MachineAnswer { address, what });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_question_is_answered_once_by_its_machine_or_its_loss() {
        let mut asks = Asks::default();
        let (folders, _) = asks.folders("box", "~");
        let (open, _) = asks.open("box", "/srv/app");
        let (elsewhere, _) = asks.open("other", "/srv/app");

        let other = ServerMsg::Done { id: folders.clone() };
        assert_eq!(asks.heard(other.clone()), Some(other), "not an answer to these");
        let listed = ServerMsg::Folders {
            id: folders.clone(),
            path: "/home/ana".into(),
            parent: None,
            folders: vec![],
            more: 0,
        };
        assert_eq!(asks.heard(listed.clone()), None);
        assert_eq!(asks.heard(listed.clone()), Some(listed), "answered already");
        asks.lost("box", "timed out");
        let answers = std::mem::take(&mut asks.answers);
        assert!(
            matches!(&answers[0].what, MachineSaid::Folders { path, listed: Ok(f) } if path == "~" && f.path == "/home/ana")
        );
        assert!(matches!(&answers[1].what, MachineSaid::Opened { session: Err(why), .. } if why.contains("timed out")));
        assert_eq!(answers.len(), 2);

        asks.unsent(&open);
        assert_eq!(asks.heard(ServerMsg::Opened { id: elsewhere, session: 7 }), None);
        assert!(
            matches!(&asks.answers[0], MachineAnswer { address, what: MachineSaid::Opened { session: Ok(7), .. } } if address == "other")
        );
    }
}
