//! Committing from the "Git" view: a message box over the diff, a button that has the agent
//! (the engine picked in the composer) write the message from the diff, and "Commit", which
//! commits everything that differs in the project folder. Both go through the tools and the
//! host, off the UI thread (`AgentHost::propose_commit_message`, `GitAsk::Commit`), and land
//! with the other Git answers (`branches.rs`). Each workspace keeps its own message (`RepoView`).

use krampsta_agent::{CancellationToken, GitAsk, GitDone};
use rune::TextEdit;

use crate::state::KrampstaApp;

/// A workspace's commit box.
#[derive(Default)]
pub struct CommitForm {
    pub message: TextEdit,
    /// The message the agent is writing: the request's number and how to stop it.
    pub(crate) writing: Option<(u64, CancellationToken)>,
    /// Where and with which model it is being written, to count its tokens there.
    pub(crate) writing_for: Option<(Option<std::path::PathBuf>, String, Option<String>)>,
    /// The commit Git is making, by its request's number.
    pub(crate) committing: Option<u64>,
    /// The last commit made here, as Git names it (short hash and subject), until the next edit.
    pub done: Option<String>,
}

impl CommitForm {
    pub fn is_writing(&self) -> bool {
        self.writing.is_some()
    }

    pub fn is_committing(&self) -> bool {
        self.committing.is_some()
    }
}

impl KrampstaApp {
    /// The commit message, for its box to edit.
    pub fn commit_message(&mut self) -> &mut TextEdit {
        self.repo.commit.done = None;
        &mut self.repo.commit.message
    }

    /// Has the agent write the commit message from the diff, or stops it if it is writing.
    pub fn write_commit_message(&mut self) {
        if let Some((_, cancel)) = self.repo.commit.writing.take() {
            cancel.cancel();
            return;
        }
        let ask = self.next_ask();
        let cancel = CancellationToken::new();
        self.repo.commit.writing = Some((ask, cancel.clone()));
        let root = self.project.as_ref().map(|p| p.root.clone());
        let billed = self.engine.selection.clone();
        self.repo.commit.writing_for = Some((root, billed.provider, billed.model));
        self.repo.commit.done = None;
        if let Err(e) = self.agent.propose_commit_message(self.tools.clone(), ask, cancel) {
            self.repo.commit.writing = None;
            self.notice = Some(e.to_string());
        }
    }

    /// Commits everything that differs in the workspace on screen with the message typed,
    /// unless an agent is still changing its files.
    pub fn commit_changes(&mut self) {
        let message = self.repo.commit.message.text.trim().to_owned();
        if message.is_empty() || self.repo.commit.committing.is_some() {
            return;
        }
        if let Some(root) = self.project.as_ref().map(|p| p.root.clone())
            && self.sessions.iter().any(|s| s.project.as_deref() == Some(root.as_path()) && s.status.is_running())
        {
            let name = krampsta_agent::project_name(&root);
            self.notice = Some(format!("Wait for the agent working in {name} to finish before committing."));
            return;
        }
        let ask = self.next_ask();
        self.repo.commit.committing = Some(ask);
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::Commit(message)) {
            self.repo.commit.committing = None;
            self.notice = Some(e.to_string());
        }
    }

    /// `land_git`: whether the commit box that asked is on screen, or None for another request.
    pub(crate) fn land_commit(&mut self, ask: u64, result: &Result<GitDone, String>) -> Option<bool> {
        let target = self.git_target(|r| {
            r.commit.committing == Some(ask) || r.commit.writing.as_ref().is_some_and(|(asked, _)| *asked == ask)
        })?;
        let shown = target.shown;
        let commit = &mut target.repo.commit;
        if commit.committing == Some(ask) {
            commit.committing = None;
            match result {
                Ok(GitDone::Committed(made)) => {
                    commit.message = TextEdit::new("");
                    commit.done = Some(made.clone());
                    if shown {
                        self.notice = None;
                        // The diff empties and the branch moves on: read both again.
                        self.disk_changed();
                        self.refresh_branches();
                    }
                }
                Ok(_) => {}
                Err(why) => *target.notice = Some(why.clone()),
            }
            return Some(shown);
        }
        commit.writing = None;
        let spent = commit.writing_for.take();
        match result {
            Ok(GitDone::Message(message, usage)) => {
                let focused = commit.message.focused;
                commit.message = TextEdit::new(message.as_str());
                commit.message.set_caret(message.len());
                commit.message.focused = focused;
                if shown {
                    self.notice = None;
                }
                // No session counts these tokens: they go to the usage lists apart.
                if let Some((root, provider, model)) = spent {
                    self.count_side_usage(root, provider, model, *usage);
                }
            }
            Ok(_) => {}
            // Stopped on purpose: nothing to say.
            Err(why) if why.contains("cancelled") => {}
            Err(why) => *target.notice = Some(format!("The commit message couldn't be written: {why}")),
        }
        Some(shown)
    }
}

/// The `commit` scene: `git`, with a message the agent wrote in the box.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::git::scene(s);
    s.repo.commit.message = TextEdit::new(
        "Add jitter to the retry backoff\n\nSpread retries over time so clients that failed together\ndon't all come back at once.",
    );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{GitAnswer, MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    #[test]
    fn a_written_message_fills_the_box_and_a_stopped_one_says_nothing() {
        let mut app = app();
        app.write_commit_message();
        let (ask, _) = app.repo.commit.writing.clone().unwrap();
        app.land_git(vec![GitAnswer { ask, result: Ok(GitDone::Message("Add jitter".into(), Default::default())) }]);
        assert_eq!(app.repo.commit.message.text, "Add jitter");
        assert!(!app.repo.commit.is_writing());

        app.write_commit_message();
        let (ask, cancel) = app.repo.commit.writing.clone().unwrap();
        app.write_commit_message();
        assert!(cancel.is_cancelled() && !app.repo.commit.is_writing(), "pressed again, it stops");
        app.land_git(vec![GitAnswer { ask, result: Err("the run was cancelled".into()) }]);
        assert_eq!(app.notice, None);
        assert_eq!(app.repo.commit.message.text, "Add jitter", "a stopped request changes nothing");
    }

    #[test]
    fn a_commit_clears_the_box_and_a_refused_one_keeps_it() {
        let mut app = app();
        app.commit_changes();
        assert!(!app.repo.commit.is_committing(), "no message, no commit");

        app.commit_message().text = "Add jitter".into();
        app.commit_changes();
        let ask = app.repo.commit.committing.unwrap();
        app.land_git(vec![GitAnswer { ask, result: Err("Please tell me who you are".into()) }]);
        assert_eq!(app.repo.commit.message.text, "Add jitter", "kept, to try again");
        assert_eq!(app.notice.as_deref(), Some("Please tell me who you are"));

        app.commit_changes();
        let ask = app.repo.commit.committing.unwrap();
        app.land_git(vec![GitAnswer { ask, result: Ok(GitDone::Committed("1a2b3c4 Add jitter".into())) }]);
        assert_eq!(app.repo.commit.message.text, "");
        assert_eq!(app.repo.commit.done.as_deref(), Some("1a2b3c4 Add jitter"));
        assert_eq!(app.notice, None);
    }
}
