//! The tools an agent may call, as engines see them: their specs (sent to the provider) and a
//! [`Toolbox`] that runs them. The tools themselves live elsewhere (`krampsta-tools`).

use std::sync::Arc;

use krampsta_core::{FileChange, ToolImage};
use tokio_util::sync::CancellationToken;

/// One tool, as a provider's tool-calling API describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    /// The name the model calls it by (`read_file`).
    pub name: String,
    /// What it does and when to use it, for the model.
    pub description: String,
    /// The JSON Schema of its arguments (an `object`).
    pub parameters: serde_json::Value,
}

/// What a call returns: the text for the model and, for a tool that edits, the change it
/// proposes (shown for review, never written by the tool).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutput {
    pub text: String,
    pub change: Option<FileChange>,
    /// A picture for the model (see [`ToolImage`]).
    pub image: Option<ToolImage>,
}

impl From<String> for ToolOutput {
    fn from(text: String) -> Self {
        ToolOutput { text, change: None, image: None }
    }
}

/// The project's files, as [`Toolbox::files`] lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectFiles {
    pub paths: Vec<String>,
    /// Each path's size in bytes, in the same order (0 for a file not on disk yet); empty when
    /// not known.
    pub sizes: Vec<u64>,
    /// The list stopped at its cap: there are more.
    pub truncated: bool,
}

/// Which project file uses which, as [`Toolbox::module_graph`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModuleGraph {
    /// The files in an edge, sorted.
    pub files: Vec<String>,
    /// `(user, used)`, as indices into `files`.
    pub edges: Vec<(u32, u32)>,
    /// Not every source was read (too many).
    pub truncated: bool,
}

/// A file's two versions, as [`Toolbox::file_versions`] reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileVersions {
    /// What the last commit holds; `None` if it doesn't have the file (new, untracked).
    pub before: Option<Arc<[u8]>>,
    /// What the folder holds; `None` if the file was deleted.
    pub after: Option<Arc<[u8]>>,
}

/// One file that differs from the repository's last commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoChange {
    /// Relative to the project folder, with `/`.
    pub path: String,
    /// What the last commit holds; `None` for a file it doesn't have (new, untracked).
    pub before: Option<Arc<str>>,
    /// What the folder holds; `None` for a deleted file.
    pub after: Option<Arc<str>>,
}

/// What differs from the repository's last commit, as [`Toolbox::repo_diff`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RepoDiff {
    pub changes: Vec<RepoChange>,
    /// Changed files shown by name only: binary, or too big to compare.
    pub skipped: Vec<String>,
    /// It stopped at its cap: more files changed.
    pub truncated: bool,
}

/// What a name on a commit is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    /// The local branch checked out (`HEAD -> main`).
    Head,
    Branch,
    /// A remote's branch (`origin/main`).
    Remote,
    Tag,
}

/// A branch or tag that points at a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRef {
    pub name: String,
    pub kind: RefKind,
}

/// One commit of the repository's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub hash: String,
    /// First the parent it was made on; more for a merge, none for the first commit.
    pub parents: Vec<String>,
    pub author: String,
    /// When it was authored, in seconds since 1970 (UTC).
    pub time: i64,
    pub subject: String,
    pub refs: Vec<CommitRef>,
}

impl Commit {
    /// The first seven characters of the hash, as Git shows it.
    pub fn short(&self) -> &str {
        self.hash.get(..7).unwrap_or(&self.hash)
    }
}

/// Something done to the repository from the "Git" view's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitAction {
    /// Reads what every remote has (changes nothing here).
    Fetch,
    /// Brings the branch up to its upstream, only if that needs no merge.
    Pull,
    /// Sends the branch to its upstream (or to the remote, setting it as the upstream).
    Push,
    /// Checks this commit out, detached.
    Checkout(String),
    /// Applies what this commit changed on top of the branch, as a new commit.
    CherryPick(String),
    /// Undoes what this commit changed, as a new commit.
    Revert(String),
}

/// The repository's history, newest first and every commit after its children, as
/// [`Toolbox::history`] reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitLog {
    pub commits: Vec<Commit>,
    /// It stopped at its cap: older commits exist.
    pub truncated: bool,
}

/// A local branch of the project's repository, as [`Toolbox::branches`] lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// Checked out in the project folder.
    pub current: bool,
    /// Checked out in another worktree, so it can't be checked out here.
    pub elsewhere: bool,
}

/// Whether a call may run, as the permission rules say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Access {
    /// It runs, permitted as `Approval` says.
    Allow(Approval),
    /// The user decides; `what` is what they are shown (the command line).
    Ask { what: String },
    /// A rule forbids it; the reason goes to the model.
    Deny(String),
}

