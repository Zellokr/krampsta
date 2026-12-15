//! [`ToolSet`]: the [`Toolbox`] the agent gets, the project's own tools and the MCP servers'
//! together. Calls to a server's tools follow the user's tool rules in `permissions.json`,
//! through the local toolbox (the project's `Workspace`, or `Permissions` when no folder is
//! open): without a rule, they ask.

use std::sync::{Arc, Mutex, PoisonError};

use krampsta_agent::{Access, Approval, Call, ProjectFiles, RepoDiff, ToolOutput, ToolServers, ToolSpec, Toolbox};

use crate::McpServers;
use crate::servers::PREFIX;

/// The agent's tools: the project's own (if a folder is open) and the MCP servers'.
pub struct ToolSet {
    local: Option<Arc<dyn Toolbox>>,
    mcp: Arc<McpServers>,
    /// More tools of their own (the browser), each asking as it says, under the user's rules.
    extra: Option<Arc<dyn Toolbox>>,
    /// The specs last built, and the servers' version they were built at.
    specs: Mutex<(u64, Arc<[ToolSpec]>)>,
}

impl ToolSet {
    pub fn new(local: Option<Arc<dyn Toolbox>>, mcp: Arc<McpServers>) -> Self {
        let specs = Mutex::new((u64::MAX, Arc::from([])));
        ToolSet { local, mcp, extra: None, specs }
    }

    /// Adds `tools` (the browser): calls to them go to it, and what it asks the user
    /// still yields to their rules.
    pub fn with_extra(mut self, tools: Arc<dyn Toolbox>) -> Self {
        self.extra = Some(tools);
        self
    }

    /// The extra toolbox, if `name` is one of its tools.
    fn extra_for(&self, name: &str) -> Option<&Arc<dyn Toolbox>> {
        self.extra.as_ref().filter(|extra| extra.specs().iter().any(|s| s.name == name))
    }

    /// What an extra tool asks of its own accord, under the user's tool rules: `deny` wins, and
    /// an `allow` rule stops it asking.
    fn check_extra(&self, extra: &Arc<dyn Toolbox>, name: &str, arguments: &str) -> Access {
        let own = extra.check(name, arguments);
        match (own, self.local.as_ref().map(|l| l.check(name, arguments))) {
            (_, Some(Access::Deny(why))) => Access::Deny(why),
            (Access::Ask { .. }, Some(Access::Allow(Approval::Rule(rule)))) => Access::Allow(Approval::Rule(rule)),
            (own, _) => own,
        }
    }
}

impl Toolbox for ToolSet {
    fn specs(&self) -> Arc<[ToolSpec]> {
        let version = self.mcp.version();
        let mut cached = self.specs.lock().unwrap_or_else(PoisonError::into_inner);
        if cached.0 != version {
            let local = self.local.as_ref().map(|t| t.specs());
            let all: Vec<ToolSpec> = local.iter().flat_map(|s| s.iter().cloned()).chain(self.mcp.specs()).collect();
            let all = match &self.extra {
                Some(extra) => all.into_iter().chain(extra.specs().iter().cloned()).collect(),
                None => all,
            };
            *cached = (version, all.into());
        }
        cached.1.clone()
    }

    fn guidance(&self) -> Option<Arc<str>> {
        self.local.as_ref().and_then(|l| l.guidance())
    }

    fn skills(&self) -> Arc<[krampsta_agent::SkillRef]> {
        self.local.as_ref().map_or_else(|| Arc::from([]), |l| l.skills())
    }

    fn run(&self, name: &str, arguments: &str, call: &Call<'_>) -> Result<ToolOutput, String> {
        if name.starts_with(PREFIX) {
            return self.mcp.call(name, arguments, call.cancel);
        }
        if let Some(extra) = self.extra_for(name) {
            return extra.run(name, arguments, call);
        }
        match &self.local {
            Some(local) => local.run(name, arguments, call),
            None => Err(format!("`{name}` needs a project folder: open one first")),
        }
    }

    /// The user's rules decide (the local toolbox holds them); a call that asks shows its
    /// server, tool and arguments. Without rules, every MCP call asks.
    fn check(&self, name: &str, arguments: &str) -> Access {
        if let Some(extra) = self.extra_for(name) {
            return self.check_extra(extra, name, arguments);
        }
        let access = match &self.local {
            Some(local) => local.check(name, arguments),
            None if name.starts_with(PREFIX) => Access::Ask { what: name.to_owned() },
            None => Access::Allow(Approval::NotNeeded),
        };
        match access {
            // A server's tool always needs permission: a toolbox that doesn't know it (the
            // trait's default) never lets it through unasked.
            Access::Ask { .. } | Access::Allow(Approval::NotNeeded) if name.starts_with(PREFIX) => {
                self.mcp.ask(name, arguments)
            }
            access => access,
        }
    }

