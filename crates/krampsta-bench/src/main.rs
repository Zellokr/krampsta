//! `krampsta-bench run` lets a model try the tasks of `bench/tasks` and keeps how it went;
//! `krampsta-bench report` puts the results side by side. See `bench/README.md`.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;

use krampsta_agent::EngineCatalog;
use krampsta_bench::report;
use krampsta_bench::run::{Limits, Who, once};
use krampsta_bench::task::Task;

const USAGE: &str = "\
krampsta-bench: Krampsta's agent on small tasks with a known right answer.

Usage (from the repository's root):
  krampsta-bench tasks                  the tasks there are
  krampsta-bench run TASK[,TASK...] [options]   run each listed task once per round
  krampsta-bench report FILE...         the results side by side

Options of run:
  --provider ID    the provider, as Krampsta names it (chatgpt, anthropic, llamacpp...)
  --model ID       the model (by default, the provider's)
  --effort LEVEL   how hard it thinks (by default, as the model does)
  --times N        how many tries (1)
  --label TEXT     what is being tried, to compare by (baseline)
  --without T,...  tools the agent is not offered, to measure what they add
  --search-program P  a ripgrep-compatible program (rg, bgrep) for search to run
  --out FILE       where the results are added (bench/results/results.jsonl)
  --max-tokens N   tokens a try may spend before it is stopped (600000)
  --max-minutes N  minutes a try may take before it is stopped (15)

A run spends the tokens of the account or key Krampsta uses. With ChatGPT, close
Krampsta first: both renew the same sign-in, and one could end the other's.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.split_first() {
        Some((command, _)) if command == "tasks" => tasks(),
        Some((command, rest)) if command == "run" => run(rest),
        Some((command, files)) if command == "report" && !files.is_empty() => show(files),
        Some((command, _)) if command == "--help" || command == "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        _ => Err(format!("say tasks, run or report\n\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("krampsta-bench: {e}");
            ExitCode::FAILURE
        }
    }
}

fn folder() -> PathBuf {
    Path::new("bench").join("tasks")
}

fn tasks() -> Result<(), String> {
    for name in Task::names(&folder()).map_err(|e| e.to_string())? {
        let task = Task::open(&folder().join(&name)).map_err(|e| e.to_string())?;
        println!("{name}\n  {}", task.spec.about);
    }
    Ok(())
}

fn show(files: &[String]) -> Result<(), String> {
    let mut outcomes = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        outcomes.extend(report::read(&text).map_err(|e| format!("{file}, {e}"))?);
    }
    print!("{}", report::table(&outcomes));
    Ok(())
}

/// What `run` was asked.
struct Asked {
    task: String,
    provider: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    times: u32,
    label: String,
    out: PathBuf,
    limits: Limits,
    without: Vec<String>,
    search_program: Option<String>,
}

fn asked(args: &[String]) -> Result<Asked, String> {
    let (task, options) = args.split_first().ok_or("run needs a task")?;
    let mut asked = Asked {
        task: task.clone(),
        provider: None,
        model: None,
        effort: None,
        times: 1,
        label: "baseline".into(),
        out: Path::new("bench").join("results").join("results.jsonl"),
        limits: Limits::default(),
        without: Vec::new(),
        search_program: None,
    };
    let mut options = options.iter();
    while let Some(option) = options.next() {
        let value = options.next().ok_or_else(|| format!("{option} needs a value"))?;
        let number = || value.parse::<u32>().ok().filter(|n| *n > 0).ok_or_else(|| format!("{option} needs a number"));
        match option.as_str() {
            "--provider" => asked.provider = Some(value.clone()),
            "--model" => asked.model = Some(value.clone()),
            "--effort" => asked.effort = Some(value.clone()),
            "--times" => asked.times = number()?,
            "--label" => asked.label.clone_from(value),
            "--out" => asked.out = value.into(),
            "--without" => {
                asked.without = value.split(',').map(str::trim).filter(|n| !n.is_empty()).map(String::from).collect()
            }
            "--search-program" => asked.search_program = Some(value.clone()),
            "--max-tokens" => asked.limits.tokens = number()?.into(),
            "--max-minutes" => asked.limits.time = Duration::from_secs(u64::from(number()?) * 60),
            other => return Err(format!("there is no option {other}")),
        }
    }
    Ok(asked)
}

fn selected(names: &str) -> Result<Vec<Task>, String> {
    let root = folder();
    let mut available = Task::names(&root).map_err(|e| e.to_string())?;
    names
        .split(',')
        .map(|name| {
            if !available.remove(name) {
                return Err(format!("unknown or repeated task `{name}`"));
            }
            Task::open(&root.join(name)).map_err(|e| e.to_string())
        })
        .collect()
}

fn run(args: &[String]) -> Result<(), String> {
    let asked = asked(args)?;
    let tasks = selected(&asked.task)?;
    let catalog = krampsta_providers::Catalog::from_env().map_err(|e| e.to_string())?;
    let id = asked.provider.unwrap_or_else(|| catalog.initial().provider);
    let provider =
        catalog.providers().into_iter().find(|p| p.id == id).ok_or_else(|| format!("there is no provider `{id}`"))?;
    if let Some(missing) = provider.missing {
        return Err(format!("{} can't run: {missing}", provider.label));
    }
    let model =
        asked.model.or(provider.default_model).ok_or_else(|| format!("say a --model for {}", provider.label))?;
    let who = Who {
        provider: id,
        model,
        effort: asked.effort,
        label: asked.label,
        krampsta: commit(),
        without: asked.without,
        search_program: asked.search_program,
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    // As the app does: some providers word a model's requests by what their list says of it.
    let models = runtime.block_on(catalog.models(&who.provider)).map_err(|e| e.to_string())?;
    if !models.contains(&who.model) {
        return Err(format!("{} offers no `{}`; it offers {}", provider.label, who.model, models.join(", ")));
    }
    let mut results = Vec::new();
    for (n, task) in (1..=asked.times).flat_map(|n| tasks.iter().map(move |task| (n, task))) {
        let engine = catalog.engine(&who.provider, &who.model).map_err(|e| e.to_string())?;
        eprintln!("{} with {} (round {n} of {})…", task.name, who.model, asked.times);
        let outcome = once(task, engine, &who, asked.limits).map_err(|e| e.to_string())?;
        let line = serde_json::to_string(&outcome).map_err(|e| e.to_string())?;
        // Kept before anything else can fail: it was paid for.
        add(&asked.out, &line).map_err(|e| format!("{}: {e}\n{line}", asked.out.display()))?;
        eprintln!("{}: {}", if outcome.right { "right" } else { "wrong" }, outcome.ended);
        results.push(outcome);
    }
    print!("{}", report::table(&results));
    Ok(())
}

fn add(file: &Path, line: &str) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(file)?;
    writeln!(file, "{line}")
}

/// The commit of the repository this runs in, with `+` when there are changes over it.
fn commit() -> String {
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
        Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let Some(commit) = git(&["rev-parse", "--short", "HEAD"]) else { return "unknown".into() };
    let changed = git(&["status", "--porcelain", "--", "crates"]).is_none_or(|s| !s.is_empty());
    if changed { format!("{commit}+") } else { commit }
}
