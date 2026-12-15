//! Krampsta's agent layer.
//!
//! - [`AgentEngine`] is the contract every engine implements (today [`MockAgent`]; later
//!   OpenAI, Anthropic, Google, local models). An engine is an async function from a
//!   [`RunRequest`] to a stream of [`AgentEvent`](krampsta_core::AgentEvent)s, sent through its
//!   [`RunContext`], which also carries the run's cancellation token.
//! - [`AgentHost`] owns the async runtime, starts and cancels runs, guarantees each run's
//!   `Started` / terminal events, and hands events to the UI through a channel plus a
//!   [`Notifier`] (Rune's `Waker` fits it), so the UI thread never blocks.
//! - [`SessionStore`] is where sessions outlive the window (`krampsta-store` writes them to
//!   disk); like the host, it never blocks the UI thread.
//! - [`ToolServers`] is how the UI sees the MCP servers (`krampsta-mcp` connects them).
//!
//! This crate knows nothing about the UI framework.

pub mod ask;
mod browser;
mod catalog;
pub mod checks;
pub mod command;
pub mod commit;
pub mod compact;
mod engine;
mod hidden;
mod host;
pub mod limits;
mod machines;
mod mock;
pub mod plan;
mod projects;
pub mod replay;
mod servers;
pub mod skill_docs;
mod skills;
mod store;
mod terminal;
pub mod title;
mod tools;

pub use browser::{
    BrowserAction, BrowserFrame, BrowserInput, BrowserKey, BrowserState, BrowserView, FixedBrowser, PointerPhase,
};
pub use catalog::{
    Account, DeviceCode, EngineCatalog, KeySource, LoginPrompt, MOCK_MODEL, MOCK_PROVIDER, MockCatalog, Provider,
    ProviderKind, Selection,
};
pub use engine::AgentEngine;
pub use engine::AgentError;
pub use engine::BoxFuture;
pub use engine::RunContext;
pub use engine::RunRequest;
pub use engine::{Effort, EffortLevel};
pub use host::AgentHost;
pub use host::Notifier;
pub use host::{
    AccountEvent, DocAnswer, FileList, GitAnswer, GitAsk, GitDone, LimitsAnswer, ModelList, ModulesAnswer,
    RepoDiffList, Restored, SkillAnswer, TitleAnswer, Written,
};
pub use machines::{
    FixedMachines, MachineAnswer, MachineSaid, MachineState, MachineStatus, Machines, REMOTE_IDS, RemoteAct,
    RemoteFolder, RemoteModel, RemoteSession, RemoteUpdate, RemoteWhat, is_remote,
};
pub use mock::MockAgent;
pub use mock::MockConfig;
pub use projects::{OpenedProject, ProjectOpened, ProjectOpener, project_name};
pub use servers::{FixedServers, NewServer, ServerKind, ServerState, ServerStatus, ToolServers};
pub use skills::{FetchedSkill, SkillFile, SkillStep};
pub use store::{History, MemoryStore, SessionStore};
pub use terminal::{
    FixedTerminals, TermColor, TermKey, TermPoint, TermRun, TermScreen, TermSelect, TerminalId, Terminals,
};
pub use tokio_util::sync::CancellationToken;
pub use tools::{
    Access, Approval, Branch, Call, Commit, CommitLog, CommitRef, Decision, FileVersions, GitAction, ModuleGraph,
    ProjectFiles, RefKind, RepoChange, RepoDiff, SkillRef, ToolOutput, ToolSpec, Toolbox, Watch,
};
