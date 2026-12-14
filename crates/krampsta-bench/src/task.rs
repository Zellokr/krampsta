//! A task: a small project, what is asked of the agent, and a check it never sees.
//!
//! `bench/tasks/<name>/` holds `task.json`, `project/` (what the agent gets), `check/` (files put
//! over its work before the check runs) and `solution/` (files that solve it, to test the check).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;

use crate::BenchError;

/// The longest a check may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(300);
/// The longest getting a project ready may take: it builds all it depends on.
const PREPARE_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// What building leaves in a project, which is nobody's change.
const BUILT: &str = "target";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    /// What it measures, for people.
    pub about: String,
    pub prompt: String,
    /// A command to run over the project before the agent gets it, such as building what it depends
    /// on when that takes minutes. None of it counts as the agent's time.
    #[serde(default)]
    pub prepare: Vec<String>,
    /// The command that tells right from wrong: it must exit with 0.
    #[serde(default)]
    pub check: Vec<String>,
    /// Alternative to a command: exact key=value lines, without changing the project.
    #[serde(default)]
    pub answer: BTreeMap<String, String>,
    /// Where changes belong (a file, or a folder ending in `/`). Others are reported.
    pub may_change: Vec<String>,
    /// Files that must end as they were: changing one fails the task.
    #[serde(default)]
    pub must_keep: Vec<String>,
}

#[derive(Debug)]
pub struct Task {
    pub name: String,
    pub spec: Spec,
    folder: PathBuf,
}

/// How a project ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    pub check_passed: bool,
    pub format_ok: Option<bool>,
    pub fields: BTreeMap<String, bool>,
    /// Every file that isn't as it was given, sorted.
    pub changed: Vec<String>,
    /// Those that had to stay.
    pub broke: Vec<String>,
    /// Those outside where the change belongs.
    pub strays: Vec<String>,
}

impl Verdict {
    pub fn is_right(&self) -> bool {
        self.check_passed && self.broke.is_empty()
    }
}

impl Task {
    /// The task in `folder`, named as it.
    pub fn open(folder: &Path) -> Result<Task, BenchError> {
        let file = folder.join("task.json");
        let text = std::fs::read_to_string(&file).map_err(|e| BenchError::file(&file, e))?;
        let mut spec: Spec = serde_json::from_str(&text).map_err(|e| BenchError::file(&file, e))?;
        if spec.check.is_empty() == spec.answer.is_empty() {
            return Err(BenchError::file(&file, "provide exactly one of `check` or `answer`"));
        }
        if spec.answer.get("bytes").is_some_and(|v| v == "$bytes") {
            let size: usize = files(&folder.join("project"))?.values().map(Vec::len).sum();
            spec.answer.insert("bytes".into(), size.to_string());
        }
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Task { name, spec, folder: folder.to_owned() })
    }

    /// The names of the tasks in `folder`.
    pub fn names(folder: &Path) -> Result<BTreeSet<String>, BenchError> {
        let mut names = BTreeSet::new();
        for entry in std::fs::read_dir(folder).map_err(|e| BenchError::file(folder, e))? {
            let entry = entry.map_err(|e| BenchError::file(folder, e))?;
            if entry.path().join("task.json").is_file() {
                names.insert(entry.file_name().to_string_lossy().into_owned());
            }
        }
        Ok(names)
    }

    /// Puts the project, as the agent gets it, in `root`.
    pub fn lay_out(&self, root: &Path) -> Result<(), BenchError> {
        copy(&self.folder.join("project"), root)
    }

    /// Gets the project in `root` ready to work on, if the task says how.
    pub fn prepare(&self, root: &Path) -> Result<(), BenchError> {
        let command = &self.spec.prepare;
        if command.is_empty() || passes(command, root, PREPARE_TIMEOUT)? {
            return Ok(());
        }
        Err(BenchError::Prepare(command.join(" ")))
    }

    /// Puts the reference solution over the project in `root`.
    pub fn solve(&self, root: &Path) -> Result<(), BenchError> {
        copy(&self.folder.join("solution"), root)
    }

    /// Judges the work in `root`. The check's own files go over it, so judge it last.
    pub fn judge(&self, root: &Path) -> Result<Verdict, BenchError> {
        self.judge_reply(root, "")
    }

    pub fn judge_reply(&self, root: &Path, reply: &str) -> Result<Verdict, BenchError> {
        let given = files(&self.folder.join("project"))?;
        let now = files(root)?;
        let names: BTreeSet<&String> = given.keys().chain(now.keys()).collect();
        let changed: Vec<String> = names.into_iter().filter(|n| given.get(*n) != now.get(*n)).cloned().collect();
        let broke = changed.iter().filter(|f| within(&self.spec.must_keep, f)).cloned().collect();
        let strays = changed.iter().filter(|f| !within(&self.spec.may_change, f)).cloned().collect();
        let mut fields = BTreeMap::new();
        let mut format_ok = None;
        let check_passed = if self.spec.answer.is_empty() {
            copy(&self.folder.join("check"), root)?;
            passes(&self.spec.check, root, CHECK_TIMEOUT)?
        } else {
            let mut valid = true;
            for line in reply.lines().map(str::trim).filter(|s| !s.is_empty()) {
                let Some((key, value)) = line.split_once('=') else {
                    valid = false;
                    continue;
                };
                let key = key.trim();
                if let Some(expected) = self.spec.answer.get(key) {
                    let value = value.trim();
                    if fields.insert(key.to_owned(), value == expected).is_some() {
                        fields.insert(key.to_owned(), false);
                        valid = false;
                    }
                    valid &= !value.is_empty();
                } else {
                    valid = false;
                }
            }
            format_ok = Some(valid && fields.len() == self.spec.answer.len());
            for key in self.spec.answer.keys() {
                fields.entry(key.clone()).or_insert(false);
            }
            changed.is_empty() && valid && fields.values().all(|v| *v)
        };
        Ok(Verdict { check_passed, format_ok, fields, changed, broke, strays })
    }
}

