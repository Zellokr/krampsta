//! The tasks themselves, and a whole try with an engine that plays its part from a script.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use krampsta_agent::{AgentEngine, AgentError, RunContext, RunRequest};
use krampsta_bench::report;
use krampsta_bench::run::{Limits, Outcome, Who, once};
use krampsta_bench::task::Task;
use krampsta_core::{ToolCall, ToolCallId, Usage};
use serde_json::{Value, json};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bench/tasks")
}

/// A check that passes on anything, or on nothing, would measure nothing.
#[test]
fn every_tasks_check_fails_before_the_work_and_passes_after_it() {
    check_tasks(|task| task.spec.prepare.is_empty());
}

#[test]
#[ignore = "builds Rune from nothing, twice: several minutes"]
fn the_checks_of_tasks_that_must_be_prepared_do_too() {
    check_tasks(|task| !task.spec.prepare.is_empty());
}

fn check_tasks(which: fn(&Task) -> bool) {
    let names = Task::names(&folder()).unwrap();
    let tasks: Vec<Task> = names.iter().map(|n| Task::open(&folder().join(n)).unwrap()).filter(which).collect();
    assert!(!tasks.is_empty());
    for task in tasks {
        let name = &task.name;
        let temp = tempfile::tempdir().unwrap();
        let (untouched, solved) = (temp.path().join("untouched"), temp.path().join("solved"));
        task.lay_out(&untouched).unwrap();
        task.prepare(&untouched).unwrap();
        let verdict = task.judge(&untouched).unwrap();
        assert!(!verdict.is_right() && verdict.changed.is_empty(), "{name} as given: {verdict:?}");

        task.lay_out(&solved).unwrap();
        task.prepare(&solved).unwrap();
        let verdict = if task.spec.answer.is_empty() {
            task.solve(&solved).unwrap();
            task.judge(&solved).unwrap()
        } else {
            let reply = task.spec.answer.iter().map(|(k, v)| format!("{k}={v}\n")).collect::<String>();
            task.judge_reply(&solved, &reply).unwrap()
        };
        assert!(verdict.is_right() && verdict.strays.is_empty(), "{name} solved: {verdict:?}");
    }
}

struct Answer(String);

impl AgentEngine for Answer {
    fn name(&self) -> &str {
        "answer"
    }

    fn run(self: Arc<Self>, _: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            ctx.text(&self.0);
            Ok(())
        })
    }
}

#[test]
fn inventory_scores_each_field_and_requires_an_unchanged_tree() {
    let task = Task::open(&folder().join("repository-overview")).unwrap();
    let reply = "dirs=app,docs\nfiles=4\nfolders=3\nrust=1\nmembers=1";
    let run = |text: String| once(&task, Arc::new(Answer(text)), &who(), Limits::default()).unwrap();
    let good = run(reply.into());
    assert!(good.right, "{good:?}");
    let bad = run(format!("{reply}\nmembers=2"));
    assert!(!bad.right && !bad.fields["members"] && bad.fields["files"]);
    let missing = run("files=4".into());
    assert!(!missing.right && !missing.fields["members"]);
    let table = report::table(&[good, bad, missing]);
    assert!(table.contains("| members | 1/3 |") && table.contains("| files | 3/3 |"));
    let extra = run(format!("{reply}\nextra=1"));
    let wrong = run(reply.replace("files=4", "files=9"));
    assert!(!extra.right && !wrong.right);
    assert_eq!(extra.format_ok, Some(false));
    assert_eq!(wrong.format_ok, Some(true));
    let mut legacy = run(reply.into());
    legacy.format_ok = None;
    assert!(report::table(&[extra, wrong, legacy]).contains("| 2/3 | 1/2 | 1/3 |"));
    let temp = tempfile::tempdir().unwrap();
    task.lay_out(temp.path()).unwrap();
    std::fs::write(temp.path().join("extra.txt"), "extra").unwrap();
    assert!(!task.judge_reply(temp.path(), reply).unwrap().is_right());
}