    fn remember(&self, name: &str, arguments: &str) -> Result<(), String> {
        match &self.local {
            Some(local) => local.remember(name, arguments),
            None => Err("there are no rules to keep it in".into()),
        }
    }

    fn write(&self, path: &str, expected: Option<&str>, content: &str) -> Result<(), String> {
        match &self.local {
            Some(local) => local.write(path, expected, content),
            None => Err(format!("`{path}` can't be written: no project folder is open")),
        }
    }

    fn repo_diff(&self) -> Result<RepoDiff, String> {
        match &self.local {
            Some(local) => local.repo_diff(),
            None => Err("no project folder is open".into()),
        }
    }

    fn branches(&self) -> Result<Vec<krampsta_agent::Branch>, String> {
        self.local.as_ref().ok_or_else(no_folder)?.branches()
    }

    fn switch_branch(&self, branch: &str) -> Result<(), String> {
        self.local.as_ref().ok_or_else(no_folder)?.switch_branch(branch)
    }

    fn add_worktree(&self, branch: &str) -> Result<std::path::PathBuf, String> {
        self.local.as_ref().ok_or_else(no_folder)?.add_worktree(branch)
    }

    fn remove_worktree(&self, delete_branch: bool) -> Result<Option<String>, String> {
        self.local.as_ref().ok_or_else(no_folder)?.remove_worktree(delete_branch)
    }

    fn commit_context(&self) -> Result<String, String> {
        self.local.as_ref().ok_or_else(no_folder)?.commit_context()
    }

    fn commit(&self, message: &str) -> Result<String, String> {
        self.local.as_ref().ok_or_else(no_folder)?.commit(message)
    }

    fn history(&self, limit: usize) -> Result<krampsta_agent::CommitLog, String> {
        self.local.as_ref().ok_or_else(no_folder)?.history(limit)
    }

    fn commit_diff(&self, hash: &str) -> Result<krampsta_agent::RepoDiff, String> {
        self.local.as_ref().ok_or_else(no_folder)?.commit_diff(hash)
    }

    fn file_versions(&self, path: &str) -> Result<krampsta_agent::FileVersions, String> {
        self.local.as_ref().ok_or_else(no_folder)?.file_versions(path)
    }

    fn read_doc(&self, path: &str) -> Result<String, String> {
        self.local.as_ref().ok_or_else(no_folder)?.read_doc(path)
    }

    fn fetch_skill(&self, url: &str) -> Result<krampsta_agent::FetchedSkill, String> {
        self.local.as_ref().ok_or_else(no_folder)?.fetch_skill(url)
    }

    fn install_skill(&self, skill: &krampsta_agent::FetchedSkill) -> Result<(), String> {
        self.local.as_ref().ok_or_else(no_folder)?.install_skill(skill)
    }

    fn module_graph(&self) -> Result<krampsta_agent::ModuleGraph, String> {
        self.local.as_ref().ok_or_else(no_folder)?.module_graph()
    }

    fn git_action(&self, action: &krampsta_agent::GitAction) -> Result<String, String> {
        self.local.as_ref().ok_or_else(no_folder)?.git_action(action)
    }

    fn files(&self) -> Result<ProjectFiles, String> {
        match &self.local {
            Some(local) => local.files(),
            None => Err("no project folder is open".into()),
        }
    }

    fn watch(&self, changed: krampsta_agent::Notifier) -> Result<Option<krampsta_agent::Watch>, String> {
        self.local.as_ref().map_or(Ok(None), |local| local.watch(changed))
    }

    fn restore(&self, path: &str, expected: &str, content: Option<&str>) -> Result<(), String> {
        match &self.local {
            Some(local) => local.restore(path, expected, content),
            None => Err(format!("`{path}` can't be put back: no project folder is open")),
        }
    }

    fn set_pending(&self, path: &str, content: Option<Arc<str>>) {
        if let Some(local) = &self.local {
            local.set_pending(path, content);
        }
    }
}

/// Why a call that needs the project folder can't run without one.
fn no_folder() -> String {
    "no project folder is open".into()
}