/// How a call came to be permitted, for the record of what ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Approval {
    /// The tool needs no permission (it only reads, or only proposes).
    NotNeeded,
    /// An `allow` rule matched (the rule as written).
    Rule(String),
    /// The user allowed this call.
    Once,
    /// The user allowed it from now on.
    Always,
    /// The session runs in yolo mode, which allows whatever would ask (never what a rule denies).
    Yolo,
}

/// The user's answer to a call that asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Deny,
    Once,
    Always,
    /// Allowed by the session's yolo mode, not by the user looking at it.
    Yolo,
}

/// What a running call gets besides its arguments.
pub struct Call<'a> {
    /// The session it belongs to: what a tool keeps for a call (a command's whole output) stays
    /// that session's.
    pub session: krampsta_core::SessionId,
    /// Cancelled when the user stops the run; long calls check it and stop.
    pub cancel: &'a CancellationToken,
    pub approval: &'a Approval,
    /// Shows output as it is produced (a command's), before the call returns. Each piece is
    /// appended to what came before.
    pub output: &'a (dyn Fn(&str) + Send + Sync),
}

/// A skill the project offers: its name, what it is for, and its guide (a path in the project).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillRef {
    pub name: String,
    pub description: String,
    pub path: String,
}

/// A folder being watched ([`Toolbox::watch`]): the watching stops when this is dropped.
pub struct Watch(#[expect(dead_code, reason = "held only so its drop ends the watching")] Box<dyn Send>);

impl Watch {
    /// Watching that lasts as long as `guard` does: dropping the `Watch` drops it.
    pub fn new(guard: impl Send + 'static) -> Self {
        Watch(Box::new(guard))
    }
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watch")
    }
}

