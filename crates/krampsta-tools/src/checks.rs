//! `run_checks`: the project's checks (format, lint, tests…) one step at a time, each a command
//! run as `run_command` runs one (same rules, sandbox and `pending` copy), with how it ended, how
//! long it took and the lines of its output that say what is wrong. The steps are the model's, or
//! the ones the project's files suggest (Cargo, npm). A failed step skips the rest unless
//! `keep_going`. The report's format is `krampsta_agent::checks`, which the app reads back.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use krampsta_agent::checks::{Report, Status, Step};
use krampsta_agent::{Access, Approval, Call, ToolOutput, ToolSpec};
use serde::Deserialize;
use serde_json::json;

use crate::check_plans::{self, MAX_STEPS, NamedStep, StepArg};
use crate::command::{self, Outcome};
use crate::project::Project;
use crate::{Workspace, sandbox, snapshot};

pub use krampsta_agent::checks::TOOL;

/// The most diagnostic lines a step reports, and the longest one.
const MAX_DIAGNOSTICS: usize = 40;
const MAX_DIAGNOSTIC_CHARS: usize = 300;
/// A failed step with no line that looks like a diagnostic reports its last lines instead.
const TAIL_LINES: usize = 20;

#[derive(Deserialize)]
pub struct Args {
    #[serde(default)]
    steps: Vec<StepArg>,
    /// A plan the project declares (`check_plans`); its default without one.
    #[serde(default)]
    plan: Option<String>,
    #[serde(default)]
    pub pending: bool,
    #[serde(default)]
    keep_going: bool,
}

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "Check the project step by step (format, lint, tests…), each step a shell command run as \
            run_command runs one, with the same permission. The answer gives each step's status, duration and \
            the lines that say what is wrong, and the id of its whole output for command_output (warnings of \
            a step that passed, a test's full log); a failed step skips the rest unless keep_going. Without \
            steps,             it runs the plan the project declares in .krampsta/checks.json (its default, or the one you name \
            in plan), else what the project's files suggest (Cargo: fmt, clippy, test; npm: lint, \
            typecheck, test scripts); the report's Plan line says which. When it says the steps were only \
            detected and the project's instructions name other checks, those weren't run: pass them as \
            steps. Use it to check a change instead of running each check with run_command."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "steps": {
                    "type": "array", "maxItems": MAX_STEPS,
                    "description": "The steps, in order. Default: the project's plan, or what its files suggest.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string", "description": "A short name, such as fmt or test."},
                            "command": {"type": "string", "description": "The command, on one line."}
                        },
                        "required": ["name", "command"]
                    }
                },
                "plan": {"type": "string", "description": "A plan the project declares in .krampsta/checks.json, such as quick or full. Default: its default plan."},
                "pending": {"type": "boolean", "description": "Run on a temporary copy of the project with your proposed edits applied (not a sandbox). Default: false."},
                "keep_going": {"type": "boolean", "description": "Run every step even after one fails. Default: false."}
            }
        }),
    }
}

/// The steps a call runs, as (name, command), and where they came from, in words for the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Steps {
    list: Vec<NamedStep>,
    from: String,
}

/// The steps a call runs: its own, checked; else a plan the project declares (the one it names,
/// or the default); else what the project's files suggest.
fn steps(project: &Project, args: &Args) -> Result<Steps, String> {
    if !args.steps.is_empty() {
        if args.plan.is_some() {
            return Err("pass a plan or steps, not both".into());
        }
        return Ok(Steps { list: check_plans::steps(&args.steps)?, from: "the steps you passed".into() });
    }
    match check_plans::load(project)? {
        Some(plans) => {
            let (name, list) = plans.pick(args.plan.as_deref())?;
            let others: Vec<&str> = plans.plans.keys().map(String::as_str).filter(|n| *n != name).collect();
            let mut from = format!("{name}, from {}", check_plans::FILE);
            if !others.is_empty() {
                from.push_str(&format!(" (also: {})", others.join(", ")));
            }
            Ok(Steps { list: list.to_vec(), from })
        }
        None if args.plan.is_some() => {
            Err(format!("this project declares no plans in {}: pass steps instead", check_plans::FILE))
        }
        None => {
            let (list, file) = detected(project)?;
            let from = format!("detected from {file}; the project declares no plan in {}", check_plans::FILE);
            Ok(Steps { list, from })
        }
    }
}

