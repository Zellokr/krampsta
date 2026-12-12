//! Branches and worktrees, over the "Git" view's diff: the branch checked out, a picker to check
//! out another, and "New worktree…", which makes a worktree for a new branch beside the
//! repository and opens a session there, in its own workspace, so two agents never touch the
//! same files. Git runs in the tools, off the UI thread (`AgentHost::git`); what it answers
//! lands in `pump`. The view is `views/git.rs`.

use std::path::{Path, PathBuf};

use krampsta_agent::{Branch, GitAnswer, GitAsk, GitDone};
use rune::TextEdit;

use crate::files::Listing;
use crate::git::RepoView;
use crate::menus::Confirm;
use crate::state::KrampstaApp;

/// A workspace's branches (it keeps them in its `RepoView`).
#[derive(Default)]
pub struct Branches {
    pub listing: Listing,
    pub all: Vec<Branch>,
    /// The branch being checked out, until Git answers.
    pub switching: Option<String>,
    /// The branch picker is open.
    pub picking: bool,
    /// Refreshing the list (e.g. on returning to this folder) must not supersede a switch.
    ask: u64,
    switch_ask: u64,
}

impl Branches {
    /// The branch checked out, if any (none: a detached `HEAD`, or not read yet).
    pub fn current(&self) -> Option<&str> {
        self.all.iter().find(|b| b.current).map(|b| b.name.as_str())
    }

    /// A list already in flight may still name the previous checkout. Keep the picker
    /// accurate until the next refresh, even if the workspace is off screen.
    fn switched(&mut self, name: &str) {
        self.ask = 0;
        self.listing = Listing::Stale;
        for branch in &mut self.all {
            branch.current = branch.name == name;
        }
    }
}

/// The new-worktree field over the Git view, and the worktree on its way.
#[derive(Default)]
pub struct WorktreeForm {
    /// The field for the new branch's name, while open.
    pub name: Option<TextEdit>,
    /// The worktree Git is making: the request's number and the branch.
    pub making: Option<(u64, String)>,
    /// The folder to start a session in once it opens as a workspace.
    pub(crate) session_in: Option<PathBuf>,
    /// The worktree Git is removing: the request's number and its workspace's folder.
    pub(crate) removing: Option<(u64, PathBuf)>,
}

/// Only the owner of a Git request gets its result. Off screen, the panels will refresh
/// when the workspace is shown, and errors wait for it rather than replacing a visible notice.
pub(crate) struct GitTarget<'a> {
    pub repo: &'a mut RepoView,
    pub notice: &'a mut Option<String>,
    pub shown: bool,
}

impl GitTarget<'_> {
    /// Says why a request failed. On screen the last reason replaces the one before, which was
    /// seen; off screen nobody has seen any, so they wait together.
    pub fn fail(&mut self, why: String) {
        match &mut *self.notice {
            Some(waiting) if !self.shown => {
                if !waiting.contains(&why) {
                    waiting.push_str(" · ");
                    waiting.push_str(&why);
                }
            }
            notice => *notice = Some(why),
        }
    }
}