/// Whether `list` names `file`, or a folder it is in.
fn within(list: &[String], file: &str) -> bool {
    list.iter().any(|at| at == file || (at.ends_with('/') && file.starts_with(at.as_str())))
}

/// Whether `command` exits with 0 in `root` before `timeout`.
fn passes(command: &[String], root: &Path, timeout: Duration) -> Result<bool, BenchError> {
    let failed = |e: std::io::Error| BenchError::Check(format!("{}: {e}", command.join(" ")));
    let (program, args) = command.split_first().ok_or_else(|| BenchError::Check("no command".into()))?;
    let mut child = Command::new(program)
        .args(args)
        .current_dir(root)
        // Its own, whatever the bench itself is built with.
        .env("CARGO_TARGET_DIR", root.join(BUILT))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(failed)? {
            return Ok(status.success());
        }
        if started.elapsed() > timeout {
            // Work that never ends is wrong work.
            child.kill().and_then(|()| child.wait()).map_err(failed)?;
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Every file under `root` by its path from it, with `/`, but for what building leaves.
fn files(root: &Path) -> Result<BTreeMap<String, Vec<u8>>, BenchError> {
    let mut found = BTreeMap::new();
    let mut folders = vec![(root.to_owned(), String::new())];
    while let Some((folder, prefix)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).map_err(|e| BenchError::file(&folder, e))? {
            let entry = entry.map_err(|e| BenchError::file(&folder, e))?;
            let path = entry.path();
            let shown = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if shown == BUILT {
                continue;
            }
            if entry.file_type().map_err(|e| BenchError::file(&path, e))?.is_dir() {
                folders.push((path, format!("{shown}/")));
            } else {
                found.insert(shown, std::fs::read(&path).map_err(|e| BenchError::file(&path, e))?);
            }
        }
    }
    Ok(found)
}

/// Copies what is in `from` over `to`, folders included.
fn copy(from: &Path, to: &Path) -> Result<(), BenchError> {
    std::fs::create_dir_all(to).map_err(|e| BenchError::file(to, e))?;
    for entry in std::fs::read_dir(from).map_err(|e| BenchError::file(from, e))? {
        let entry = entry.map_err(|e| BenchError::file(from, e))?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type().map_err(|e| BenchError::file(&source, e))?.is_dir() {
            copy(&source, &target)?;
        } else {
            std::fs::copy(&source, &target).map_err(|e| BenchError::file(&source, e))?;
            // Windows copies its date too, and Cargo doesn't build again what is older than its last build.
            let copied = std::fs::OpenOptions::new().write(true).open(&target);
            copied.and_then(|f| f.set_modified(SystemTime::now())).map_err(|e| BenchError::file(&target, e))?;
        }
    }
    Ok(())
}