/// Runs tools. Calls block (file I/O, processes): the host runs them on a blocking thread, never
/// on the async workers or the UI thread.
pub trait Toolbox: Send + Sync + 'static {
    /// Every tool it offers, built once.
    fn specs(&self) -> Arc<[ToolSpec]>;

    /// What the project tells the agent (its `AGENTS.md`, the skills it offers), read when it
    /// was opened, for the model's instructions. Text only: it grants no permission. Cheap: no
    /// I/O. A toolbox that wraps another passes its guidance on.
    fn guidance(&self) -> Option<Arc<str>> {
        None
    }

    /// The skills the project offers (`.agents/skills`), by name, read when it was opened: for
    /// the composer's `/` list. Cheap: no I/O. A toolbox that wraps another passes them on.
    fn skills(&self) -> Arc<[SkillRef]> {
        Arc::from([])
    }

    /// Runs `name` with its JSON `arguments`. `Err` is a readable reason, which the model also
    /// gets (marked as an error) so it can try otherwise.
    fn run(&self, name: &str, arguments: &str, call: &Call<'_>) -> Result<ToolOutput, String>;

    /// Whether `name` may run with `arguments`, before it does. Cheap: no I/O.
    fn check(&self, name: &str, arguments: &str) -> Access {
        let _ = (name, arguments);
        Access::Allow(Approval::NotNeeded)
    }

    /// The user allowed this call from now on: keep a rule for it. May block (it saves a file).
    fn remember(&self, name: &str, arguments: &str) -> Result<(), String> {
        let _ = (name, arguments);
        Ok(())
    }

    /// Writes `content` to `path` (relative to the project) if the file still holds `expected`
    /// (`None`: it must not exist), so an accepted change never clobbers an edit made since.
    fn write(&self, path: &str, expected: Option<&str>, content: &str) -> Result<(), String> {
        let _ = (expected, content);
        Err(format!("`{path}` can't be written: these tools only read"))
    }

    /// Puts `path` back as it was before Krampsta wrote it (a rewind): `content`, or gone when
    /// `None` (Krampsta created it), if it still holds `expected`, what Krampsta last wrote.
    fn restore(&self, path: &str, expected: &str, content: Option<&str>) -> Result<(), String> {
        let _ = (expected, content);
        Err(format!("`{path}` can't be put back: these tools only read"))
    }

    /// What the agent's next edits and reads of `path` build on: the change still proposed for
    /// it, or the file on disk (`None`) once the change is accepted or rejected.
    fn set_pending(&self, path: &str, content: Option<Arc<str>>) {
        let _ = (path, content);
    }

    /// Every file in the project, as the file tree shows it (relative paths with `/`, what
    /// `.gitignore` leaves out left out, new files still only proposed included). Blocking:
    /// the host calls it on a blocking thread.
    fn files(&self) -> Result<ProjectFiles, String> {
        Err("no project folder is open".into())
    }

    /// Calls `changed` (from another thread) after files of the project change on disk, by
    /// whoever changed them: a burst of changes calls it once, and what [`files`](Self::files)
    /// leaves out (`.gitignore`, `.git`) never does. Until the returned [`Watch`] is dropped.
    /// `None`: these tools can't watch. Cheap: the watching starts on a thread of its own.
    fn watch(&self, changed: crate::Notifier) -> Result<Option<Watch>, String> {
        let _ = changed;
        Ok(None)
    }

    /// What differs from the repository's last commit (`HEAD`): staged and unstaged changes and
    /// untracked files. Blocking: the host calls it on a blocking thread.
    fn repo_diff(&self) -> Result<RepoDiff, String> {
        Err("no project folder is open".into())
    }

    /// The repository's local branches, by name. Blocking, as `repo_diff`.
    fn branches(&self) -> Result<Vec<Branch>, String> {
        Err("no project folder is open".into())
    }

    /// Checks `branch` out in the project folder; Git refuses when that would lose uncommitted
    /// changes. Blocking, as `repo_diff`.
    fn switch_branch(&self, branch: &str) -> Result<(), String> {
        let _ = branch;
        Err("no project folder is open".into())
    }

    /// Makes a worktree for a new branch `branch`, started from what the project folder has
    /// checked out, beside the repository; the project's folder in it. Blocking, as `repo_diff`.
    fn add_worktree(&self, branch: &str) -> Result<std::path::PathBuf, String> {
        let _ = branch;
        Err("no project folder is open".into())
    }

    /// Removes the worktree the project folder is in (Git refuses while it holds changes not
    /// committed) and, with `delete_branch`, its branch if merged; a note when something stays.
    /// Blocking, as `repo_diff`.
    fn remove_worktree(&self, delete_branch: bool) -> Result<Option<String>, String> {
        let _ = delete_branch;
        Err("no project folder is open".into())
    }

    /// What the agent reads to propose a commit message: the project's uncommitted changes as a
    /// unified diff (capped), the new files' names and the last commits' subjects. Blocking, as
    /// `repo_diff`.
    fn commit_context(&self) -> Result<String, String> {
        Err("no project folder is open".into())
    }

    /// The repository's commits, of every branch and tag, at most `limit`, newest first with every
    /// commit after its children (so a graph can be drawn). Blocking, as `repo_diff`.
    fn history(&self, limit: usize) -> Result<CommitLog, String> {
        let _ = limit;
        Err("no project folder is open".into())
    }

    /// Does `action` to the repository; what happened, in a line. Blocking, as `repo_diff`.
    fn git_action(&self, action: &GitAction) -> Result<String, String> {
        let _ = action;
        Err("no project folder is open".into())
    }

    /// What commit `hash` changed, against its first parent (paths from the repository's root),
    /// capped as `repo_diff`. Blocking, as `repo_diff`.
    fn commit_diff(&self, hash: &str) -> Result<RepoDiff, String> {
        let _ = hash;
        Err("no project folder is open".into())
    }

    /// Both versions of file `path` (from the project folder): what the last commit holds and
    /// what the folder holds, as bytes, to compare a binary file such as an image. Blocking, as
    /// `repo_diff`.
    fn file_versions(&self, path: &str) -> Result<FileVersions, String> {
        let _ = path;
        Err("no project folder is open".into())
    }

    /// The text of Markdown document `path` of the project, for a skill's guide in the Skills
    /// view. Blocking, as `repo_diff`.
    fn read_doc(&self, path: &str) -> Result<String, String> {
        let _ = path;
        Err("no project folder is open".into())
    }

    /// Which of the project's source files uses which. Blocking, as `repo_diff`.
    fn module_graph(&self) -> Result<ModuleGraph, String> {
        Err("no project folder is open".into())
    }

    /// Commits everything that differs in the project folder, new files too, with `message`;
    /// the new commit's short hash and subject. Blocking, as `repo_diff`.
    fn commit(&self, message: &str) -> Result<String, String> {
        let _ = message;
        Err("no project folder is open".into())
    }

    /// Fetches the skill at `url` (a folder of a GitHub repository) to show the person, writing
    /// nothing. Blocking (the network), as `repo_diff`.
    fn fetch_skill(&self, url: &str) -> Result<crate::FetchedSkill, String> {
        let _ = url;
        Err("no project folder is open".into())
    }

    /// Writes `skill` in its folder of the project (never over one that exists) and lists the
    /// project's skills again, so the composer and the agent see it. Blocking, as `repo_diff`.
    fn install_skill(&self, skill: &crate::FetchedSkill) -> Result<(), String> {
        let _ = skill;
        Err("no project folder is open".into())
    }
}