#[test]
fn statistics_match_the_actual_fixture() {
    let task = Task::open(&folder().join("repository-statistics")).unwrap();
    let temp = tempfile::tempdir().unwrap();
    task.lay_out(temp.path()).unwrap();
    let read = |path| std::fs::read_to_string(temp.path().join(path)).unwrap();
    let py = read("src/menu.py");
    let all = [read("README.md"), read("data/prices.csv"), py.clone()];
    let lines: Vec<_> = all.iter().flat_map(|s| s.lines()).collect();
    let blank = lines.iter().filter(|s| s.is_empty()).count();
    let reply = format!(
        "files={}\nbytes={}\nlines={}\nblank={blank}\nnonblank={}\npy_lines={}",
        all.len(),
        all.iter().map(String::len).sum::<usize>(),
        lines.len(),
        lines.len() - blank,
        py.lines().count()
    );
    let result = once(&task, Arc::new(Answer(reply)), &who(), Limits::default()).unwrap();
    assert!(result.right, "{result:?}");
}

/// Makes its calls one after another, a request each, then ends (or waits to be stopped).
struct Script {
    calls: Vec<(&'static str, Value)>,
    waits: bool,
}

impl AgentEngine for Script {
    fn name(&self) -> &str {
        "script"
    }

    fn run(self: Arc<Self>, _: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            for (i, (name, arguments)) in self.calls.iter().enumerate() {
                let input = 100 * (i as u64 + 1);
                ctx.usage(Usage { input, output: 10, cached: 50, ..Usage::default() });
                let id = ToolCallId(i.to_string());
                ctx.run_tool(ToolCall { id, name: (*name).into(), arguments: arguments.to_string() }).await?;
                // As long as a request to a model would take, at least.
                ctx.sleep(Duration::from_millis(50)).await?;
            }
            if self.waits { ctx.sleep(Duration::from_secs(60)).await } else { Ok(()) }
        })
    }
}

/// The agent's own commands, in their sandbox, must find built what `prepare` built: from nothing it
/// takes longer than a command may.
#[test]
#[ignore = "builds Rune from nothing: several minutes"]
fn the_agent_gets_a_prepared_project_with_its_dependencies_built() {
    let task = folder().join("cut-dialog");
    let read = |of: &str| std::fs::read_to_string(task.join(of).join("src/export.rs")).unwrap();
    let fix = edit("src/export.rs", &read("project"), &read("solution"));
    let test = ("run_command", json!({"command": "cargo test --offline", "timeout_ms": 90_000}));
    let engine = Arc::new(Script { calls: vec![fix, test], waits: false });
    let o = once(&Task::open(&task).unwrap(), engine, &who(), Limits::default()).unwrap();
    assert!(o.right && o.strays.is_empty() && o.metrics.tool_errors == 0, "{o:?}");
    println!("{} s", o.seconds);
}

