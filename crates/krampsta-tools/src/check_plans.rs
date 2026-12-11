//! The checks a project declares for `run_checks`, in a file it versions: named plans (a quick one
//! while working, a full one before finishing), each a list of steps, and which one runs by
//! default. A plan only proposes commands: the rules and the user still decide whether each runs.
//!
//! ```json
//! {
//!   "default": "full",
//!   "plans": {
//!     "quick": [{"name": "check", "command": "cargo check --workspace"}],
//!     "full": [{"name": "fmt", "command": "cargo fmt --all -- --check"}, …]
//!   }
//! }
//! ```
//!
//! A step may also say `"windows"`: the command to run there in place of `command`, for one that
//! only works in `sh` (Krampsta runs commands in PowerShell on Windows).

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::project::Project;

/// Where a project declares its plans, from its root.
pub const FILE: &str = ".krampsta/checks.json";
/// The most steps one call (or plan) runs.
pub const MAX_STEPS: usize = 10;
/// The most bytes the file may take: it is a few plans, not data.
const MAX_BYTES: u64 = 64 * 1024;

/// A step, checked: its name and its command.
pub type NamedStep = (String, String);

/// A step as written: in a plan, or passed by the model.
#[derive(Deserialize)]
pub struct StepArg {
    pub name: String,
    pub command: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    default: Option<String>,
    plans: BTreeMap<String, Vec<PlanStep>>,
}

/// A step as a plan writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanStep {
    name: String,
    command: String,
    /// What runs on Windows in place of `command`.
    #[serde(default)]
    windows: Option<String>,
}

/// A plan's steps for one system, each command checked whichever system it is for.
fn for_system(list: &[PlanStep], windows: bool) -> Result<Vec<NamedStep>, String> {
    let chosen: Vec<StepArg> = list
        .iter()
        .map(|s| {
            if let Some(other) = &s.windows {
                step(&s.name, other).map_err(|e| format!("{e} (its windows command)"))?;
            }
            let command = s.windows.as_ref().filter(|_| windows).unwrap_or(&s.command);
            Ok(StepArg { name: s.name.clone(), command: command.clone() })
        })
        .collect::<Result<_, String>>()?;
    steps(&chosen)
}

/// A project's plans, each step checked.
#[derive(Debug, PartialEq, Eq)]
pub struct Plans {
    pub default: Option<String>,
    pub plans: BTreeMap<String, Vec<NamedStep>>,
}

impl Plans {
    /// The plan `wanted`, else the default, else the only one: its name and steps.
    pub fn pick(&self, wanted: Option<&str>) -> Result<(&str, &[NamedStep]), String> {
        let names = || self.plans.keys().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
        let name = match (wanted, self.default.as_deref()) {
            (Some(name), _) | (None, Some(name)) => name,
            (None, None) if self.plans.len() == 1 => self.plans.keys().next().map_or("", String::as_str),
            (None, None) => {
                return Err(format!("{FILE} declares several plans and no default: pass a plan ({})", names()));
            }
        };
        match self.plans.get_key_value(name) {
            Some((name, steps)) => Ok((name.as_str(), steps.as_slice())),
            None => Err(format!("{FILE} has no plan named `{name}`; its plans: {}", names())),
        }
    }
}

/// A step's name and command, trimmed, or why they can't be one: the name goes in the report's
/// lines, so it is short and holds no ": ", and the command is one line.
pub fn step(name: &str, command: &str) -> Result<NamedStep, String> {
    let (name, command) = (name.trim(), command.trim());
    if name.is_empty() || name.len() > 40 || name.contains(": ") || name.contains('\n') {
        return Err(format!("`{name}` isn't a step name: one short line without \": \""));
    }
    if command.is_empty() || command.contains('\n') {
        return Err(format!("step `{name}` needs a command on one line"));
    }
    Ok((name.to_owned(), command.to_owned()))
}

/// Up to [`MAX_STEPS`] steps, each checked.
pub fn steps(list: &[StepArg]) -> Result<Vec<NamedStep>, String> {
    if list.is_empty() {
        return Err("a plan needs at least one step".into());
    }
    if list.len() > MAX_STEPS {
        return Err(format!("at most {MAX_STEPS} steps"));
    }
    list.iter().map(|s| step(&s.name, &s.command)).collect()
}

/// The project's plans, from the file on disk (never a proposed edit to it); `None` without one.
pub fn load(project: &Project) -> Result<Option<Plans>, String> {
    load_for(project, cfg!(windows))
}

