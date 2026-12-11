//! `run_checks`: the project's checks (format, lint, tests…) one step at a time, each a command
//! run as `run_command` runs one (same rules, sandbox and `pending` copy), with how it ended, how
//! long it took and the lines of its output that say what is wrong. The steps are the model's, or
//! the ones the project's files suggest (Cargo, npm). A failed step skips the rest unless
//! `keep_going`. The report's format is `krampsta_agent::checks`, which the app reads back.

use std::time::Instant;

use krampsta_agent::checks::{Report, Status, Step};
use krampsta_agent::{Access, Approval, Call, ToolOutput, ToolSpec};
use serde::Deserialize;
use serde_json::json;

use crate::command::{self, Outcome};
use crate::project::Project;
use crate::{Workspace, sandbox, snapshot};

pub use krampsta_agent::checks::TOOL;

/// The most steps one call runs.
const MAX_STEPS: usize = 10;
/// The most diagnostic lines a step reports, and the longest one.
const MAX_DIAGNOSTICS: usize = 40;
const MAX_DIAGNOSTIC_CHARS: usize = 300;
/// A failed step with no line that looks like a diagnostic reports its last lines instead.
const TAIL_LINES: usize = 20;

#[derive(Deserialize)]
pub struct Args {
    #[serde(default)]
    steps: Vec<StepArg>,
    #[serde(default)]
    pub pending: bool,
    #[serde(default)]
    keep_going: bool,
}

#[derive(Deserialize)]
struct StepArg {
    name: String,
    command: String,
}

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "Check the project step by step (format, lint, tests…), each step a shell command run as \
            run_command runs one, with the same permission. The answer gives each step's status, duration and \
            the lines that say what is wrong; a failed step skips the rest unless keep_going. Without steps, \
            it runs what the project's files suggest (Cargo: fmt, clippy, test; npm: lint, typecheck, test \
            scripts); pass steps when the project's instructions name other commands. Use it to check a \
            change instead of running each check with run_command."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "steps": {
                    "type": "array", "maxItems": MAX_STEPS,
                    "description": "The steps, in order. Default: the project's, from its files.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {"type": "string", "description": "A short name, such as fmt or test."},
                            "command": {"type": "string", "description": "The command, on one line."}
                        },
                        "required": ["name", "command"]
                    }
                },
                "pending": {"type": "boolean", "description": "Run on a temporary copy of the project with your proposed edits applied (not a sandbox). Default: false."},
                "keep_going": {"type": "boolean", "description": "Run every step even after one fails. Default: false."}
            }
        }),
    }
}

/// The steps a call runs, as (name, command): its own, checked, or the project's.
fn steps(project: &Project, args: &Args) -> Result<Vec<(String, String)>, String> {
    if args.steps.is_empty() {
        return detected(project);
    }
    if args.steps.len() > MAX_STEPS {
        return Err(format!("at most {MAX_STEPS} steps"));
    }
    args.steps
        .iter()
        .map(|s| {
            let (name, command) = (s.name.trim(), s.command.trim());
            if name.is_empty() || name.len() > 40 || name.contains(": ") || name.contains('\n') {
                return Err(format!("`{name}` isn't a step name: one short line without \": \""));
            }
            if command.is_empty() || command.contains('\n') {
                return Err(format!("step `{name}` needs a command on one line"));
            }
            Ok((name.to_owned(), command.to_owned()))
        })
        .collect()
}

/// What the project's own files say to run: Cargo's format, lint and tests, or the npm scripts
/// named for that.
fn detected(project: &Project) -> Result<Vec<(String, String)>, String> {
    let root = project.root();
    if root.join("Cargo.toml").is_file() {
        return Ok(vec![
            ("fmt".into(), "cargo fmt --all -- --check".into()),
            ("clippy".into(), "cargo clippy --workspace --all-targets -- -D warnings".into()),
            ("test".into(), "cargo test --workspace".into()),
        ]);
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
            return Ok(steps);
        }
    }
    Err("this project has no checks Krampsta knows (a Cargo.toml, or package.json scripts named lint, \
         typecheck or test): pass the steps, from the project's instructions"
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

impl Workspace {
    /// Asks like `run_command`, for every command at once: denied if any is, allowed if all are.
    pub(crate) fn check_checks(&self, args: &Args) -> Access {
        let Ok(steps) = steps(&self.project, args) else { return Access::Allow(Approval::NotNeeded) };
        let (mut asking, mut allowed) = (Vec::new(), None);
        for (_, command) in &steps {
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
    pub(crate) fn remember_checks(&self, args: &Args) -> Result<(), String> {
        for (_, command) in steps(&self.project, args).unwrap_or_default() {
            self.rules.allow_command(&command)?;
        }
        Ok(())
    }

    pub(crate) fn run_checks(&self, args: &Args, call: &Call<'_>) -> Result<ToolOutput, String> {
        let steps = steps(&self.project, args)?;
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
        let mut report = Report::default();
        let mut notes = String::new();
        let mut stop = false;
        for (name, command) in steps {
            if stop || call.cancel.is_cancelled() {
                report.steps.push(Step { name, command, status: Status::Skipped, millis: 0, diagnostics: Vec::new() });
                continue;
            }
            (call.output)(&format!("\n▸ {name}: {command}\n"));
            let started = Instant::now();
            let one = command::Args::long(&command, args.pending);
            let (mut output, outcome, confinement) =
                command::run(project, &one, target.as_deref(), sandbox.as_ref(), call)?;
            let millis = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.log(&command, args.pending, call.approval, &outcome, &confinement);
            let failed = outcome != Outcome::Exited(Some(0));
            let whole = output.whole.take();
            let diagnostics = diagnostics(whole.as_ref().map_or(&output.text(None), |(w, _)| w), failed);
            if failed && let Some((text, cut)) = whole {
                let id = self.outputs.keep(call.session, &command, text, cut);
                notes.push_str(&format!(
                    "\n(The whole output of {name} is kept: `{}` with id {id} reads or searches it.)",
                    crate::outputs::TOOL
                ));
            }
            let status = if failed { Status::Failed(outcome.describe()) } else { Status::Passed };
            stop = failed && !args.keep_going;
            report.steps.push(Step { name, command, status, millis, diagnostics });
        }
        let passed = report.passed();
        let mut text = format!("{context}{}", report.render());
        if !notes.is_empty() {
            text.push('\n');
            text.push_str(&notes);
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
        let names: Vec<String> = detected(&cargo).unwrap().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["fmt", "clippy", "test"]);

        let (_d, npm) =
            project(&[("package.json", r#"{"scripts": {"test": "vitest", "lint": "eslint .", "dev": "vite"}}"#)]);
        assert_eq!(
            detected(&npm).unwrap(),
            [("lint".to_owned(), "npm run lint".to_owned()), ("test".to_owned(), "npm run test".to_owned())]
        );

        let (_d, plain) = project(&[("README.md", "hi\n")]);
        assert!(detected(&plain).unwrap_err().contains("pass the steps"));
    }

    #[test]
    fn steps_the_model_passes_are_checked() {
        let (_d, p) = project(&[]);
        let ok = steps(&p, &args(r#"{"steps": [{"name": " lint ", "command": " make lint "}]}"#)).unwrap();
        assert_eq!(ok, [("lint".to_owned(), "make lint".to_owned())]);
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
