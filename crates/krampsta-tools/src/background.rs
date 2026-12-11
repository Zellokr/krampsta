//! Commands left running: `run_command` with `background: true` starts one (the project's dev
//! server, a watcher) and answers once it has had its say; `command_output` reads what it has
//! printed so far, by pages, and `stop_command` stops it.
//!
//! Each runs as a process tree in a job object (Windows) or process group (Unix), started through
//! tokio's process-wrap so the tree dies when it is dropped: on Windows the job is killed when its
//! last handle closes, so even a Krampsta that crashes takes its servers with it. Closing the
//! project drops them. Their output stays in memory, the newest [`KEEP_BYTES`] of it: the oldest
//! lines go, the others keep their numbers. Only the session that started one reads or stops it.

use std::collections::VecDeque;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use krampsta_agent::Call;
use krampsta_core::SessionId;
use process_wrap::tokio::{ChildWrapper, CommandWrap};
use serde::Deserialize;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::outputs::{self, KEEP_BYTES};
use crate::project::Project;
use crate::sandbox::{Confinement, Sandbox};

pub const STOP_TOOL: &str = "stop_command";
/// The most commands running in the background at once, per project.
const MAX_RUNNING: usize = 4;
/// Ended ones whose output is still kept; the oldest go first.
const MAX_ENDED: usize = 8;
/// How long a start waits for the first output, and the quiet after it that ends the wait early
/// (a server that printed its address and now waits for requests).
const FIRST_WAIT: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_millis(1500);
/// How often the start looks at the output and whether the command ended.
const TICK: Duration = Duration::from_millis(50);
/// The most of the first output the start answers with.
const FIRST_BYTES: usize = 8 * 1024;
/// A line longer than this (output with no line ends) is cut into lines of this size.
const MAX_LINE: usize = 64 * 1024;

#[derive(Deserialize)]
pub struct StopArgs {
    pub id: u32,
}

/// How a background command stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Running,
    Exited(Option<i32>),
    Stopped,
}

impl State {
    fn describe(self, since: Instant) -> String {
        match self {
            State::Running => format!("running in the background for {}", ago(since.elapsed())),
            State::Exited(Some(code)) => format!("ended with exit code {code}"),
            State::Exited(None) => "ended by a signal".into(),
            State::Stopped => "stopped".into(),
        }
    }
}

fn ago(d: Duration) -> String {
    match d.as_secs() {
        s @ 0..60 => format!("{s} s"),
        s @ 60..3600 => format!("{} min", s / 60),
        s => format!("{} h {} min", s / 3600, s / 60 % 60),
    }
}

/// What a command printed, as lines: the newest [`KEEP_BYTES`] of them, numbered from 1 since it
/// started however many went.
#[derive(Default)]
struct Lines {
    kept: VecDeque<String>,
    /// Lines dropped from the front: `kept[0]` is line `dropped + 1`.
    dropped: usize,
    bytes: usize,
    /// Pipes still being read.
    open: usize,
}

impl Lines {
    fn push(&mut self, line: &[u8]) {
        let line = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(line)).into_owned();
        self.bytes += line.len();
        self.kept.push_back(line);
        while self.bytes > KEEP_BYTES && self.kept.len() > 1 {
            if let Some(old) = self.kept.pop_front() {
                self.bytes -= old.len();
                self.dropped += 1;
            }
        }
    }

    /// The number of the line after the last.
    fn end(&self) -> usize {
        self.dropped + self.kept.len() + 1
    }
}

type Shared = Arc<Mutex<Lines>>;

fn lock(lines: &Shared) -> std::sync::MutexGuard<'_, Lines> {
    lines.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Process {
    id: u32,
    session: SessionId,
    command: String,
    child: Box<dyn ChildWrapper>,
    lines: Shared,
    state: State,
    started: Instant,
}

impl Process {
    /// Notices that it ended on its own.
    fn refresh(&mut self) {
        if self.state == State::Running
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.state = State::Exited(status.code());
        }
    }

    /// Kills its whole tree; true if it was running.
    fn stop(&mut self) -> bool {
        self.refresh();
        if self.state != State::Running {
            return false;
        }
        // Already gone if this fails.
        let _ = self.child.start_kill();
        let deadline = Instant::now() + Duration::from_secs(3);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        self.state = State::Stopped;
        true
    }
}

