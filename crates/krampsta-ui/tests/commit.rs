#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The commit box over the Git view: the agent (the simulated engine) writes a message from
//! what the tools read, and Commit hands the message to Git. Git is faked: the tools answer as
//! `krampsta-tools` would.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, MockConfig, OpenedProject, Toolbox};
use krampsta_ui::KrampstaApp;
use krampsta_ui::files::Inspector;

/// A repository with one change to commit; it keeps the messages committed with.
#[derive(Default)]
struct FakeGit {
    committed: Mutex<Vec<String>>,
}

impl Toolbox for FakeGit {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        Err("no tools".into())
    }
    fn commit_context(&self) -> Result<String, String> {
        Ok("Diff:\n-attempt: 0\n+attempt: 0, jitter: 0.2\n".into())
    }
    fn commit(&self, message: &str) -> Result<String, String> {
        self.committed.lock().unwrap().push(message.to_owned());
        Ok(format!("1a2b3c4 {}", message.lines().next().unwrap_or_default()))
    }
}

fn pump_until(app: &mut KrampstaApp, done: impl Fn(&KrampstaApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done(app) {
        assert!(Instant::now() < deadline, "no answer came");
        app.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn the_agent_writes_the_message_and_commit_hands_it_to_git() {
    let git = Arc::new(FakeGit::default());
    let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
        .with_project(OpenedProject { root: PathBuf::from("/code/app"), tools: git.clone() });
    if !app.changes.is_open() {
        app.toggle_changes();
    }
    app.show_inspector(Inspector::Git);

    app.write_commit_message();
    assert!(app.repo.commit.is_writing());
    pump_until(&mut app, |a| !a.repo.commit.is_writing());
    let written = app.repo.commit.message.text.clone();
    assert!(!written.trim().is_empty(), "the simulated engine wrote something");
    assert_eq!(app.notice, None);
    // Its tokens count apart, in the workspace it was written for.
    assert_eq!(app.side_usage.len(), 1, "the request's tokens are counted");
    assert_eq!(app.side_usage[0].project.as_deref(), Some(std::path::Path::new("/code/app")));
    assert!(!app.side_usage[0].usage().is_empty());

    app.commit_message().text = "Add jitter to the retry backoff".into();
    app.commit_changes();
    pump_until(&mut app, |a| !a.repo.commit.is_committing());
    assert_eq!(*git.committed.lock().unwrap(), ["Add jitter to the retry backoff"]);
    assert_eq!(app.repo.commit.done.as_deref(), Some("1a2b3c4 Add jitter to the retry backoff"));
    assert!(app.repo.commit.message.text.is_empty());
}
