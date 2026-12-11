//! The agents' map of the project: which files the agents that ran this launch read and changed,
//! in the workspace on screen, so the "Files" tree can mark them (`views/files.rs`) and show where
//! the work is. It is worked out again only when a call or a change comes, never per frame.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};

use krampsta_core::{Session, SessionId};

use crate::state::KrampstaApp;

/// The calls that read a file, by name: their `path` argument is the file.
const READS: [&str; 1] = ["read_file"];

/// What the agents did to one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    /// The sessions whose agent read it, in the order they first did.
    pub read_by: Vec<SessionId>,
    /// The sessions whose agent changed it, in the order they did.
    pub changed_by: Vec<SessionId>,
    /// Lines added and removed by the agents, written or proposed.
    pub adds: usize,
    pub dels: usize,
    pub changed: bool,
    /// An agent is reading it right now.
    pub now: bool,
}

/// The map, by path from the project root (as the tree names files: `/` between folders).
#[derive(Debug, Default)]
pub struct AgentMap {
    stamp: Option<u64>,
    pub files: HashMap<String, Marks>,
}

/// `path` as the tree names it: from the project root, `/` between folders, no `./`.
pub(crate) fn tree_path(path: &str, root: Option<&std::path::Path>) -> String {
    let mut p = path.replace('\\', "/");
    if let Some(root) = root.map(|r| r.to_string_lossy().replace('\\', "/")) {
        let root = root.trim_start_matches("//?/");
        if let Some(rest) = p.trim_start_matches("//?/").strip_prefix(root) {
            p = rest.to_owned();
        }
    }
    p.trim_start_matches("./").trim_start_matches('/').to_owned()
}

