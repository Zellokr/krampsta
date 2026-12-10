//! The host's Git chores for the "Git" view: listing branches, checking one out, making a
//! worktree, committing and reading the history, through a project's tools, off the UI thread.

use std::path::PathBuf;
use std::sync::Arc;

use super::AgentHost;
use crate::{AgentError, Branch, CancellationToken, CommitLog, FileVersions, GitAction, RepoDiff, Toolbox};

/// What to ask Git, through [`AgentHost::git`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitAsk {
    Branches,
    Switch(String),
    /// A worktree for this new branch.
    Worktree(String),
    /// Removing the worktree the project folder is in; `true`: its branch too, if merged.
    RemoveWorktree(bool),
    /// A commit of everything that differs in the project folder, with this message.
    Commit(String),
    /// The history: at most this many commits.
    History(usize),
    /// What this commit changed.
    Show(String),
    /// Doing this to the repository.
    Act(GitAction),
    /// Both versions of this file, to compare.
    Versions(String),
}

/// What Git answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitDone {
    Branches(Vec<Branch>),
    /// This branch is checked out now.
    Switched(String),
    /// The worktree's project folder.
    Worktree(PathBuf),
    /// The worktree is gone; a note when something stayed (its branch, unmerged).
    WorktreeRemoved(Option<String>),
    /// The new commit's short hash and subject.
    Committed(String),
    /// A commit message the engine proposed ([`AgentHost::propose_commit_message`]), and the
    /// tokens it took.
    Message(String, krampsta_core::Usage),
    History(CommitLog),
    /// What a commit (its hash) changed.
    Shown(String, RepoDiff),
    /// What an action did, in a line.
    Acted(String),
    /// A file's two versions (its path).
    Versions(String, FileVersions),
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
                GitAsk::RemoveWorktree(branch) => tools.remove_worktree(branch).map(GitDone::WorktreeRemoved),
                GitAsk::Commit(message) => tools.commit(&message).map(GitDone::Committed),
                GitAsk::History(limit) => tools.history(limit).map(GitDone::History),
                GitAsk::Show(hash) => tools.commit_diff(&hash).map(|diff| GitDone::Shown(hash, diff)),
                GitAsk::Act(action) => tools.git_action(&action).map(GitDone::Acted),
                GitAsk::Versions(path) => tools.file_versions(&path).map(|v| GitDone::Versions(path, v)),
            });
            let result = job.await.unwrap_or_else(|e| Err(format!("Git stopped abnormally: {e}")));
            if tx.send(GitAnswer { ask, result }).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    /// Asks the engine for a commit message for what differs in the project folder, off the UI
    /// thread (`commit.rs`); the answer, tagged `ask`, arrives through [`drain_git`](Self::drain_git).
    /// `cancel` stops the request.
    pub fn propose_commit_message(
        &mut self,
        tools: Option<Arc<dyn Toolbox>>,
        ask: u64,
        cancel: CancellationToken,
    ) -> Result<(), AgentError> {
        let (tx, notify) = (self.git_tx.clone(), self.notify.clone());
        let Some(tools) = tools else {
            if tx.send(GitAnswer { ask, result: Err("no project folder is open".into()) }).is_ok() {
                notify();
            }
            return Ok(());
        };
        let engine = self.engine.clone();
        let runtime = self.runtime()?;
        let handle = runtime.handle().clone();
        runtime.spawn(async move {
            let read = tokio::task::spawn_blocking(move || tools.commit_context()).await;
            let result = match read.unwrap_or_else(|e| Err(format!("Git stopped abnormally: {e}"))) {
                Ok(context) => crate::commit::propose(engine, &handle, context, cancel)
                    .await
                    .map(|(message, usage)| GitDone::Message(message, usage))
                    .map_err(|e| e.to_string()),
                Err(why) => Err(why),
            };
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