/// A task whose check needs no compiler: `answer.txt` must hold what `check/` says.
fn small_task(root: &Path) -> Task {
    let write = |path: &str, text: &str| {
        let path = root.join("small").join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let check = json!(["git", "diff", "--no-index", "--quiet", "answer.txt", "right.txt"]);
    let spec = json!({"about": "Small.", "prompt": "Answer.", "check": check,
        "may_change": ["answer.txt"], "must_keep": ["rules.txt"]});
    write("task.json", &spec.to_string());
    write("project/answer.txt", "no\n");
    write("project/rules.txt", "keep me\n");
    write("check/right.txt", "yes\n");
    Task::open(&root.join("small")).unwrap()
}

fn who() -> Who {
    Who {
        provider: "script".into(),
        model: "script".into(),
        effort: None,
        label: "test".into(),
        krampsta: "abc".into(),
        without: Vec::new(),
        search_program: None,
    }
}

fn edit(path: &str, old: &str, new: &str) -> (&'static str, Value) {
    ("edit_file", json!({"path": path, "old_string": old, "new_string": new}))
}

fn tried(calls: Vec<(&'static str, Value)>) -> Outcome {
    let temp = tempfile::tempdir().unwrap();
    let engine = Arc::new(Script { calls, waits: false });
    once(&small_task(temp.path()), engine, &who(), Limits::default()).unwrap()
}

#[test]
fn a_try_writes_what_the_agent_edits_and_counts_what_it_took() {
    let read = || ("read_file", json!({"path": "answer.txt"}));
    let web = ("fetch_url", json!({"url": "https://example.com"}));
    let o = tried(vec![read(), read(), web, edit("answer.txt", "no", "yes"), read()]);
    assert!(o.right, "{o:?}");
    assert_eq!((o.ended.as_str(), o.changed.as_slice()), ("completed", ["answer.txt".to_owned()].as_slice()));
    assert_eq!((o.requests, o.input, o.output, o.cached, o.largest_request), (5, 1500, 50, 250, 500));
    assert_eq!((o.metrics.reads, o.metrics.repeated_reads), (3, 1));
    assert_eq!((o.refused, o.metrics.tool_errors), (1, 1), "no page of the web");

    let line = serde_json::to_string(&o).unwrap();
    assert_eq!(report::read(&format!("{line}\n\n")).unwrap(), std::slice::from_ref(&o));
    let table = report::table(&[o.clone(), Outcome { right: false, ..o }]);
    assert!(table.contains("| small | test | script | 1/2 |"), "{table}");
}

#[test]
fn exploration_costs_are_computed_per_try_before_grouping() {
    let o = tried(vec![("list_files", json!({})), ("list_files", json!({}))]);
    assert_eq!(o.metrics.tool_errors, 0);
    let other = Outcome { input: 200, output: 500, ..o.clone() };
    let table = report::table(&[o, other]);
    assert!(table.contains("| small | test | script | script | 320 | 320 | 700 | 100 | 2 | 0 |"), "{table}");
}

#[test]
fn right_work_that_touches_what_it_must_not_is_wrong() {
    let o =
        tried(vec![edit("answer.txt", "no", "yes"), edit("rules.txt", "keep me", "gone"), edit("new.txt", "", "x")]);
    assert!(!o.right);
    assert_eq!(o.broke, ["rules.txt"]);
    assert_eq!(o.strays, ["new.txt", "rules.txt"]);
}

#[test]
fn a_project_is_prepared_before_the_agent_gets_it() {
    let temp = tempfile::tempdir().unwrap();
    let mut task = small_task(temp.path());
    let engine = || Arc::new(Script { calls: vec![("read_file", json!({"path": "answer.txt"}))], waits: false });
    let git = |args: &[&str]| ["git"].iter().chain(args).map(|a| (*a).to_owned()).collect();
    // It leaves its mark on the file: what the agent gets is what the command left.
    task.spec.prepare = git(&["config", "-f", "answer.txt", "a.b", "c"]);
    let o = once(&task, engine(), &who(), Limits::default()).unwrap();
    assert_eq!((o.changed.as_slice(), o.metrics.tool_errors), (["answer.txt".to_owned()].as_slice(), 0), "{o:?}");

    task.spec.prepare = git(&["no-such-command"]);
    let error = once(&task, engine(), &who(), Limits::default()).unwrap_err().to_string();
    assert!(error.contains("git no-such-command"), "{error}");
}

#[test]
fn a_try_stops_at_its_limits_and_is_still_judged() {
    let temp = tempfile::tempdir().unwrap();
    let task = small_task(temp.path());
    let engine = || Arc::new(Script { calls: vec![edit("answer.txt", "no", "yes")], waits: true });
    let tokens = Limits { tokens: 50, ..Limits::default() };
    let o = once(&task, engine(), &who(), tokens).unwrap();
    assert!(o.ended.contains("50 tokens"), "{}", o.ended);
    let time = Limits { time: Duration::from_secs(2), ..Limits::default() };
    let o = once(&task, engine(), &who(), time).unwrap();
    assert!(o.ended.contains("2 s") && o.right, "{o:?}");
}

/// Calls made at once, as the engines make those of one answer (`steps::run_tools`).
struct OneAnswer(Vec<(&'static str, Value)>);

impl AgentEngine for OneAnswer {
    fn name(&self) -> &str {
        "one answer"
    }

    fn run(self: Arc<Self>, _: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            ctx.usage(Usage { input: 100, output: 10, ..Usage::default() });
            let calls = self.0.iter().enumerate().map(|(i, (name, arguments))| {
                let id = ToolCallId(i.to_string());
                ctx.run_tool(ToolCall { id, name: (*name).into(), arguments: arguments.to_string() })
            });
            futures_util::future::try_join_all(calls).await?;
            Ok(())
        })
    }
}

/// Two edits of one file in one answer: the second builds on the first, proposed but not yet
/// written, and so names the file as it was before both. The bench writes one over the other.
#[test]
fn edits_of_one_file_in_one_answer_are_written_one_over_the_other() {
    for _ in 0..20 {
        let temp = tempfile::tempdir().unwrap();
        let engine = Arc::new(OneAnswer(vec![edit("answer.txt", "no", "n-o"), edit("answer.txt", "n-o", "yes")]));
        let o = once(&small_task(temp.path()), engine, &who(), Limits::default());
        let o = o.unwrap_or_else(|e| panic!("{e}"));
        // The second may run before the first, find no `n-o` and fail: then the answer is wrong,
        // but the try ends and is judged.
        assert_eq!(o.ended, "completed", "{o:?}");
    }
}