/// A command just started: the answer for the model, whether it is fine (running, or ended with
/// exit code 0), and what to log.
pub struct Started {
    pub answer: String,
    pub ok: bool,
    pub outcome: String,
    pub confinement: Confinement,
}

/// The commands a project left running, and the runtime that reads their pipes (made on first use).
#[derive(Default)]
pub struct Background {
    runtime: Mutex<Option<tokio::runtime::Runtime>>,
    processes: Mutex<Vec<Process>>,
}

impl Background {
    fn processes(&self) -> std::sync::MutexGuard<'_, Vec<Process>> {
        self.processes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn handle(&self) -> Result<tokio::runtime::Handle, String> {
        let mut runtime = self.runtime.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(runtime) = runtime.as_ref() {
            return Ok(runtime.handle().clone());
        }
        let made = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("krampsta-background")
            .enable_all()
            .build()
            .map_err(|e| format!("background commands can't start here: {e}"))?;
        let handle = made.handle().clone();
        *runtime = Some(made);
        Ok(handle)
    }

    /// Starts `command` as output `id` of `call.session`, inside `sandbox` if any, and waits for
    /// its first output: until it goes quiet after printing, ends, or [`FIRST_WAIT`] passes.
    pub fn start(
        &self,
        project: &Project,
        sandbox: Option<&Sandbox>,
        command: &str,
        id: u32,
        call: &Call<'_>,
    ) -> Result<Started, String> {
        let running: Vec<u32> = {
            let mut processes = self.processes();
            processes.iter_mut().for_each(Process::refresh);
            processes.iter().filter(|p| p.state == State::Running).map(|p| p.id).collect()
        };
        if running.len() >= MAX_RUNNING {
            let ids: Vec<String> = running.iter().map(u32::to_string).collect();
            return Err(format!(
                "{MAX_RUNNING} commands already run in the background (ids {}): stop one with {STOP_TOOL} first",
                ids.join(", ")
            ));
        }
        if call.cancel.is_cancelled() {
            return Err("stopped".into());
        }
        let handle = self.handle()?;
        let mut cmd = crate::command::shell(command);
        crate::command::prepare(&mut cmd, project.root());
        // Tokio's pipes are made inside its runtime: here (the Windows sandbox makes them on this
        // thread) and in `spawn` (Landlock starts the command on a thread of its own).
        let _runtime = handle.enter();
        let (spawned, confinement) = crate::sandbox::start(sandbox, cmd, |cmd| {
            let _runtime = handle.enter();
            spawn(cmd)
        })?;
        let mut child = spawned.map_err(|e| format!("the command could not start: {e}"))?;
        let lines = Shared::default();
        lock(&lines).open = 2;
        match child.stdout().take() {
            Some(pipe) => drop(handle.spawn(read(pipe, lines.clone()))),
            None => lock(&lines).open -= 1,
        }
        match child.stderr().take() {
            Some(pipe) => drop(handle.spawn(read(pipe, lines.clone()))),
            None => lock(&lines).open -= 1,
        }
        let mut process = Process {
            id,
            session: call.session,
            command: command.to_owned(),
            child,
            lines,
            state: State::Running,
            started: Instant::now(),
        };
        let cancelled = wait_for_first_output(&mut process, call);
        if cancelled {
            process.stop();
        }
        let answer = first_answer(&process);
        let ok = matches!(process.state, State::Running | State::Exited(Some(0)));
        let outcome = match process.state {
            State::Running => format!("left running in the background (id {id})"),
            State::Stopped => "stopped by the user".into(),
            state => state.describe(process.started),
        };
        let mut processes = self.processes();
        processes.push(process);
        let ended = processes.iter().filter(|p| p.state != State::Running).count();
        if ended > MAX_ENDED
            && let Some(oldest) = processes.iter().position(|p| p.state != State::Running)
        {
            processes.remove(oldest);
        }
        Ok(Started { answer, ok, outcome, confinement })
    }