/// What the project's own files say to run, and which file: Cargo's format, lint and tests, or the
/// npm scripts named for that.
fn detected(project: &Project) -> Result<(Vec<NamedStep>, &'static str), String> {
    let root = project.root();
    if root.join("Cargo.toml").is_file() {
        let steps = vec![
            ("fmt".into(), "cargo fmt --all -- --check".into()),
            ("clippy".into(), "cargo clippy --workspace --all-targets -- -D warnings".into()),
            ("test".into(), "cargo test --workspace".into()),
        ];
        return Ok((steps, "Cargo.toml"));
    }
    if let Ok(text) = std::fs::read_to_string(root.join("package.json")) {
        let package: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| format!("package.json isn't valid JSON: {e}"))?;
        let scripts = package.get("scripts").and_then(|s| s.as_object());
        let steps: Vec<(String, String)> = ["format:check", "lint", "typecheck", "test"]
            .into_iter()
            .filter(|name| scripts.is_some_and(|s| s.contains_key(*name)))
            .map(|name| (name.replace(':', "-"), format!("npm run {name}")))
            .collect();
        if !steps.is_empty() {
            return Ok((steps, "package.json"));
        }
    }
    Err("this project has no checks Krampsta knows (a Cargo.toml, or package.json scripts named lint, \
         typecheck or test): pass the steps from the project's instructions, or declare plans in .krampsta/checks.json"
        .into())
}

/// The lines that say what is wrong: errors and warnings with their places, failed tests and
/// panics; for a failed step with none, its last lines.
fn diagnostics(output: &str, failed: bool) -> Vec<String> {
    let telling = |line: &str| {
        let t = line.trim_start();
        let lower = t.to_ascii_lowercase();
        lower.starts_with("error")
            || lower.starts_with("warning")
            || t.starts_with("-->")
            || t.starts_with("FAILED")
            || t.starts_with("failures:")
            || t.starts_with("thread '")
            || t.starts_with("Diff in")
            || t.starts_with("test result: FAILED")
            || t.starts_with('✗')
            || t.starts_with('×')
            || lower.contains(": error")
            || lower.contains(" error ts")
    };
    let cut = |line: &str| {
        let line = line.trim_end();
        match line.char_indices().nth(MAX_DIAGNOSTIC_CHARS) {
            Some((at, _)) => format!("{}…", &line[..at]),
            None => line.to_owned(),
        }
    };
    let mut found: Vec<String> = output.lines().filter(|l| telling(l)).take(MAX_DIAGNOSTICS).map(cut).collect();
    if found.is_empty() && failed {
        let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
        found = lines[lines.len().saturating_sub(TAIL_LINES)..].iter().map(|l| cut(l)).collect();
    }
    if !failed {
        // A step that passed only reports its warnings.
        found.retain(|l| l.trim_start().to_ascii_lowercase().starts_with("warning"));
    }
    found
}

/// The steps each call was asked about, by its arguments, so that the call runs those, not
/// what a plan says by then (the file may change between the question and the answer).
#[derive(Default)]
pub(crate) struct Asked(Mutex<VecDeque<(String, Steps)>>);

/// Calls asked about and not run yet (denied, say) that are remembered.
const ASKED_MAX: usize = 16;

impl Asked {
    fn keep(&self, arguments: &str, steps: &Steps) {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.retain(|(a, _)| a != arguments);
        if asked.len() == ASKED_MAX {
            asked.pop_front();
        }
        asked.push_back((arguments.to_owned(), steps.clone()));
    }

    fn get(&self, arguments: &str) -> Option<Steps> {
        let asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        asked.iter().find(|(a, _)| a == arguments).map(|(_, s)| s.clone())
    }

    fn take(&self, arguments: &str) -> Option<Steps> {
        let mut asked = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = asked.iter().position(|(a, _)| a == arguments)?;
        asked.remove(at).map(|(_, s)| s)
    }
}

impl Workspace {
    /// Asks like `run_command`, for every command at once: denied if any is, allowed if all are.
    /// The steps it asked about are the ones the call runs.
    pub(crate) fn check_checks(&self, args: &Args, arguments: &str) -> Access {
        let Ok(steps) = steps(&self.project, args) else { return Access::Allow(Approval::NotNeeded) };
        self.asked_checks.keep(arguments, &steps);
        let (mut asking, mut allowed) = (Vec::new(), None);
        for (_, command) in &steps.list {
            match self.rules.check_command(command) {
                Access::Deny(why) => return Access::Deny(why),
                Access::Ask { .. } => asking.push(format!("`{command}`")),
                Access::Allow(approval) => {
                    allowed.get_or_insert(approval);
                }
            }
        }
        if asking.is_empty() {
            // Rules allowed each command: the log names the first.
            return Access::Allow(allowed.unwrap_or(Approval::NotNeeded));
        }
        let copy = if args.pending { " (pending edits)" } else { "" };
        Access::Ask { what: format!("run the checks{copy}:\n{}", asking.join("\n")) }
    }

