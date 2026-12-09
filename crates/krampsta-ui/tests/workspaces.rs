#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Two project folders open at once: an agent works in each, the one off screen too, and what
//! each proposes waits in its own workspace.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use krampsta_agent::{MockCatalog, OpenedProject};
use krampsta_core::{FileChange, SessionId};
use krampsta_ui::KrampstaApp;

/// An engine that edits one file and says so.
struct Edits;

impl krampsta_agent::AgentEngine for Edits {
    fn name(&self) -> &str {
        "edits"
    }
    fn run(
        self: Arc<Self>,
        request: krampsta_agent::RunRequest,
        ctx: krampsta_agent::RunContext,
    ) -> krampsta_agent::BoxFuture<'static, Result<(), krampsta_agent::AgentError>> {
        Box::pin(async move {
            let id = krampsta_core::ToolCallId(format!("edit-{}", request.session.0));
            let call = krampsta_core::ToolCall { id, name: "edit_file".into(), arguments: "{}".into() };
            ctx.run_tool(call).await?;
            ctx.text("Done.");
            Ok(())
        })
    }
}

struct EditsCatalog;

impl krampsta_agent::EngineCatalog for EditsCatalog {
    fn providers(&self) -> Vec<krampsta_agent::Provider> {
        MockCatalog::default().providers()
    }
    fn initial(&self) -> krampsta_agent::Selection {
        MockCatalog::default().initial()
    }
    fn engine(&self, _: &str, _: &str) -> Result<Arc<dyn krampsta_agent::AgentEngine>, krampsta_agent::AgentError> {
        Ok(Arc::new(Edits))
    }
    fn models(&self, p: &str) -> krampsta_agent::BoxFuture<'static, Result<Vec<String>, krampsta_agent::AgentError>> {
        MockCatalog::default().models(p)
    }
}

/// `edit_file` proposes a change to `file`: each folder's tools touch only its own files.
struct Proposes {
    file: &'static str,
}

impl krampsta_agent::Toolbox for Proposes {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
        let change = FileChange { path: self.file.into(), before: Some("one\n".into()), after: "two\n".into() };
        Ok(krampsta_agent::ToolOutput {
            text: format!("Proposed a change to {}.", self.file),
            change: Some(change),
            image: None,
        })
    }
}

fn opened(root: &str, file: &'static str) -> OpenedProject {
    OpenedProject { root: PathBuf::from(root), tools: Arc::new(Proposes { file }) }
}

fn start_in(app: &mut KrampstaApp, root: &str, prompt: &str) -> SessionId {
    assert!(app.show_workspace(Path::new(root)));
    let id = app.new_session();
    app.set_draft(prompt);
    app.send().unwrap();
    id
}

fn running(app: &KrampstaApp) -> bool {
    app.sessions.iter().any(|s| s.status.is_running())
}

fn proposed(app: &KrampstaApp) -> Vec<&str> {
    app.review.proposals().iter().map(|c| c.path.as_str()).collect()
}

#[test]
fn agents_work_in_two_folders_at_once_and_each_change_waits_in_its_own() {
    let mut app = KrampstaApp::new(Arc::new(EditsCatalog))
        .with_project(opened("/code/api", "api.rs"))
        .with_project(opened("/code/web", "web.ts"));
    let api = start_in(&mut app, "/code/api", "fix the api");
    let web = start_in(&mut app, "/code/web", "fix the web");
    assert!(running(&app), "the api's run goes on with the web on screen");

    let deadline = Instant::now() + Duration::from_secs(10);
    while running(&app) {
        assert!(Instant::now() < deadline, "the runs never finished");
        app.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    for id in [api, web] {
        assert_eq!(app.session(id).unwrap().status, krampsta_core::AgentStatus::Completed);
    }

    // On screen, the web's change; the api's waits in its workspace, made with its own tools.
    assert_eq!(proposed(&app), ["web.ts"]);
    assert!(app.has_proposals(Some(Path::new("/code/api"))));
    app.select(api);
    assert!(app.is_shown(Path::new("/code/api")), "choosing its session brings its workspace");
    assert_eq!(proposed(&app), ["api.rs"]);
}