    /// Reads output `args.id` of `session` if it is a background command's: what it printed so far
    /// and how it stands. `None` when no background command has that id.
    pub fn read(&self, session: SessionId, args: &outputs::Args) -> Option<Result<String, String>> {
        let mut processes = self.processes();
        let process = processes.iter_mut().find(|p| p.id == args.id)?;
        if process.session != session {
            return Some(Err(format!("command {} was started by another session: only it reads it", args.id)));
        }
        process.refresh();
        let state = process.state.describe(process.started);
        let lines = lock(&process.lines);
        let kept: Vec<&str> = lines.kept.iter().map(String::as_str).collect();
        let mut out = format!("Output {} of `{}`, {state}; {} lines so far", args.id, process.command, lines.end() - 1);
        if lines.dropped > 0 {
            out.push_str(&format!(" (only the newest {} MB are kept)", KEEP_BYTES / (1024 * 1024)));
        }
        out.push_str(":\n");
        outputs::answer(&kept, lines.dropped + 1, args, &mut out);
        Some(Ok(out))
    }

    /// Stops background command `id` of `session`, with everything it started; returns what to
    /// tell the model and, if it was running, its command for the log.
    pub fn stop(&self, session: SessionId, id: u32) -> Result<(String, Option<String>), String> {
        let mut processes = self.processes();
        let Some(process) = processes.iter_mut().find(|p| p.id == id && p.session == session) else {
            return Err(format!("no command {id} was started in the background by this session"));
        };
        let after = ago(process.started.elapsed());
        if process.stop() {
            let said = format!(
                "Stopped `{}` (id {id}) after {after}, with everything it started. `{}` with id {id} still reads its output.",
                process.command,
                outputs::TOOL
            );
            Ok((said, Some(process.command.clone())))
        } else {
            Ok((
                format!("`{}` (id {id}) had already {}.", process.command, process.state.describe(process.started)),
                None,
            ))
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        for process in self.processes().iter_mut() {
            process.stop();
        }
        if let Some(runtime) = self.runtime.lock().unwrap_or_else(PoisonError::into_inner).take() {
            // Dropping a runtime blocks, which a tokio thread (where the last handle may go) forbids.
            runtime.shutdown_background();
        }
    }
}

/// Waits for `process`'s first output, streaming its lines to the user as they come; true if the
/// run was cancelled meanwhile.
fn wait_for_first_output(process: &mut Process, call: &Call<'_>) -> bool {
    let started = Instant::now();
    let (mut shown, mut changed) = (1, Instant::now());
    loop {
        std::thread::sleep(TICK);
        let (end, open) = {
            let lines = lock(&process.lines);
            let end = lines.end();
            if end > shown {
                let mut fresh = String::new();
                for line in lines.kept.iter().skip(shown.saturating_sub(lines.dropped + 1)) {
                    if fresh.len() + line.len() > FIRST_BYTES * 4 {
                        break;
                    }
                    fresh.push_str(line);
                    fresh.push('\n');
                }
                (call.output)(&fresh);
            }
            (end, lines.open)
        };
        if end > shown {
            (shown, changed) = (end, Instant::now());
        }
        if call.cancel.is_cancelled() {
            return true;
        }
        process.refresh();
        let ended = process.state != State::Running;
        // An ended command's pipes close once its last output is read.
        if (ended && (open == 0 || started.elapsed() > FIRST_WAIT))
            || (!ended && (started.elapsed() >= FIRST_WAIT || (end > 1 && changed.elapsed() >= QUIET)))
        {
            return false;
        }
    }
}

/// What the start tells the model: how the command stands and its first output.
fn first_answer(process: &Process) -> String {
    let id = process.id;
    let lines = lock(&process.lines);
    let mut out = match process.state {
        State::Running => format!("Started `{}` in the background with id {id}.", process.command),
        // Ended already: its id still reads what it printed, so the answer gives it too.
        State::Stopped => format!("`{}` was stopped as it started (id {id}).", process.command),
        state => format!("`{}` {} as it started (id {id}).", process.command, state.describe(process.started)),
    };
    let total = lines.end() - 1;
    if total == 0 {
        out.push_str(if process.state == State::Running {
            " It printed nothing yet.\n"
        } else {
            " It printed nothing.\n"
        });
    } else {
        out.push_str(" Its output so far:\n");
        let mut shown = 0;
        for line in &lines.kept {
            if out.len() + line.len() > FIRST_BYTES {
                break;
            }
            out.push_str(line);
            out.push('\n');
            shown += 1;
        }
        if shown < lines.kept.len() {
            out.push_str(&format!(
                "… ({} more lines: `{}` with id {id} reads them)\n",
                lines.kept.len() - shown,
                outputs::TOOL
            ));
        }
    }
    if process.state != State::Running && total > 0 {
        out.push_str(&format!("\n(`{}` with id {id} reads its output again.)", outputs::TOOL));
    }
    if process.state == State::Running {
        out.push_str(&format!(
            "\n(It keeps running. `{}` with id {id} reads its output as it comes, by lines or with a query; \
             `{STOP_TOOL}` with id {id} stops it. It stops by itself when the project closes.)",
            outputs::TOOL
        ));
    }
    out
}

/// Starts `cmd` (the shell, maybe in its sandbox) with no input and its output on pipes, as a
/// process tree killed whole when dropped.
fn spawn(mut cmd: std::process::Command) -> std::io::Result<Box<dyn ChildWrapper>> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut wrapped = CommandWrap::from(tokio::process::Command::from(cmd));
    #[cfg(windows)]
    {
        use process_wrap::tokio::{CreationFlags, JobObject};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        wrapped.wrap(CreationFlags(CREATE_NO_WINDOW)).wrap(JobObject);
    }
    #[cfg(unix)]
    wrapped.wrap(process_wrap::tokio::ProcessGroup::leader());
    wrapped.wrap(process_wrap::tokio::KillOnDrop);
    wrapped.spawn()
}

