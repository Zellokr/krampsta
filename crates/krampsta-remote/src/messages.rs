//! Every message of the protocol, named by `type`. A request that wants an answer carries an
//! `id` the client picks; the server's answer (or `error`) repeats it. What a session does on
//! its own (its events, the list changing) arrives without one, to every client attached.

use serde::{Deserialize, Serialize};

use crate::wire::{WireEvent, WireSession, WireStatus};

/// What the app sends a server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    /// The first message: the protocol version the client speaks, and what it is ("Krampsta
    /// 0.1.0"). The server answers with its own [`ServerMsg::Hello`], or `error` and closes.
    Hello { version: u32, client: String },
    /// The server's sessions ([`ServerMsg::Sessions`]). The list comes again on its own each
    /// time it changes.
    List { id: String },
    /// Starts a session in `folder`, a path on the server's machine (`~/code/app` works).
    /// Answered with [`ServerMsg::Opened`].
    Open {
        id: String,
        folder: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    /// The folders in `path`, a folder of the server's machine (`~` works), to choose one for a
    /// session. Answered with [`ServerMsg::Folders`], or `error` if it can't be read.
    Folders { id: String, path: String },
    /// Follows `session`: answered with [`ServerMsg::Snapshot`], then each of its events.
    Attach { id: String, session: u64 },
    /// Stops following `session`. Its agent goes on.
    Detach { session: u64 },
    /// The person's message: starts a run in `session` with the model `selection` names, or,
    /// with `command`, runs the text as a command in its folder (`!cargo test`). Answered with
    /// [`ServerMsg::Started`].
    Prompt {
        id: String,
        session: u64,
        text: String,
        /// Pictures attached, PNGs as base64.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        images: Vec<String>,
        selection: Selection,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        command: bool,
    },
    /// Writes to the run working in `session`, read before its next step. Answered with
    /// [`ServerMsg::Done`], or `error` when no run works (send it as a prompt then).
    Steer { id: String, session: u64, text: String },
    /// Asks the run working in `session` to stop: it ends with its `cancelled` event.
    Cancel { session: u64 },
    /// Decides on a call that asked ([`WireEvent::ApprovalRequested`]). The first answer from
    /// any client wins.
    Approve { session: u64, run: u64, call: String, decision: Decision },
    /// Answers a question the model asked ([`WireEvent::QuestionAsked`]); `None`: skipped.
    Reply {
        session: u64,
        run: u64,
        call: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        answer: Option<String>,
    },
    /// Writes a proposed change the person accepted (or part of one): `content` goes to `path`
    /// of the session's folder if it still holds `expected` (`None`: it must not exist).
    /// Answered with [`ServerMsg::Done`], or `error` saying why nothing was written.
    Write {
        id: String,
        session: u64,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expected: Option<String>,
        content: String,
    },
    /// Drops the change proposed to `path` without writing it (the person rejected it): it no
    /// longer comes in a snapshot's `pending`.
    Discard { session: u64, path: String },
    /// Turns the session's yolo mode on or off.
    SetYolo { session: u64, on: bool },
    /// Ends `session`: its run stops and it leaves the list. Answered with [`ServerMsg::Done`].
    Close { id: String, session: u64 },
    /// The providers the server's machine can run ([`ServerMsg::Providers`]).
    Providers { id: String },
    /// The models `provider` offers on the server's machine ([`ServerMsg::Models`]), or `error`
    /// saying why they can't be listed (its server down, its key refused).
    Models { id: String, provider: String },
}

/// What a call that asked may be told. `yolo` never comes from a client: a session's yolo
/// mode is the server's to apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Deny,
    Once,
    Always,
}

impl From<Decision> for krampsta_agent::Decision {
    fn from(d: Decision) -> Self {
        match d {
            Decision::Deny => krampsta_agent::Decision::Deny,
            Decision::Once => krampsta_agent::Decision::Once,
            Decision::Always => krampsta_agent::Decision::Always,
        }
    }
}

/// The model a run uses: a provider of the server's machine, one of its models (`None`: the
/// provider's default) and how hard it thinks (`None`: the model's default).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub provider: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

