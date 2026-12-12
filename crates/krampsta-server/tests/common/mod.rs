//! What the server's tests share: a hub on a temporary folder, its project rules in the test,
//! and an engine that follows a script.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::channel;

use krampsta_agent::{
    AgentEngine, AgentError, BoxFuture, EngineCatalog, MemoryStore, MockCatalog, MockConfig, OpenedProject,
    ProjectOpener, RunContext, RunRequest, SessionStore,
};
use krampsta_core::{ToolCall, ToolCallId};
use krampsta_server::endpoint;
use krampsta_server::hub::Hub;

/// Folders opened as projects whose rules live in a folder of the test, never the user's.
pub struct Opener(std::path::PathBuf);

impl ProjectOpener for Opener {
    fn open(&self, root: &Path) -> Result<OpenedProject, String> {
        let tools = krampsta_tools::Workspace::open_with(root, Some(self.0.clone())).map_err(|e| e.to_string())?;
        Ok(OpenedProject { root: tools.root().to_path_buf(), tools: Arc::new(tools) })
    }
}

/// The model whose engine follows a script instead of a model.
pub const SCRIPT: &str = "script";

/// The simulated catalog, plus [`SCRIPT`]: `run: <command>` calls `run_command` as a model
/// would (so it asks), `edit: <path>` proposes that file with `hello` in it.
pub struct Scripted(MockCatalog);

pub struct Script;

impl AgentEngine for Script {
    fn name(&self) -> &str {
        SCRIPT
    }

    fn run(self: Arc<Self>, request: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            let text = request.history.last().map(|m| m.content.clone()).unwrap_or_default();
            let (name, arguments) = match (text.strip_prefix("run: "), text.strip_prefix("edit: ")) {
                (Some(command), _) => ("run_command", serde_json::json!({ "command": command })),
                (_, Some(path)) => {
                    ("edit_file", serde_json::json!({ "path": path, "old_string": "", "new_string": "hello\n" }))
                }
                _ => return Ok(()),
            };
            let call =
                ToolCall { id: ToolCallId("call_1".into()), name: name.into(), arguments: arguments.to_string() };
            ctx.run_tool(call).await?;
            ctx.text("Done.");
            Ok(())
        })
    }
}

impl EngineCatalog for Scripted {
    fn providers(&self) -> Vec<krampsta_agent::Provider> {
        self.0.providers()
    }
    fn initial(&self) -> krampsta_agent::Selection {
        self.0.initial()
    }
    fn engine(&self, provider: &str, model: &str) -> Result<Arc<dyn AgentEngine>, AgentError> {
        if model == SCRIPT { Ok(Arc::new(Script)) } else { self.0.engine(provider, model) }
    }
    fn models(&self, provider: &str) -> BoxFuture<'static, Result<Vec<String>, AgentError>> {
        self.0.models(provider)
    }
}

/// Starts a hub in a temporary folder, listening on its endpoint: that folder, and a folder to
/// open as a project.
pub fn start(store: Arc<MemoryStore>) -> (tempfile::TempDir, tempfile::TempDir) {
    let (dir, project) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (inputs, received) = channel();
    let catalog = Arc::new(Scripted(MockCatalog::new(MockConfig::instant())));
    let opener = Arc::new(Opener(dir.path().join("config")));
    let saved: Arc<dyn SessionStore> = store;
    let hub = Hub::new(catalog, saved, opener, inputs.clone());
    endpoint::listen(dir.path(), inputs).unwrap();
    std::thread::spawn(move || hub.run(&received));
    (dir, project)
}