/// Reads `pipe` into `lines`, line by line, until it closes; an unfinished last line counts. A
/// Windows program's UTF-16 is read as text, as `run_command` reads it (`decode`).
async fn read(mut pipe: impl AsyncRead + Unpin, lines: Shared) {
    let (mut buf, mut partial) = (vec![0; 8 * 1024], Vec::new());
    let mut decoder = crate::decode::Decoder::default();
    while let Ok(n @ 1..) = pipe.read(&mut buf).await {
        partial.extend(decoder.push(&buf[..n]));
        let mut lines = lock(&lines);
        let mut start = 0;
        while let Some(at) = partial[start..].iter().position(|&b| b == b'\n') {
            lines.push(&partial[start..start + at]);
            start += at + 1;
        }
        partial.drain(..start);
        while partial.len() > MAX_LINE {
            lines.push(&partial[..MAX_LINE]);
            partial.drain(..MAX_LINE);
        }
    }
    partial.extend(decoder.finish());
    let mut lines = lock(&lines);
    if !partial.is_empty() {
        lines.push(&partial);
    }
    lines.open -= 1;
}

#[cfg(test)]
mod tests {
    use krampsta_agent::{Approval, CancellationToken};

    use super::*;

    fn call<'a>(session: u64, cancel: &'a CancellationToken, out: &'a (dyn Fn(&str) + Send + Sync)) -> Call<'a> {
        Call { session: SessionId(session), cancel, approval: &Approval::Once, output: out }
    }

    fn read_args(id: u32, offset: Option<usize>, query: Option<&str>) -> outputs::Args {
        serde_json::from_value(serde_json::json!({ "id": id, "offset": offset, "query": query })).unwrap()
    }

    /// A command that prints a line, then one more each `every_ms` until stopped.
    fn ticking(every_ms: u64) -> String {
        if cfg!(windows) {
            format!(
                "Write-Output 'ready on port 3000'; $i = 0; while ($true) {{ $i++; Write-Output \"tick $i\"; Start-Sleep -Milliseconds {every_ms} }}"
            )
        } else {
            format!(
                "echo 'ready on port 3000'; i=0; while true; do i=$((i+1)); echo \"tick $i\"; sleep {}; done",
                every_ms as f64 / 1000.0
            )
        }
    }

    #[test]
    fn a_background_command_keeps_running_reads_by_pages_and_stops_with_its_tree() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::open(dir.path()).unwrap();
        let background = Background::default();
        let cancel = CancellationToken::new();
        let streamed = Mutex::new(String::new());
        let out = |t: &str| streamed.lock().unwrap().push_str(t);
        let call = call(1, &cancel, &out);

        let started = background.start(&project, None, &ticking(3000), 7, &call).unwrap();
        assert!(started.ok, "{}", started.answer);
        assert!(started.answer.starts_with("Started `"), "{}", started.answer);
        assert!(started.answer.contains("ready on port 3000"), "{}", started.answer);
        assert!(started.answer.contains("`stop_command` with id 7 stops it"), "{}", started.answer);
        assert!(streamed.lock().unwrap().contains("ready on port 3000"), "the user saw it start");
        assert_eq!(started.outcome, "left running in the background (id 7)");

