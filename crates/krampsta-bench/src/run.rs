//! One try at a task: the agent alone with a throwaway copy of the project, its edits accepted as
//! they come and its commands allowed inside the sandbox, until it ends or spends what it may.

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use krampsta_agent::ask::Reply;
use krampsta_agent::{AgentEngine, AgentHost, Decision, Effort, RunRequest, Toolbox};
use krampsta_core::{AgentEvent, AgentStatus, Session, SessionId};
use krampsta_tools::Workspace;
use serde::{Deserialize, Serialize};

use crate::BenchError;
use crate::metrics::Metrics;
use crate::task::Task;

/// The tools a try may use when they ask: the project's own commands. A page of the web or a
/// file of secrets would make two tries differ, so the rest is refused.
const ALLOWED: [&str; 2] = ["run_command", "run_checks"];

/// What a try may spend before it is stopped.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    /// Tokens read and written, the cached ones included.
    pub tokens: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { time: Duration::from_secs(15 * 60), tokens: 600_000 }
    }
}

/// Who tries it, as the results name it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Who {
    pub provider: String,
    pub model: String,
    /// The reasoning effort asked for; `None`: the model's own.
    pub effort: Option<String>,
    /// What is being tried ("baseline"), to compare tries by.
    pub label: String,
    /// The commit of Krampsta it runs, with `+` when there are changes over it.
    pub krampsta: String,
}

/// How a try ended, and what it took. One line of a results file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub task: String,
    #[serde(flatten)]
    pub who: Who,
    /// When it started, in Unix seconds.
    pub at: u64,
    /// The check passed, and nothing that had to stay was changed.
    pub right: bool,
    /// `completed`, or why not.
    pub ended: String,
    pub seconds: u64,
    /// Requests to the model.
    pub requests: usize,
    pub input: u64,
    pub output: u64,
    /// The part of `input` read from the provider's cache.
    pub cached: u64,
    /// The largest request, in tokens: how full the context got.
    pub largest_request: u64,
    #[serde(flatten)]
    pub metrics: Metrics,
    /// Calls that asked for leave and were refused.
    pub refused: usize,
    /// Times it asked the person something (nobody answers).
    pub questions: usize,
    pub changed: Vec<String>,
    /// Changes outside where the task's belong.
    pub strays: Vec<String>,
    /// Files it had to leave alone and didn't.
    pub broke: Vec<String>,
}

/// Lets `engine` try `task` once. `Err`: it couldn't be tried.
pub fn once(task: &Task, engine: Arc<dyn AgentEngine>, who: &Who, limits: Limits) -> Result<Outcome, BenchError> {
    let temp = tempfile::tempdir().map_err(|e| BenchError::Agent(format!("no temporary folder: {e}")))?;
    // Its rules and its log are its own, never the person's.
    let (root, config) = (temp.path().join("project"), temp.path().join("config"));
    task.lay_out(&root)?;
    task.prepare(&root)?;
    std::fs::create_dir_all(&config).map_err(|e| BenchError::file(&config, e))?;
    let tools = Workspace::open_with(&root, Some(config)).map_err(|e| BenchError::file(&root, e))?;
    let clock = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    // Its own session id: the provider caches by it, and no try should find another's cache.
    let mut session = Session::new(SessionId(u64::try_from(clock.as_millis()).unwrap_or(1)));
    let ran = attempt(&mut session, Arc::new(tools), &task.spec.prompt, engine, who, limits)?;
    let verdict = task.judge(&root)?;
    Ok(Outcome {
        task: task.name.clone(),
        who: who.clone(),
        at: clock.as_secs(),
        right: verdict.is_right(),
        ended: ran.stopped.unwrap_or_else(|| ended(&session.status)),
        seconds: ran.took.as_secs(),
        requests: ran.requests,
        input: session.usage.input,
        output: session.usage.output,
        cached: session.usage.cached,
        largest_request: ran.largest_request,
        metrics: Metrics::of(&session.messages),
        refused: ran.refused,
        questions: ran.questions,
        changed: verdict.changed,
        strays: verdict.strays,
        broke: verdict.broke,
    })
}

/// What the messages of a session don't say of a run.
#[derive(Default)]
struct Ran {
    took: Duration,
    requests: usize,
    largest_request: u64,
    refused: usize,
    questions: usize,
    /// Why the bench stopped it.
    stopped: Option<String>,
}

fn attempt(
    session: &mut Session,
    tools: Arc<dyn Toolbox>,
    prompt: &str,
    engine: Arc<dyn AgentEngine>,
    who: &Who,
    limits: Limits,
) -> Result<Ran, BenchError> {
    let mut host = AgentHost::new(engine);
    let (wake, woken) = sync_channel(1);
    // Full: the loop is about to look anyway.
    host.set_notifier(Arc::new(move || {
        let _ = wake.try_send(());
    }));
    let run = host.next_run_id();
    session.submit(prompt, run).map_err(|e| BenchError::Agent(e.to_string()))?;
    let request = RunRequest {
        session: session.id,
        run,
        history: session.messages.clone(),
        effort: who.effort.clone().map(Effort::new),
    };
    let started = Instant::now();
    host.start(request, Some(tools.clone())).map_err(|e| BenchError::Agent(e.to_string()))?;
    let mut ran = Ran::default();
    while session.active_run().is_some() {
        match woken.recv_timeout(Duration::from_millis(200)) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(BenchError::Agent("the agent's host is gone".into())),
        }
        for event in host.drain() {
            match &event.event {
                AgentEvent::ApprovalRequested { run, call, tool, .. } => {
                    let allowed = ALLOWED.contains(&tool.as_str());
                    ran.refused += usize::from(!allowed);
                    host.answer(*run, call, if allowed { Decision::Yolo } else { Decision::Deny });
                }
                AgentEvent::QuestionAsked { run, call, .. } => {
                    ran.questions += 1;
                    host.reply(*run, call, Reply::Skipped);
                }
                // Accepted at once: the next command has to find it on disk.
                AgentEvent::ChangeProposed { change, .. } => {
                    tools
                        .write(&change.path, change.before.as_deref(), &change.after)
                        .map_err(|e| BenchError::Agent(format!("an edit couldn't be written: {e}")))?;
                    tools.set_pending(&change.path, None);
                }
                AgentEvent::Usage { usage, .. } => {
                    ran.requests += 1;
                    ran.largest_request = ran.largest_request.max(usage.input);
                }
                _ => {}
            }
            session.apply(&event.event);
        }
        if ran.stopped.is_none() {
            ran.stopped = if started.elapsed() > limits.time {
                Some(format!("stopped at its limit of {} s", limits.time.as_secs()))
            } else if session.usage.input + session.usage.output > limits.tokens {
                Some(format!("stopped at its limit of {} tokens", limits.tokens))
            } else {
                None
            };
            if ran.stopped.is_some() {
                host.cancel(run);
            }
        }
    }
    ran.took = started.elapsed();
    Ok(ran)
}

fn ended(status: &AgentStatus) -> String {
    match status {
        AgentStatus::Completed => "completed".into(),
        AgentStatus::Failed { error } => format!("failed: {error}"),
        other => other.label().to_lowercase(),
    }
}