impl KrampstaApp {
    pub(crate) fn git_target(&mut self, owns: impl Fn(&RepoView) -> bool) -> Option<GitTarget<'_>> {
        if owns(&self.repo) {
            return Some(GitTarget { repo: &mut self.repo, notice: &mut self.notice, shown: true });
        }
        let owner = self.parked.iter_mut().find(|w| owns(&w.repo))?;
        Some(GitTarget { repo: &mut owner.repo, notice: &mut owner.git_notice, shown: false })
    }

    /// Reads the branches again.
    pub fn refresh_branches(&mut self) {
        let ask = self.next_ask();
        self.repo.branches.ask = ask;
        self.repo.branches.listing = Listing::Loading;
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::Branches) {
            self.repo.branches.listing = Listing::Failed(e.to_string());
        }
    }

    pub fn toggle_branch_picker(&mut self) {
        self.repo.branches.picking = !self.repo.branches.picking;
    }

    /// Checks `branch` out in the workspace on screen, unless what runs or waits there would be
    /// lost by it.
    pub fn switch_branch(&mut self, branch: &str) {
        self.repo.branches.picking = false;
        if self.repo.branches.current() == Some(branch) || self.repo.branches.switching.is_some() {
            return;
        }
        if let Some(root) = self.project.as_ref().map(|p| p.root.clone())
            && let Some(why) = self.workspace_busy(&root)
        {
            self.notice = Some(why.replace("before closing it", "before switching branches"));
            return;
        }
        let ask = self.next_ask();
        self.repo.branches.switch_ask = ask;
        self.repo.branches.switching = Some(branch.to_owned());
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::Switch(branch.to_owned())) {
            self.repo.branches.switching = None;
            self.notice = Some(e.to_string());
        }
    }

    /// Opens the field for a new worktree's branch (or closes it, if open).
    pub fn toggle_worktree_form(&mut self) {
        if self.worktree.name.take().is_some() {
            self.focus_composer(self.selected);
            return;
        }
        let mut name = TextEdit::new("");
        name.focused = true;
        for view in self.views.values_mut() {
            view.draft.focused = false;
        }
        self.worktree.name = Some(name);
    }

    /// The new worktree's field, for its input to edit (a scratch one once it closed).
    pub fn worktree_name(&mut self) -> &mut TextEdit {
        self.worktree.name.get_or_insert_with(TextEdit::default)
    }

    /// Makes a worktree for the branch typed, then opens a session in it.
    pub fn create_worktree(&mut self) {
        let Some(branch) = self.worktree.name.as_ref().map(|n| n.text.trim().to_owned()) else { return };
        if branch.is_empty() || self.worktree.making.is_some() {
            return;
        }
        let ask = self.next_ask();
        self.worktree.making = Some((ask, branch.clone()));
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::Worktree(branch)) {
            self.worktree.making = None;
            self.notice = Some(e.to_string());
        }
    }

    /// Lands what Git answered; only the last request of each kind counts. True for a visible change.
    pub(crate) fn land_git(&mut self, answers: Vec<GitAnswer>) -> bool {
        let mut changed = false;
        for GitAnswer { ask, result } in answers {
            if self.land_versions(ask, &result) || self.land_card_branch(ask, &result) {
                changed = true;
                continue;
            }
            if self.land_git_action(ask, &result) {
                changed = true;
                continue;
            }
            if self.land_commits(ask, &result) {
                changed = true;
                continue;
            }
            if self.worktree.removing.as_ref().is_some_and(|(asked, _)| *asked == ask) {
                self.worktree_removed(result);
                changed = true;
                continue;
            }
            if let Some(shown) = self.land_commit(ask, &result) {
                changed |= shown;
                continue;
            }
            if self.worktree.making.as_ref().is_some_and(|(made, _)| *made == ask) {
                self.worktree.making = None;
                changed = true;
                match result {
                    Ok(GitDone::Worktree(folder)) => {
                        self.worktree.name = None;
                        self.notice = None;
                        self.worktree.session_in = Some(folder.clone());
                        self.open_project(folder);
                        self.refresh_branches();
                    }
                    Ok(_) => {}
                    Err(why) => self.notice = Some(why),
                }
                continue;
            }
            let switching = |r: &RepoView| r.branches.switching.is_some() && r.branches.switch_ask == ask;
            if let Some(mut target) = self.git_target(switching) {
                changed |= target.shown;
                target.repo.branches.switching = None;
                match result {
                    Ok(GitDone::Switched(name)) => {
                        target.repo.branches.switched(&name);
                        if target.shown {
                            self.notice = None;
                            self.disk_changed();
                            self.refresh_branches();
                            if self.agents_shown() {
                                self.read_card_branches();
                            }
                        }
                    }
                    Err(why) => target.fail(why),
                    Ok(_) => {}
                }
                continue;
            }
            if ask == self.repo.branches.ask {
                changed = true;
                match result {
                    Ok(GitDone::Branches(all)) => {
                        self.repo.branches.all = all;
                        self.repo.branches.listing = Listing::Ready;
                    }
                    Err(why) => self.repo.branches.listing = Listing::Failed(why),
                    Ok(_) => {}
                }
            }
        }
        changed
    }

    /// Whether the workspace at `root` is a worktree Krampsta made (in a `<repository>.worktrees`
    /// folder): its menu offers to remove it. The tools check it really is one before removing.
    pub fn is_worktree_folder(root: &Path) -> bool {
        root.ancestors().skip(1).any(|a| a.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".worktrees")))
    }

    /// Asks before removing the worktree at `root`, its branch too by default.
    pub fn ask_remove_worktree(&mut self, root: &Path) {
        self.menu = None;
        self.confirm = Some(Confirm::RemoveWorktree { root: crate::keys::root_hash(root), branch: true });
    }

    /// The worktree the confirmation is about, if its workspace is still open.
    pub fn worktree_to_remove(&self) -> Option<(PathBuf, bool)> {
        let Some(Confirm::RemoveWorktree { root, branch }) = self.confirm else { return None };
        let folder = self.open_projects().map(|p| &p.root).find(|r| crate::keys::root_hash(r) == root)?;
        Some((folder.clone(), branch))
    }

    /// Whether the confirmation removes the branch too.
    pub fn toggle_remove_branch(&mut self) {
        if let Some(Confirm::RemoveWorktree { branch, .. }) = &mut self.confirm {
            *branch = !*branch;
        }
    }

    /// Removes the worktree the confirmation is about, unless what runs or waits there needs it.
    pub fn confirm_remove_worktree(&mut self) {
        let Some((root, branch)) = self.worktree_to_remove() else { return };
        self.confirm = None;
        if let Some(why) = self.workspace_busy(&root) {
            self.notice = Some(why.replace("before closing it", "before removing it"));
            return;
        }
        if self.worktree.removing.is_some() {
            return;
        }
        let ask = self.next_ask();
        self.worktree.removing = Some((ask, root.clone()));
        if let Err(e) = self.agent.git(self.tools_for(Some(&root)), ask, GitAsk::RemoveWorktree(branch)) {
            self.worktree.removing = None;
            self.notice = Some(e.to_string());
        }
    }

    /// Git removed the worktree (or refused): its workspace closes, and its name and colour go.
    fn worktree_removed(&mut self, result: Result<GitDone, String>) {
        let Some((_, root)) = self.worktree.removing.take() else { return };
        match result {
            Ok(GitDone::WorktreeRemoved(note)) => {
                self.close_workspace(&root);
                self.looks.remove(&root);
                self.notice = note;
                // The repository's other workspaces list one branch fewer.
                self.repo.branches.listing = Listing::Stale;
                self.repo_changed();
            }
            Ok(_) => {}
            Err(why) => self.notice = Some(why),
        }
    }

    /// `land_projects`: a folder opened on screen. A worktree just made starts its session.
    pub(crate) fn worktree_opened(&mut self, path: &std::path::Path) {
        if self.worktree.session_in.as_deref() == Some(path) {
            self.worktree.session_in = None;
            self.new_session();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    fn branch(name: &str, current: bool) -> Branch {
        Branch { name: name.into(), current, elsewhere: false }
    }

    /// Leave an unrelated operation of each kind pending on screen while the first folder's
    /// answer arrives. No tools: the tests supply the host's answers in a chosen order.
    fn answer_off_screen(app: &mut KrampstaApp, result: Result<GitDone, String>) {
        let ask = app.asks;
        let owner = app.selected;
        app.add_workspace(crate::workspaces::Workspace {
            project: Some(crate::projects::ProjectInfo { root: "/code/other".into(), name: "other".into() }),
            ..Default::default()
        });
        let other = app.new_session();
        app.commit_message().text = "Other draft".into();
        app.commit_changes();
        app.switch_branch("other-branch");
        app.notice = Some("Other notice".into());
        app.repo.listing = Listing::Ready;
        app.files.listing = Listing::Ready;
        let last = app.asks;

        assert!(!app.land_git(vec![GitAnswer { ask, result }]), "no visible change");
        assert_eq!(app.selected, other);
        assert!(app.is_shown(Path::new("/code/other")));
        assert_eq!(app.notice.as_deref(), Some("Other notice"));
        assert_eq!(app.repo.commit.message.text, "Other draft");
        assert!(app.repo.commit.is_committing());
        assert_eq!(app.repo.commit.done, None);
        assert_eq!(app.repo.branches.switching.as_deref(), Some("other-branch"));
        assert_eq!(app.repo.listing, Listing::Ready);
        assert_eq!(app.files.listing, Listing::Ready);
        assert_eq!(app.asks, last, "no refresh of the visible panels");
        app.select(owner);
        assert!(app.is_shown(&crate::sample::project().root));
    }

    #[test]
    fn workspace_git_commit_success() {
        let mut app = app().with_sample_project();
        app.commit_message().text = "Add jitter".into();
        app.commit_changes();
        answer_off_screen(&mut app, Ok(GitDone::Committed("abc Add jitter".into())));
        assert!(!app.repo.commit.is_committing());
        assert_eq!(app.repo.commit.done.as_deref(), Some("abc Add jitter"));
        assert_eq!(app.repo.commit.message.text, "");
        assert_eq!(app.notice, None);
    }

    #[test]
    fn workspace_git_commit_error() {
        let mut app = app().with_sample_project();
        app.commit_message().text = "Add jitter".into();
        app.commit_changes();
        answer_off_screen(&mut app, Err("commit refused".into()));
        assert!(!app.repo.commit.is_committing());
        assert_eq!(app.repo.commit.done, None);
        assert_eq!(app.repo.commit.message.text, "Add jitter");
        assert_eq!(app.notice.as_deref(), Some("commit refused"));
    }

    #[test]
    fn workspace_git_switch_success() {
        let mut app = app().with_sample_project();
        app.repo.branches.all = vec![branch("main", true), branch("topic", false)];
        app.refresh_branches();
        let old_list = app.asks;
        app.switch_branch("topic");
        answer_off_screen(&mut app, Ok(GitDone::Switched("topic".into())));
        assert!(!app.land_git(vec![GitAnswer { ask: old_list, result: Ok(GitDone::Branches(vec![])) }]));
        assert_eq!(app.repo.branches.switching, None);
        assert_eq!(app.repo.branches.current(), Some("topic"));
        assert_eq!(app.notice, None);
    }

    #[test]
    fn workspace_git_switch_error() {
        let mut app = app().with_sample_project();
        app.repo.branches.all = vec![branch("main", true), branch("topic", false)];
        app.switch_branch("topic");
        answer_off_screen(&mut app, Err("switch refused".into()));
        assert_eq!(app.repo.branches.switching, None);
        assert_eq!(app.repo.branches.current(), Some("main"));
        assert_eq!(app.notice.as_deref(), Some("switch refused"));
    }

    #[test]
    fn workspace_git_errors_off_screen_wait_together() {
        let mut app = app().with_sample_project();
        app.repo.branches.all = vec![branch("main", true), branch("topic", false)];
        app.commit_message().text = "Add jitter".into();
        app.commit_changes();
        let commit = app.asks;
        app.switch_branch("topic");
        let switch = app.asks;
        let owner = app.selected;
        app.add_workspace(crate::workspaces::Workspace {
            project: Some(crate::projects::ProjectInfo { root: "/code/other".into(), name: "other".into() }),
            ..Default::default()
        });
        app.new_session();
        for (ask, why) in [(commit, "commit refused"), (switch, "switch refused")] {
            assert!(!app.land_git(vec![GitAnswer { ask, result: Err(why.into()) }]), "no visible change");
        }
        assert_eq!(app.notice, None);
        app.select(owner);
        assert_eq!(app.notice.as_deref(), Some("commit refused · switch refused"));
    }

    #[test]
    fn workspace_git_commit_message_counts_usage_for_the_owner() {
        let mut app = app().with_sample_project();
        app.write_commit_message();
        let usage = krampsta_core::Usage::new(17, 3);
        answer_off_screen(&mut app, Ok(GitDone::Message("Add jitter".into(), usage)));
        assert!(!app.repo.commit.is_writing());
        assert_eq!(app.repo.commit.message.text, "Add jitter");
        assert_eq!(app.side_usage.len(), 1);
        assert_eq!(app.side_usage[0].project, Some(crate::sample::project().root));
        assert_eq!(app.side_usage[0].usage(), usage);
    }

    #[test]
    fn workspace_git_commit_message_error() {
        let mut app = app().with_sample_project();
        app.commit_message().text = "Draft".into();
        app.write_commit_message();
        answer_off_screen(&mut app, Err("offline".into()));
        assert!(!app.repo.commit.is_writing());
        assert_eq!(app.repo.commit.message.text, "Draft");
        assert!(app.side_usage.is_empty());
        assert_eq!(app.notice.as_deref(), Some("The commit message couldn't be written: offline"));
    }

    #[test]
    fn workspace_git_active_commit_retries_and_refreshes_only_on_success() {
        let mut app = app().with_sample_project();
        app.commit_message().text = "Retry".into();
        app.commit_changes();
        let ask = app.asks;
        assert!(app.land_git(vec![GitAnswer { ask, result: Err("refused".into()) }]));
        assert_eq!(app.notice.as_deref(), Some("refused"));
        assert_eq!(app.asks, ask);
        assert!(!app.repo.commit.is_committing());
        assert_eq!(app.repo.commit.message.text, "Retry");

        app.commit_changes();
        let ask = app.asks;
        assert!(app.land_git(vec![GitAnswer { ask, result: Ok(GitDone::Committed("abc Retry".into())) }]));
        assert_eq!(app.notice, None);
        assert_eq!(app.repo.commit.done.as_deref(), Some("abc Retry"));
        assert_eq!(app.repo.commit.message.text, "");
        assert!(!app.repo.commit.is_committing());
        assert_eq!(app.repo.branches.listing, Listing::Loading);
    }

    #[test]
    fn workspace_git_active_switch_survives_a_branch_refresh() {
        let mut app = app().with_sample_project();
        app.switch_branch("topic");
        let ask = app.asks;
        app.refresh_branches();
        let list = app.asks;
        assert!(app.land_git(vec![GitAnswer { ask, result: Ok(GitDone::Switched("topic".into())) }]));
        assert_eq!(app.repo.branches.switching, None);
        assert_eq!(app.repo.branches.listing, Listing::Loading);
        assert!(!app.land_git(vec![GitAnswer { ask: list, result: Err("stale".into()) }]));
        assert_eq!(app.notice, None);
    }

    #[test]
    fn the_last_list_lands_and_a_stale_one_does_not() {
        let mut app = app();
        app.repo.branches.ask = 2;
        let list = |ask, names: &[&str]| GitAnswer {
            ask,
            result: Ok(GitDone::Branches(names.iter().map(|n| branch(n, *n == "main")).collect())),
        };
        assert!(!app.land_git(vec![list(1, &["old"])]), "stale");
        assert!(app.land_git(vec![list(2, &["main", "other"])]));
        assert_eq!(app.repo.branches.current(), Some("main"));
        assert_eq!(app.repo.branches.listing, Listing::Ready);
    }

    #[test]
    fn a_failed_switch_says_why_and_keeps_the_list() {
        let mut app = app();
        app.repo.branches.all = vec![branch("main", true), branch("other", false)];
        app.switch_branch("other");
        let refused = "git switch failed: your local changes would be overwritten";
        assert!(app.land_git(vec![GitAnswer { ask: app.asks, result: Err(refused.into()) }]));
        assert_eq!(app.notice.as_deref(), Some(refused));
        assert_eq!(app.repo.branches.switching, None);
        assert_eq!(app.repo.branches.current(), Some("main"));
    }

    #[test]
    fn a_worktree_that_fails_keeps_its_field_open() {
        let mut app = app();
        app.toggle_worktree_form();
        app.worktree_name().text = "feature".into();
        app.create_worktree();
        let (ask, branch) = app.worktree.making.clone().unwrap();
        assert_eq!(branch, "feature");
        app.land_git(vec![GitAnswer { ask, result: Err("A branch called feature exists already".into()) }]);
        assert!(app.worktree.making.is_none() && app.worktree.name.is_some(), "to fix the name");
        assert!(app.notice.as_deref().unwrap().contains("exists already"));
    }
}