/// The file a read call names, if it is one.
fn read_path(name: &str, arguments: &str) -> Option<String> {
    if !READS.contains(&name) {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(arguments).ok()?;
    value.get("path")?.as_str().map(str::to_owned)
}

impl KrampstaApp {
    /// The sessions the map draws from: those that ran this launch, in the workspace on screen.
    fn mapped(&self) -> Vec<&Session> {
        let shown = self.project.as_ref().map(|p| p.root.as_path());
        self.agent_sessions().into_iter().filter(|x| x.project.as_deref() == shown).collect()
    }

    /// What the map depends on: the sessions, their calls and results, and their changes.
    fn map_stamp(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.project.as_ref().map(|p| &p.root).hash(&mut hash);
        for x in self.mapped() {
            x.id.hash(&mut hash);
            x.status.is_running().hash(&mut hash);
            for m in &x.messages {
                (m.tool_calls.len(), m.tool_results.len()).hash(&mut hash);
            }
            if let Some(v) = self.views.get(&x.id) {
                for f in &v.touched.files {
                    (&f.path, f.adds, f.dels).hash(&mut hash);
                }
            }
        }
        hash.finish()
    }

    /// Works the map out again if what it depends on changed. True if it did.
    pub(crate) fn refresh_agent_map(&mut self) -> bool {
        let stamp = self.map_stamp();
        if self.agent_map.stamp == Some(stamp) {
            return false;
        }
        let root = self.project.as_ref().map(|p| p.root.clone());
        let mut files: BTreeMap<String, Marks> = BTreeMap::new();
        for x in self.mapped() {
            let reading = crate::agents::current_call(x).filter(|_| x.status.is_running()).map(|c| c.id.clone());
            for m in &x.messages {
                for c in &m.tool_calls {
                    let Some(path) = read_path(&c.name, &c.arguments) else { continue };
                    let marks = files.entry(tree_path(&path, root.as_deref())).or_default();
                    if !marks.read_by.contains(&x.id) {
                        marks.read_by.push(x.id);
                    }
                    marks.now |= reading.as_ref() == Some(&c.id);
                }
            }
            if let Some(v) = self.views.get(&x.id) {
                for f in &v.touched.files {
                    let marks = files.entry(tree_path(&f.path, root.as_deref())).or_default();
                    marks.changed = true;
                    if !marks.changed_by.contains(&x.id) {
                        marks.changed_by.push(x.id);
                    }
                    marks.adds += f.adds;
                    marks.dels += f.dels;
                }
            }
        }
        self.agent_map.stamp = Some(stamp);
        let files: HashMap<String, Marks> = files.into_iter().collect();
        let changed = files != self.agent_map.files;
        self.agent_map.files = files;
        changed
    }

    /// Who read `path`, for its tooltip in the tree: "Read by: …", the sessions' titles.
    pub fn read_by_names(&self, marks: &Marks) -> String {
        let names: Vec<&str> =
            marks.read_by.iter().filter_map(|id| self.session(*id)).map(|x| x.title.as_str()).collect();
        format!("Read by {}", names.join(", "))
    }
}

/// The `agents-map` scene: the `agents` scene's agents, one of them reading its way through
/// `src`, and the "Files" tree with what they read and changed, beside their cards.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use krampsta_core::{AgentEvent, ToolCall, ToolCallId, ToolResult};

    crate::agents::scene(s);
    let reader =
        s.sessions.iter().find(|x| x.title == "Find where the configuration is loaded").map(|x| (x.id, x.active_run()));
    if let Some((id, Some(run))) = reader
        && let Some(x) = s.session_mut(id)
    {
        let read = |n: &str, path: &str| ToolCall {
            id: ToolCallId(format!("scene-map-{n}")),
            name: "read_file".into(),
            arguments: format!(r#"{{"path": "{path}"}}"#),
        };
        let done = |n: &str| ToolResult {
            call_id: ToolCallId(format!("scene-map-{n}")),
            output: String::new(),
            is_error: false,
            image: None,
        };
        for (n, path) in [("main", "src/main.rs"), ("lib", "src/lib.rs")] {
            x.apply(&AgentEvent::ToolCallStarted { run, call: read(n, path) });
            x.apply(&AgentEvent::ToolCallFinished { run, result: done(n) });
        }
        // Reading this one now.
        x.apply(&AgentEvent::ToolCallStarted { run, call: read("client", "src/net/client.rs") });
    }
    crate::files::scene(s);
    // The reader may work in another open workspace (a worktree): the map is of that folder.
    if let Some(root) = reader.and_then(|(id, _)| s.session(id).and_then(|x| x.project.clone())) {
        s.show_workspace(&root);
    }
    // Another row chosen, so the one read now shows its lit eye.
    s.files.model.select("README.md");
    if !s.changes.is_open() {
        s.toggle_changes();
    }
    // The cards beside the map, as one would watch them.
    s.center = crate::center::Center::Agents;
    s.refresh_touched();
    s.refresh_agent_map();
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::{AgentEvent, AgentStatus, RunId, ToolCall, ToolCallId};

    use super::*;

    #[test]
    fn paths_read_as_the_tree_names_them() {
        let root = Path::new("C:\\code\\app");
        assert_eq!(tree_path("src\\main.rs", Some(root)), "src/main.rs");
        assert_eq!(tree_path("./src/main.rs", Some(root)), "src/main.rs");
        assert_eq!(tree_path("C:\\code\\app\\src\\main.rs", Some(root)), "src/main.rs");
        assert_eq!(tree_path("/code/app/README.md", Some(Path::new("/code/app"))), "README.md");
    }

    #[test]
    fn only_read_calls_name_a_file() {
        assert_eq!(read_path("read_file", r#"{"path": "a.rs"}"#).as_deref(), Some("a.rs"));
        assert_eq!(read_path("list_files", r#"{"path": "."}"#), None);
        assert_eq!(read_path("read_file", "not json"), None);
    }

    #[test]
    fn the_map_marks_what_each_agent_read_and_what_it_reads_now() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let read = |app: &mut KrampstaApp, run: u64, calls: &[(&str, &str)]| {
            let id = app.new_session();
            if let Some(x) = app.session_mut(id) {
                x.submit("Look around", RunId(run)).unwrap();
                x.apply(&AgentEvent::Started { run: RunId(run) });
                for (n, path) in calls {
                    let call = ToolCall {
                        id: ToolCallId(format!("{run}-{n}")),
                        name: "read_file".into(),
                        arguments: format!(r#"{{"path": "{path}"}}"#),
                    };
                    x.apply(&AgentEvent::ToolCallStarted { run: RunId(run), call });
                }
                x.status = AgentStatus::Running;
            }
            app.agents.ran(id);
            id
        };
        let first = read(&mut app, 1, &[("a", "src/lib.rs"), ("b", "src/net/retry.rs")]);
        let second = read(&mut app, 2, &[("a", "src/lib.rs")]);
        assert!(app.refresh_agent_map());
        let lib = &app.agent_map.files["src/lib.rs"];
        assert_eq!(lib.read_by, [second, first], "both read it");
        assert!(lib.now, "the second is reading it now");
        assert!(app.agent_map.files["src/net/retry.rs"].now, "the first is on its second file");
        assert!(!app.refresh_agent_map(), "nothing new");
    }
}
