//! The host's Git chores for the "Git" view: listing branches, checking one out and making a
//! worktree, through a project's tools, off the UI thread.

use std::path::PathBuf;
use std::sync::Arc;

use super::AgentHost;
use crate::{AgentError, Branch, Toolbox};

/// What to ask Git, through [`AgentHost::git`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitAsk {
    Branches,
    Switch(String),
    /// A worktree for this new branch.
    Worktree(String),
}

/// What Git answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitDone {
    Branches(Vec<Branch>),
    /// This branch is checked out now.
    Switched(String),
    /// The worktree's project folder.
    Worktree(PathBuf),
}

/// The answer to [`AgentHost::git`]: which request it answers, and how it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitAnswer {
    /// The number the caller gave the request (see [`crate::FileList::ask`]).
    pub ask: u64,
    pub result: Result<GitDone, String>,
}

impl AgentHost {
    /// Asks Git `what` through `tools`, off the UI thread; the answer, tagged `ask`, arrives
    /// through [`drain_git`](Self::drain_git).
    pub fn git(&mut self, tools: Option<Arc<dyn Toolbox>>, ask: u64, what: GitAsk) -> Result<(), AgentError> {
        let (tx, notify) = (self.git_tx.clone(), self.notify.clone());
        let Some(tools) = tools else {
            if tx.send(GitAnswer { ask, result: Err("no project folder is open".into()) }).is_ok() {
                notify();
            }
            return Ok(());
        };
        self.runtime()?.spawn(async move {
            let job = tokio::task::spawn_blocking(move || match what {
                GitAsk::Branches => tools.branches().map(GitDone::Branches),
                GitAsk::Switch(branch) => tools.switch_branch(&branch).map(|()| GitDone::Switched(branch)),
                GitAsk::Worktree(branch) => tools.add_worktree(&branch).map(GitDone::Worktree),
            });
            let result = job.await.unwrap_or_else(|e| Err(format!("Git stopped abnormally: {e}")));
            if tx.send(GitAnswer { ask, result }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Takes every answer to [`git`](Self::git), without blocking.
    pub fn drain_git(&mut self) -> Vec<GitAnswer> {
        self.git_rx.try_iter().collect()
    }
}