/// What a server sends the app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    /// The answer to the client's hello: the protocol version, the server's build and the
    /// machine's name, as it calls itself.
    Hello {
        version: u32,
        server: String,
        machine: String,
    },
    /// Every session, newest first: the answer to `list` (with its `id`), and again on its own
    /// whenever one starts, ends, changes status or title.
    Sessions {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        sessions: Vec<SessionInfo>,
    },
    Opened {
        id: String,
        session: u64,
    },
    /// The folders in `path` (as that machine writes it, whole), by name, without the hidden
    /// ones. `parent` holds `path`, unless it is a root; `more` are left out of a long list.
    Folders {
        id: String,
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<String>,
        folders: Vec<Folder>,
        #[serde(default)]
        more: usize,
    },
    /// A session whole: for the client that attached (with its `id`), then its events; and, with
    /// no `id`, to every client attached when it takes a message (`prompt`), which no event says.
    Snapshot {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        session: WireSession,
        /// What still waits on the person: approvals asked and questions not answered, and the
        /// changes proposed and not yet written or rejected, as the events that asked.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pending: Vec<WireEvent>,
    },
    /// One step of a run in a session the client follows.
    Event {
        session: u64,
        event: WireEvent,
    },
    /// A prompt took: its run.
    Started {
        id: String,
        run: u64,
    },
    /// A request that needs no other answer was done.
    Done {
        id: String,
    },
    Providers {
        id: String,
        providers: Vec<Provider>,
    },
    /// `provider`'s models, in its order.
    Models {
        id: String,
        provider: String,
        models: Vec<Model>,
    },
    /// A request failed (`id` names it), or the connection can't go on (no `id`; the server
    /// closes it). `message` is for the person to read.
    Error {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        message: String,
    },
}

/// A folder of the server's machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub name: String,
    /// Whole, as that machine writes it: what `open` and `folders` take.
    pub path: String,
}

/// One session in the server's list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    pub session: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    pub status: WireStatus,
    /// Something waits on the person (an approval, a question).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// Its last line worth showing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// A provider of the server's machine, as its pickers show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    /// Why it can't run yet there ("needs OPENAI_API_KEY"); `None` when it can.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    #[serde(default)]
    pub reasoning_effort: bool,
    #[serde(default)]
    pub images: bool,
    /// How it is reached there: the pickers group by it.
    #[serde(default)]
    pub kind: Kind,
}

/// What kind of provider it is ([`krampsta_agent::ProviderKind`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A server on that machine (Ollama, LM Studio, llama.cpp).
    Local,
    /// An API reached with a key.
    #[default]
    Cloud,
    /// An account signed in there (GitHub Copilot, a ChatGPT plan).
    Account,
    /// The simulated agent.
    Simulated,
}

impl From<&krampsta_agent::Provider> for Provider {
    fn from(p: &krampsta_agent::Provider) -> Self {
        use krampsta_agent::ProviderKind;
        Provider {
            id: p.id.clone(),
            label: p.label.clone(),
            default_model: p.default_model.clone(),
            missing: p.missing.clone(),
            reasoning_effort: p.reasoning_effort,
            images: p.images,
            kind: match p.kind {
                ProviderKind::Local => Kind::Local,
                ProviderKind::Cloud => Kind::Cloud,
                ProviderKind::Account(_) => Kind::Account,
                ProviderKind::Simulated => Kind::Simulated,
            },
        }
    }
}

impl Provider {
    /// The provider as this machine's pickers take it. An account's user isn't sent: it shows
    /// as signed in (with no name) when it can run there.
    pub fn into_provider(self) -> krampsta_agent::Provider {
        use krampsta_agent::{Account, ProviderKind};
        let kind = match self.kind {
            Kind::Local => ProviderKind::Local,
            Kind::Cloud => ProviderKind::Cloud,
            Kind::Account if self.missing.is_none() => ProviderKind::Account(Account::SignedIn { user: String::new() }),
            Kind::Account => ProviderKind::Account(Account::SignedOut),
            Kind::Simulated => ProviderKind::Simulated,
        };
        krampsta_agent::Provider {
            id: self.id,
            label: self.label,
            default_model: self.default_model,
            missing: self.missing,
            kind,
            reasoning_effort: self.reasoning_effort,
            images: self.images,
            // Keys there are that machine's business.
            api_key: None,
        }
    }
}

/// A model a provider of the server's machine offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    /// The reasoning efforts it takes, when its provider takes one and said which.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub efforts: Vec<Level>,
}

/// A reasoning effort a model takes, with what it's for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    pub effort: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

impl From<&krampsta_agent::EffortLevel> for Level {
    fn from(l: &krampsta_agent::EffortLevel) -> Self {
        Level { effort: l.effort.as_str().to_owned(), description: l.description.clone() }
    }
}

impl Model {
    pub fn into_model(self) -> krampsta_agent::RemoteModel {
        let efforts = self
            .efforts
            .into_iter()
            .map(|l| krampsta_agent::EffortLevel {
                effort: krampsta_agent::Effort::new(&l.effort),
                description: l.description,
            })
            .collect();
        krampsta_agent::RemoteModel { name: self.name, efforts }
    }
}