        let deadline = Instant::now() + Duration::from_secs(20);
        let read = loop {
            let read = background.read(SessionId(1), &read_args(7, None, Some("tick"))).unwrap().unwrap();
            if read.contains("tick 2") || Instant::now() > deadline {
                break read;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        assert!(read.contains("running in the background for"), "{read}");
        assert!(read.contains(": tick 2"), "it went on after the start answered: {read}");
        let page = background.read(SessionId(1), &read_args(7, Some(2), None)).unwrap().unwrap();
        assert!(page.contains("     2: tick 1") && !page.contains("1: ready on"), "{page}");

        assert!(background.read(SessionId(2), &read_args(7, None, None)).unwrap().is_err(), "another session's");
        assert!(background.stop(SessionId(2), 7).is_err(), "another session can't stop it");
        assert!(background.read(SessionId(1), &read_args(8, None, None)).is_none(), "not a background id");

        let (said, logged) = background.stop(SessionId(1), 7).unwrap();
        assert!(said.starts_with("Stopped `") && logged.is_some(), "{said}");
        let after = background.read(SessionId(1), &read_args(7, None, None)).unwrap().unwrap();
        assert!(after.contains(", stopped;") && after.contains("ready on port 3000"), "still readable: {after}");
        let (again, logged) = background.stop(SessionId(1), 7).unwrap();
        assert!(again.contains("had already stopped") && logged.is_none(), "{again}");
    }

    #[test]
    fn a_background_program_writing_utf16_reads_as_text_and_its_words_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::open(dir.path()).unwrap();
        let background = Background::default();
        let cancel = CancellationToken::new();
        let call = call(1, &cancel, &|_| {});
        // As `bash.exe` (WSL) says it has no distribution: UTF-16LE, on stderr.
        let said = "Subsistema de Windows para Linux no tiene distribuciones instaladas.";
        let command = if cfg!(windows) {
            format!(
                "$b = [Text.Encoding]::Unicode.GetBytes(\"{said}`r`n\"); \
                 [Console]::OpenStandardError().Write($b, 0, $b.Length); exit 1"
            )
        } else {
            let bytes: String = said.bytes().map(|b| format!("\\{b:03o}\\000")).collect();
            format!("printf '{bytes}\\015\\000\\012\\000' >&2; exit 1")
        };
        let started = background.start(&project, None, &command, 1, &call).unwrap();
        assert!(!started.answer.contains('\0') && started.answer.contains(said), "{:?}", started.answer);
        let found = background.read(SessionId(1), &read_args(1, None, Some("Windows"))).unwrap().unwrap();
        assert!(found.contains(&format!("     1: {said}\n")), "{found:?}");
    }

