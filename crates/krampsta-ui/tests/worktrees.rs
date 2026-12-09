#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The branch bar over the Git view: the branches list, one checks out, and a worktree for a
//! new branch opens as a workspace of its own with a new session in it. Git is faked: the
//! tools answer as `krampsta-tools` would.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krampsta_agent::{Branch, MockCatalog, MockConfig, OpenedProject, ProjectOpener, Toolbox};
use krampsta_ui::KrampstaApp;
use krampsta_ui::files::Inspector;

/// A repository with `main` and `other`, checked out as the shared state says.
struct FakeGit {
    current: Arc<Mutex<String>>,
}

impl Toolbox for FakeGit {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        Err("no tools".into())
    }
    fn repo_diff(&self) -> Result<krampsta_agent::RepoDiff, String> {
        Ok(krampsta_agent::RepoDiff::default())
    }
    fn branches(&self) -> Result<Vec<Branch>, String> {
        let current = self.current.lock().unwrap().clone();
        Ok(["main", "other"]
            .into_iter()
            .map(|n| Branch { name: n.into(), current: n == current, elsewhere: false })
            .collect())
    }
    fn switch_branch(&self, branch: &str) -> Result<(), String> {
        *self.current.lock().unwrap() = branch.to_owned();
        Ok(())
    }
    fn add_worktree(&self, branch: &str) -> Result<PathBuf, String> {
        Ok(PathBuf::from(format!("/code/app.worktrees/{branch}")))
    }
    fn remove_worktree(&self, delete_branch: bool) -> Result<Option<String>, String> {
        Ok((!delete_branch).then(|| "kept".to_owned()))
    }
}

struct Opens;

impl ProjectOpener for Opens {
    fn open(&self, root: &Path) -> Result<OpenedProject, String> {
        Ok(OpenedProject { root: root.to_owned(), tools: Arc::new(FakeGit { current: Arc::default() }) })
    }
}

fn pump_until(app: &mut KrampstaApp, done: impl Fn(&KrampstaApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(app) {
        assert!(Instant::now() < deadline, "Git never answered");
        app.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn branches_switch_and_a_worktree_opens_with_its_own_session() {
    let current = Arc::new(Mutex::new("main".to_owned()));
    let tools = Arc::new(FakeGit { current: current.clone() });
    let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
        .with_project(OpenedProject { root: PathBuf::from("/code/app"), tools })
        .with_opener(Arc::new(Opens));
    if !app.changes.is_open() {
        app.toggle_changes();
    }
    app.show_inspector(Inspector::Git);
    pump_until(&mut app, |a| a.repo.branches.current().is_some());
    assert_eq!(app.repo.branches.current(), Some("main"));

    app.switch_branch("other");
    pump_until(&mut app, |a| a.repo.branches.current() == Some("other"));
    assert_eq!(*current.lock().unwrap(), "other", "checked out by the tools");
    assert_eq!(app.notice, None);

    let before = app.sessions.len();
    app.toggle_worktree_form();
    app.worktree_name().text = "feature".into();
    app.create_worktree();
    let folder = Path::new("/code/app.worktrees/feature");
    pump_until(&mut app, |a| a.is_shown(folder) && a.sessions.len() > before);
    assert!(app.worktree.name.is_none(), "the field closes");
    assert!(app.is_open(Path::new("/code/app")), "the first workspace stays open");
    let session = app.current().unwrap();
    assert_eq!(session.project.as_deref(), Some(folder), "the new session works in the worktree");

    // Its menu offers to remove it; the folder goes and its workspace closes.
    assert!(KrampstaApp::is_worktree_folder(folder));
    assert!(!KrampstaApp::is_worktree_folder(Path::new("/code/app")));
    app.ask_remove_worktree(folder);
    assert_eq!(app.worktree_to_remove(), Some((folder.to_path_buf(), true)), "the branch too, by default");
    app.confirm_remove_worktree();
    pump_until(&mut app, |a| !a.is_open(folder));
    assert_eq!(app.notice, None);
    assert!(app.is_open(Path::new("/code/app")), "the repository's own workspace stays");
}