/// [`load`], with the commands for Windows or for the rest.
fn load_for(project: &Project, windows: bool) -> Result<Option<Plans>, String> {
    let path = project.root().join(FILE);
    let Ok(meta) = std::fs::metadata(&path) else { return Ok(None) };
    if meta.len() > MAX_BYTES {
        return Err(format!("{FILE} is too big to be a list of plans"));
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{FILE} couldn't be read: {e}"))?;
    let file: File = serde_json::from_str(&text).map_err(|e| format!("{FILE} isn't a list of plans: {e}"))?;
    if file.plans.is_empty() {
        return Err(format!("{FILE} declares no plans"));
    }
    let mut plans = BTreeMap::new();
    for (name, list) in &file.plans {
        let steps = for_system(list, windows).map_err(|e| format!("plan `{name}` in {FILE}: {e}"))?;
        plans.insert(name.clone(), steps);
    }
    let plans = Plans { default: file.default, plans };
    if let Some(default) = &plans.default
        && !plans.plans.contains_key(default)
    {
        return Err(format!("{FILE} names `{default}` as the default, but has no plan by that name"));
    }
    Ok(Some(plans))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(file: Option<&str>) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = file {
            std::fs::create_dir_all(dir.path().join(".krampsta")).unwrap();
            std::fs::write(dir.path().join(FILE), text).unwrap();
        }
        let project = Project::open(dir.path()).unwrap();
        (dir, project)
    }

    const TWO: &str = r#"{"default": "full", "plans": {
        "quick": [{"name": "check", "command": "cargo check"}],
        "full": [{"name": "fmt", "command": "cargo fmt --check"}, {"name": "test", "command": "cargo test"}]
    }}"#;

    #[test]
    fn plans_load_and_the_default_or_a_named_one_is_picked() {
        let (_d, p) = project(Some(TWO));
        let plans = load(&p).unwrap().unwrap();
        let (name, steps) = plans.pick(None).unwrap();
        assert_eq!((name, steps.len()), ("full", 2));
        assert_eq!(plans.pick(Some("quick")).unwrap().1, [("check".to_owned(), "cargo check".to_owned())]);
        assert_eq!(
            plans.pick(Some("nightly")).unwrap_err(),
            format!("{FILE} has no plan named `nightly`; its plans: `full`, `quick`")
        );
    }

    #[test]
    fn no_file_is_no_plans_and_a_bad_one_says_what_is_wrong() {
        let (_d, none) = project(None);
        assert_eq!(load(&none).unwrap(), None);
        let bad = |text: &str| {
            let (_d, p) = project(Some(text));
            load(&p).unwrap_err()
        };
        assert!(bad("{").contains("isn't a list of plans"));
        assert!(bad(r#"{"plans": {}}"#).contains("declares no plans"));
        assert!(bad(r#"{"plans": {"a": []}}"#).contains("plan `a`"));
        assert!(bad(r#"{"plans": {"a": [{"name": "x: y", "command": "z"}]}}"#).contains("isn't a step name"));
        assert!(bad(r#"{"default": "b", "plans": {"a": [{"name": "x", "command": "z"}]}}"#).contains("default"));
        assert!(bad(r#"{"plan": {}}"#).contains("isn't a list of plans"), "a misspelt key isn't ignored");
    }

    #[test]
    fn krampstas_own_plans_load_and_the_full_one_is_what_agents_md_asks_for() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let project = Project::open(&root).unwrap();
        let plans = load_for(&project, false).unwrap().expect("Krampsta declares its plans");
        let (name, steps) = plans.pick(None).unwrap();
        let names: Vec<&str> = steps.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!((name, names.as_slice()), ("full", ["fmt", "check", "clippy", "test", "snapshots"].as_slice()));
        let agents = std::fs::read_to_string(root.join("AGENTS.md")).unwrap();
        for (_, command) in steps {
            assert!(agents.contains(command.as_str()), "AGENTS.md names `{command}`");
        }
        // On Windows, the snapshots go through Git's bash, not WSL's, and nothing else changes.
        let windows = load_for(&project, true).unwrap().unwrap();
        let (_, there) = windows.pick(None).unwrap();
        for ((name, here), (_, there)) in steps.iter().zip(there) {
            match name.as_str() {
                "snapshots" => {
                    assert!(there.contains("Git\\bin\\bash.exe") && there.ends_with("scripts/snapshots.sh"), "{there}")
                }
                _ => assert_eq!(here, there),
            }
        }
    }

    #[test]
    fn a_step_s_windows_command_runs_there_and_is_checked_everywhere() {
        let file = r#"{"plans": {"only": [{"name": "snap", "command": "bash s.sh", "windows": "& git-bash s.sh"}]}}"#;
        let (_d, p) = project(Some(file));
        let command = |windows| load_for(&p, windows).unwrap().unwrap().plans["only"][0].1.clone();
        assert_eq!((command(false).as_str(), command(true).as_str()), ("bash s.sh", "& git-bash s.sh"));

        let broken = r#"{"plans": {"only": [{"name": "snap", "command": "bash s.sh", "windows": "a\nb"}]}}"#;
        let (_d, p) = project(Some(broken));
        let why = load_for(&p, false).unwrap_err();
        assert!(why.contains("needs a command on one line (its windows command)"), "{why}");
        let typo = r#"{"plans": {"only": [{"name": "snap", "command": "x", "window": "y"}]}}"#;
        let (_d, p) = project(Some(typo));
        assert!(load(&p).unwrap_err().contains("unknown field `window`"));
    }

    #[test]
    fn several_plans_without_a_default_ask_which() {
        let (_d, p) =
            project(Some(r#"{"plans": {"a": [{"name": "x", "command": "y"}], "b": [{"name": "x", "command": "y"}]}}"#));
        assert!(load(&p).unwrap().unwrap().pick(None).unwrap_err().contains("pass a plan (`a`, `b`)"));
        let (_d, one) = project(Some(r#"{"plans": {"only": [{"name": "x", "command": "y"}]}}"#));
        assert_eq!(load(&one).unwrap().unwrap().pick(None).unwrap().0, "only");
    }
}