    #[test]
    fn a_server_that_prints_one_short_line_and_waits_shows_it_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::open(dir.path()).unwrap();
        let background = Background::default();
        let cancel = CancellationToken::new();
        let call = call(1, &cancel, &|_| {});
        // What Krampsta's agent ran: the line went unseen, held by the UTF-16 check.
        let waits = if cfg!(windows) { "Write-Output A; Start-Sleep -Seconds 60" } else { "echo A; sleep 60" };
        let started = background.start(&project, None, waits, 1, &call).unwrap();
        assert!(started.answer.contains("Its output so far:\nA\n"), "{}", started.answer);
        let read = background.read(SessionId(1), &read_args(1, None, None)).unwrap().unwrap();
        assert!(read.contains("1 lines so far") && read.contains("     1: A\n"), "{read}");
        background.stop(SessionId(1), 1).unwrap();
    }

    #[test]
    fn one_that_ends_at_once_says_how_and_a_full_project_refuses_more() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::open(dir.path()).unwrap();
        let background = Background::default();
        let cancel = CancellationToken::new();
        let call = call(1, &cancel, &|_| {});

        let fail =
            if cfg!(windows) { "Write-Output 'no such script'; exit 3" } else { "echo 'no such script'; exit 3" };
        let failed = background.start(&project, None, fail, 1, &call).unwrap();
        assert!(!failed.ok);
        assert!(
            failed.answer.contains("ended with exit code 3 as it started (id 1).")
                && failed.answer.contains("no such script")
                && failed.answer.ends_with("(`command_output` with id 1 reads its output again.)"),
            "{}",
            failed.answer
        );
        let again = background.read(SessionId(1), &read_args(1, None, None)).unwrap().unwrap();
        assert!(again.contains("ended with exit code 3") && again.contains("     1: no such script"), "{again}");

        for id in 10..10 + MAX_RUNNING as u32 {
            assert!(background.start(&project, None, &ticking(5000), id, &call).unwrap().ok);
        }
        let refused = background.start(&project, None, &ticking(5000), 99, &call).err().unwrap();
        assert!(
            refused.contains("stop one with stop_command first") && refused.contains("ids 10, 11, 12, 13"),
            "{refused}"
        );
        drop(background);
    }

    #[test]
    fn through_the_workspace_it_asks_like_a_command_is_logged_and_stops() {
        use krampsta_agent::{Access, Toolbox};
        let (dir, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let tools = crate::Workspace::open_with(dir.path(), Some(config.path().to_owned())).unwrap();
        let command = ticking(3000);
        let args = serde_json::json!({ "command": command, "background": true }).to_string();
        assert_eq!(
            tools.check("run_command", &args),
            Access::Ask { what: format!("{command} (left running in the background)") }
        );
        assert_eq!(tools.check(STOP_TOOL, r#"{"id": 1}"#), Access::Allow(Approval::NotNeeded));
        let pending = serde_json::json!({ "command": command, "background": true, "pending": true }).to_string();
        let cancel = CancellationToken::new();
        let call = call(1, &cancel, &|_| {});
        assert!(tools.run("run_command", &pending, &call).unwrap_err().contains("pending can't be true"));

        let started = tools.run("run_command", &args, &call).unwrap().text;
        assert!(started.contains("with id 1."), "{started}");
        let read = tools.run(outputs::TOOL, r#"{"id": 1}"#, &call).unwrap().text;
        assert!(read.contains("1: ready on port 3000"), "{read}");
        let stopped = tools.run(STOP_TOOL, r#"{"id": 1}"#, &call).unwrap().text;
        assert!(stopped.starts_with("Stopped"), "{stopped}");

        let log = std::fs::read_to_string(config.path().join("commands.log")).unwrap();
        let lines: Vec<serde_json::Value> = log.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2, "{log}");
        assert_eq!(lines[0]["outcome"], "left running in the background (id 1)");
        assert_eq!(lines[1]["outcome"], "stopped by the agent");
    }

    #[test]
    fn closing_the_project_kills_what_it_left_running() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::open(dir.path()).unwrap();
        let background = Background::default();
        let cancel = CancellationToken::new();
        // The writer is a child of the shell: the whole tree has to go, not just the shell.
        let writer = if cfg!(windows) {
            "Start-Process -NoNewWindow powershell -ArgumentList '-NoProfile','-Command','while ($true) { Add-Content beat.txt x; Start-Sleep -Milliseconds 100 }'; Write-Output started; Start-Sleep 60"
        } else {
            "(while true; do echo x >> beat.txt; sleep 0.1; done) & echo started; sleep 60"
        };
        assert!(background.start(&project, None, writer, 1, &call(1, &cancel, &|_| {})).unwrap().ok);
        let beat = dir.path().join("beat.txt");
        let size = || std::fs::metadata(&beat).map_or(0, |m| m.len());
        let deadline = Instant::now() + Duration::from_secs(20);
        while size() == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(size() > 0, "the child writes");
        drop(background);
        std::thread::sleep(Duration::from_millis(500));
        let after = size();
        std::thread::sleep(Duration::from_millis(1000));
        assert_eq!(size(), after, "nothing writes once the project closed");
    }

    #[test]
    fn the_oldest_lines_go_and_the_others_keep_their_numbers() {
        let mut lines = Lines::default();
        let long = "x".repeat(KEEP_BYTES / 2);
        for _ in 0..3 {
            lines.push(long.as_bytes());
        }
        lines.push(b"last\r");
        assert_eq!((lines.dropped, lines.end()), (2, 5));
        let kept: Vec<&str> = lines.kept.iter().map(String::as_str).collect();
        let mut out = String::new();
        outputs::answer(&kept, lines.dropped + 1, &read_args(1, Some(1), Some("last")), &mut out);
        assert!(out.starts_with("(lines before 3 are no longer kept: from line 3)\n"), "{out}");
        assert!(out.contains("     4: last\n"), "numbered from the start, the \\r gone: {out}");
    }
}