    /// "Always": a rule for each command of the call.
    pub(crate) fn remember_checks(&self, args: &Args, arguments: &str) -> Result<(), String> {
        let steps = self.asked_checks.get(arguments).map_or_else(|| steps(&self.project, args), Ok);
        for (_, command) in steps.map(|s| s.list).unwrap_or_default() {
            self.rules.allow_command(&command)?;
        }
        Ok(())
    }

    pub(crate) fn run_checks(&self, args: &Args, arguments: &str, call: &Call<'_>) -> Result<ToolOutput, String> {
        let steps = match self.asked_checks.take(arguments) {
            Some(steps) => steps,
            None => steps(&self.project, args)?,
        };
        let snapshot = if args.pending {
            Some(snapshot::Snapshot::create(&self.project, &self.pending, call.cancel)?)
        } else {
            None
        };
        let project = snapshot.as_ref().map_or(&self.project, |s| &s.project);
        let target =
            snapshot.as_ref().map(|s| self.check_target.clone().unwrap_or_else(|| s.project.root().join("target")));
        let mut context = String::new();
        if let Some(s) = &snapshot {
            context =
                format!("Running on a temporary copy with {} pending file(s), not the project on disk.\n", s.edits);
            (call.output)(&context);
        }
        let sandbox = sandbox::Sandbox::for_command(project.root(), target.as_deref(), &self.rules.sandbox());
        let mut report = Report { plan: steps.from, steps: Vec::new() };
        let mut kept = false;
        let mut stop = false;
        for (name, command) in steps.list {
            if stop || call.cancel.is_cancelled() {
                report.steps.push(Step {
                    name,
                    command,
                    status: Status::Skipped,
                    millis: 0,
                    diagnostics: Vec::new(),
                    output: None,
                });
                continue;
            }
            (call.output)(&format!("\n▸ {name}: {command}\n"));
            let started = Instant::now();
            let one = command::Args::long(&command, args.pending);
            let (mut output, outcome, confinement) =
                command::run(project, &one, target.as_deref(), sandbox.as_ref(), call)?;
            let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.log(&command, args.pending, call.approval, &outcome.describe(), &confinement);
            let failed = outcome != Outcome::Exited(Some(0));
            // All of it (up to the cap), whether or not the model's copy left out its middle.
            let (text, cut) = output.whole.take().unwrap_or_else(|| (output.text(None), false));
            let diagnostics = diagnostics(&text, failed);
            // Kept for every step that printed something, passed or not, for `command_output`.
            let output = (!text.trim().is_empty()).then(|| self.outputs.keep(call.session, &command, text, cut));
            kept |= output.is_some();
            let status = if failed { Status::Failed(outcome.describe()) } else { Status::Passed };
            stop = failed && !args.keep_going;
            report.steps.push(Step { name, command, status, millis, diagnostics, output });
        }
        let passed = report.passed();
        let mut text = format!("{context}{}", report.render());
        if kept {
            text.push_str(&format!(
                "\n\n(Each step's whole output is kept: `{}` with the id after `output` reads or searches it.)",
                crate::outputs::TOOL
            ));
        }
        if passed { Ok(text.into()) } else { Err(text) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        for (path, text) in files {
            std::fs::write(dir.path().join(path), text).unwrap();
        }
        let project = Project::open(dir.path()).unwrap();
        (dir, project)
    }

    fn args(json: &str) -> Args {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn steps_run_in_order_ask_once_for_all_and_a_failure_skips_the_rest() {
        use krampsta_agent::{CancellationToken, Toolbox as _};
        let (dir, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let tools = Workspace::open_with(dir.path(), Some(config.path().to_owned())).unwrap();
        let call = r#"{"steps": [
            {"name": "first", "command": "echo fine"},
            {"name": "broken", "command": "echo 'error: the thing is broken'; exit 3"},
            {"name": "last", "command": "echo never"}
        ]}"#;
        let asked = tools.check(TOOL, call);
        assert_eq!(
            asked,
            Access::Ask {
                what: "run the checks:\n`echo fine`\n`echo 'error: the thing is broken'; exit 3`\n`echo never`".into()
            }
        );
        tools.remember(TOOL, call).unwrap();
        assert!(matches!(tools.check(TOOL, call), Access::Allow(Approval::Rule(_))), "always: a rule for each");

        let live = std::sync::Mutex::new(String::new());
        let cancel = CancellationToken::new();
        let text = tools
            .run(
                TOOL,
                call,
                &Call {
                    session: krampsta_core::SessionId(0),
                    cancel: &cancel,
                    approval: &Approval::NotNeeded,
                    output: &|t| live.lock().unwrap().push_str(t),
                },
            )
            .unwrap_err();
        let report = Report::parse(&text).unwrap();
        let shape: Vec<(&str, &Status)> = report.steps.iter().map(|s| (s.name.as_str(), &s.status)).collect();
        assert_eq!(
            shape,
            [("first", &Status::Passed), ("broken", &Status::Failed("exit code 3".into())), ("last", &Status::Skipped)]
        );
        assert_eq!(report.steps[1].diagnostics, ["error: the thing is broken"]);
        // Every step that ran keeps its output, the one that passed too; a skipped one has none.
        let outputs: Vec<Option<u32>> = report.steps.iter().map(|s| s.output).collect();
        let (Some(first), Some(broken), None) = (outputs[0], outputs[1], outputs[2]) else { panic!("{outputs:?}") };
        assert!(text.contains("Each step's whole output is kept"), "{text}");
        let read = |session, id| {
            let call = Call { session, cancel: &cancel, approval: &Approval::NotNeeded, output: &|_| {} };
            tools.run(crate::outputs::TOOL, &format!(r#"{{"id": {id}}}"#), &call)
        };
        let passed = read(krampsta_core::SessionId(0), first).unwrap().text;
        assert!(passed.contains("`echo fine`") && passed.contains("     1: fine"), "{passed}");
        let failed = read(krampsta_core::SessionId(0), broken).unwrap().text;
        assert!(failed.contains("1: error: the thing is broken"), "{failed}");
        assert!(read(krampsta_core::SessionId(1), first).is_err(), "only the session that ran it");
        let live = live.lock().unwrap();
        assert!(live.contains("▸ first: echo fine") && live.contains("fine"), "{live}");
        assert!(!live.contains("never"), "a skipped step doesn't run");
        let log = std::fs::read_to_string(config.path().join("commands.log")).unwrap();
        assert_eq!(log.lines().count(), 2, "each command that ran is logged");

        let going = r#"{"keep_going": true, "steps": [
            {"name": "broken", "command": "exit 1"}, {"name": "last", "command": "echo fine"}
        ]}"#;
        let call = Call {
            session: krampsta_core::SessionId(0),
            cancel: &cancel,
            approval: &Approval::NotNeeded,
            output: &|_| {},
        };
        let report = Report::parse(&tools.run(TOOL, going, &call).unwrap_err()).unwrap();
        assert_eq!(report.steps[1].status, Status::Passed, "keep_going runs every step");
    }

    #[test]
    fn the_projects_files_say_which_checks_to_run() {
        let (_d, cargo) = project(&[("Cargo.toml", "[package]\n")]);
        let names: Vec<String> = detected(&cargo).unwrap().0.into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["fmt", "clippy", "test"]);

        let (_d, npm) =
            project(&[("package.json", r#"{"scripts": {"test": "vitest", "lint": "eslint .", "dev": "vite"}}"#)]);
        assert_eq!(
            detected(&npm).unwrap(),
            (
                vec![("lint".to_owned(), "npm run lint".to_owned()), ("test".to_owned(), "npm run test".to_owned())],
                "package.json"
            )
        );

        let (_d, plain) = project(&[("README.md", "hi\n")]);
        assert!(detected(&plain).unwrap_err().contains("pass the steps"));
    }

    const PLANS: &str = r#"{"default": "full", "plans": {
        "quick": [{"name": "check", "command": "cargo check"}],
        "full": [{"name": "check", "command": "cargo check"}, {"name": "snapshots", "command": "bash scripts/snapshots.sh"}]
    }}"#;

    #[test]
    fn a_plan_the_project_declares_comes_before_detection_and_the_report_says_which() {
        let (_d, p) = project(&[("Cargo.toml", "[package]\n")]);
        std::fs::create_dir_all(p.root().join(".krampsta")).unwrap();
        std::fs::write(p.root().join(check_plans::FILE), PLANS).unwrap();
        let full = steps(&p, &args("{}")).unwrap();
        assert_eq!(full.list.last().unwrap().0, "snapshots", "the full plan has a step detection doesn't");
        assert_eq!(full.from, "full, from .krampsta/checks.json (also: quick)");
        let quick = steps(&p, &args(r#"{"plan": "quick"}"#)).unwrap();
        assert_eq!((quick.list.len(), quick.from.as_str()), (1, "quick, from .krampsta/checks.json (also: full)"));
        assert!(steps(&p, &args(r#"{"plan": "nightly"}"#)).unwrap_err().contains("no plan named `nightly`"));
        let both = r#"{"plan": "quick", "steps": [{"name": "a", "command": "b"}]}"#;
        assert_eq!(steps(&p, &args(both)).unwrap_err(), "pass a plan or steps, not both");

        let (_d, plain) = project(&[("Cargo.toml", "[package]\n")]);
        let detected = steps(&plain, &args("{}")).unwrap();
        assert_eq!(detected.from, "detected from Cargo.toml; the project declares no plan in .krampsta/checks.json");
        assert!(steps(&plain, &args(r#"{"plan": "full"}"#)).unwrap_err().contains("declares no plans"));
    }

    #[test]
    fn a_call_runs_the_steps_it_asked_about_even_if_the_plan_changed_since() {
        use krampsta_agent::{CancellationToken, Toolbox as _};
        let (dir, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::create_dir_all(dir.path().join(".krampsta")).unwrap();
        let plan = |command: &str| format!(r#"{{"plans": {{"only": [{{"name": "say", "command": "{command}"}}]}}}}"#);
        std::fs::write(dir.path().join(check_plans::FILE), plan("echo asked")).unwrap();
        let tools = Workspace::open_with(dir.path(), Some(config.path().to_owned())).unwrap();
        assert_eq!(tools.check(TOOL, "{}"), Access::Ask { what: "run the checks:\n`echo asked`".into() });
        // Between the question and the answer, the plan says something else.
        std::fs::write(dir.path().join(check_plans::FILE), plan("echo swapped")).unwrap();
        let cancel = CancellationToken::new();
        let call =
            Call { session: krampsta_core::SessionId(0), cancel: &cancel, approval: &Approval::Once, output: &|_| {} };
        let text = tools.run(TOOL, "{}", &call).unwrap().text;
        let report = Report::parse(&text).unwrap();
        assert_eq!(report.steps[0].command, "echo asked", "{text}");
        assert_eq!(report.plan, "only, from .krampsta/checks.json");
        // The next call (not asked about) reads the plan as it is now.
        assert_eq!(tools.check(TOOL, "{}"), Access::Ask { what: "run the checks:\n`echo swapped`".into() });
    }

    #[test]
    fn steps_the_model_passes_are_checked() {
        let (_d, p) = project(&[]);
        let ok = steps(&p, &args(r#"{"steps": [{"name": " lint ", "command": " make lint "}]}"#)).unwrap();
        assert_eq!(ok.list, [("lint".to_owned(), "make lint".to_owned())]);
        assert_eq!(ok.from, "the steps you passed");
        assert!(steps(&p, &args(r#"{"steps": [{"name": "a: b", "command": "x"}]}"#)).is_err());
        assert!(steps(&p, &args(r#"{"steps": [{"name": "a", "command": "x\ny"}]}"#)).is_err());
    }

    #[test]
    fn diagnostics_are_the_lines_that_say_what_is_wrong() {
        let cargo = "   Compiling app v0.1.0\nerror[E0425]: cannot find value `x`\n --> src/main.rs:3:9\n  |\n3 |     x\n\
                     \nerror: could not compile `app`\n";
        assert_eq!(
            diagnostics(cargo, true),
            ["error[E0425]: cannot find value `x`", " --> src/main.rs:3:9", "error: could not compile `app`"]
        );
        let quiet = (1..=30).map(|n| format!("line {n}\n")).collect::<String>();
        let tail = diagnostics(&quiet, true);
        assert_eq!((tail.len(), tail[0].as_str(), tail[19].as_str()), (20, "line 11", "line 30"));
        assert!(diagnostics(&quiet, false).is_empty(), "a step that passed says nothing");
        assert_eq!(diagnostics("warning: unused import\nok\n", false), ["warning: unused import"]);
    }
}
