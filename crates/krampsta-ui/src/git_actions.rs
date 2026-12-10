//! What the "Git" view's history does to the repository: Fetch at once (it changes nothing here),
//! and Pull, Push, and Checkout, Cherry-pick and Revert of the commit opened after a confirmation
//! (`Confirm::Git`, drawn by `git_dialog`). One at a time, through the tools (`GitAsk::Act`), off the
//! UI thread; when it lands, its line shows over the history and everything Git shows reads again.

use krampsta_agent::{GitAction, GitAsk, GitDone};
use rune::El;
use rune_kit::{ButtonVariant, Kit};

use crate::menus::Confirm;
use crate::state::KrampstaApp;

/// A thing to do, with the commit it is about by its place in the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitStep {
    Fetch,
    Pull,
    Push,
    Checkout(usize),
    CherryPick(usize),
    Revert(usize),
}

impl KrampstaApp {
    /// Fetches at once; asks before anything else.
    pub fn ask_git(&mut self, step: GitStep) {
        if self.history.acting.is_some() {
            return;
        }
        match step {
            GitStep::Fetch => self.run_git(step),
            _ => self.confirm = Some(Confirm::Git(step)),
        }
    }

    /// Goes ahead with what the confirmation asked about.
    pub fn confirm_git(&mut self) {
        let Some(Confirm::Git(step)) = self.confirm else { return };
        self.confirm = None;
        self.run_git(step);
    }

    fn run_git(&mut self, step: GitStep) {
        let hash = |s: &Self, i: usize| s.history.log.commits.get(i).map(|c| c.hash.clone());
        let action = match step {
            GitStep::Fetch => Some(GitAction::Fetch),
            GitStep::Pull => Some(GitAction::Pull),
            GitStep::Push => Some(GitAction::Push),
            GitStep::Checkout(i) => hash(self, i).map(GitAction::Checkout),
            GitStep::CherryPick(i) => hash(self, i).map(GitAction::CherryPick),
            GitStep::Revert(i) => hash(self, i).map(GitAction::Revert),
        };
        let Some(action) = action else { return };
        let ask = self.next_ask();
        self.history.acting = Some((ask, step));
        self.history.said = None;
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::Act(action)) {
            self.history.acting = None;
            self.history.said = Some(Err(e.to_string()));
        }
    }

    /// Lands what an action did, if `ask` was one; true if it was. Everything Git shows reads
    /// again, since the branch, the files or the remotes may have moved.
    pub(crate) fn land_git_action(&mut self, ask: u64, result: &Result<GitDone, String>) -> bool {
        if self.history.acting.is_none_or(|(asked, _)| asked != ask) {
            return false;
        }
        self.history.acting = None;
        self.history.said = Some(match result {
            Ok(GitDone::Acted(said)) => Ok(said.clone()),
            Ok(_) => Ok(String::new()),
            Err(why) => Err(why.clone()),
        });
        self.disk_changed();
        self.refresh_branches();
        true
    }
}

/// What a step's confirmation says: its title, its text, and its button.
fn asking(s: &KrampstaApp, step: GitStep) -> (String, String, &'static str, ButtonVariant) {
    let subject =
        |i: usize| s.history.log.commits.get(i).map_or_else(String::new, |c| format!("{} “{}”", c.short(), c.subject));
    let branch = s.repo.branches.current().unwrap_or("the branch").to_owned();
    match step {
        GitStep::Fetch => (String::new(), String::new(), "Fetch", ButtonVariant::Contrast),
        GitStep::Pull => (
            format!("Pull into {branch}?"),
            format!(
                "Brings {branch} up to its upstream's latest commits. Only if that needs no merge: if both \
                 have moved on, nothing changes."
            ),
            "Pull",
            ButtonVariant::Contrast,
        ),
        GitStep::Push => (
            format!("Push {branch}?"),
            format!(
                "Sends {branch}'s commits to its remote, where others see them. A branch with no upstream \
                 gets one on origin."
            ),
            "Push",
            ButtonVariant::Contrast,
        ),
        GitStep::Checkout(i) => (
            "Check out this commit?".to_owned(),
            format!(
                "The folder will hold {} as it was, with no branch checked out (detached). Git refuses if \
                 changes that aren't committed would be lost.",
                subject(i)
            ),
            "Check out",
            ButtonVariant::Contrast,
        ),
        GitStep::CherryPick(i) => (
            format!("Cherry-pick onto {branch}?"),
            format!(
                "What {} changed is applied on top of {branch}, as a new commit. If it conflicts, it is \
                 undone and nothing changes.",
                subject(i)
            ),
            "Cherry-pick",
            ButtonVariant::Contrast,
        ),
        GitStep::Revert(i) => (
            format!("Revert on {branch}?"),
            format!(
                "A new commit on {branch} undoes what {} changed. If it conflicts, it is undone and nothing \
                 changes.",
                subject(i)
            ),
            "Revert",
            ButtonVariant::Danger,
        ),
    }
}

/// Asks before a Git action. Mounted from the root view on any screen.
pub fn git_dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    let Some(Confirm::Git(step)) = s.confirm else { return };
    let (title, what, label, look) = asking(s, step);
    let go = |s: &mut KrampstaApp| s.confirm_git();
    let ok = (label, look, crate::keys::GIT_ACTION_CONFIRM, go as fn(&mut KrampstaApp));
    let head = (crate::keys::GIT_ACTION, title.as_str(), what);
    crate::components::menus::confirm_dialog(k, layer, head, ok, crate::keys::GIT_ACTION_CANCEL, None);
}

/// The `history-push` scene: the history, asking before a push.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::history::scene(s);
    s.history.said = Some(Ok("Fetched every remote.".to_owned()));
    s.ask_git(GitStep::Push);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        app.take_history(crate::history::sample_log(), 0);
        app
    }

    #[test]
    fn fetch_goes_at_once_and_the_rest_asks_first() {
        let mut app = app();
        app.ask_git(GitStep::Revert(1));
        assert_eq!(app.confirm, Some(Confirm::Git(GitStep::Revert(1))));
        assert!(app.history.acting.is_none(), "nothing runs before the yes");
        app.cancel_confirm();
        assert!(app.history.acting.is_none());

        app.ask_git(GitStep::Push);
        app.confirm_git();
        let (ask, step) = app.history.acting.unwrap();
        assert_eq!(step, GitStep::Push);
        app.ask_git(GitStep::Fetch);
        assert_eq!(app.history.acting.map(|a| a.1), Some(GitStep::Push), "one at a time");

        assert!(!app.land_git_action(ask + 99, &Ok(GitDone::Acted("other".into()))));
        assert!(app.land_git_action(ask, &Ok(GitDone::Acted("Pushed main to origin/main.".into()))));
        assert_eq!(app.history.said, Some(Ok("Pushed main to origin/main.".into())));
        assert!(app.history.acting.is_none());

        app.ask_git(GitStep::Fetch);
        assert_eq!(app.history.acting.map(|a| a.1), Some(GitStep::Fetch), "no confirmation for a fetch");
    }

    #[test]
    fn a_refusal_says_why() {
        let mut app = app();
        app.ask_git(GitStep::Pull);
        app.confirm_git();
        let (ask, _) = app.history.acting.unwrap();
        app.land_git_action(ask, &Err("main and origin/main have both moved on".into()));
        assert!(matches!(&app.history.said, Some(Err(why)) if why.contains("moved on")));
    }
}
