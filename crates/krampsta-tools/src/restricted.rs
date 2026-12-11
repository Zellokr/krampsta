//! A command in the Windows sandbox, as `process-wrap`'s children: started by
//! `krampsta-sandbox-windows` with a restricted token, from the `Command` the shell was
//! prepared in (its program, arguments, environment and folder), output and errors on pipes.
//! `run_command` and background commands use it as they use any other child.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::os::windows::io::{AsHandle, BorrowedHandle, OwnedHandle};
use std::os::windows::process::ExitStatusExt;
use std::path::Path;
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus};

use krampsta_sandbox_windows::{Launch, Process, Token};

/// A restricted command just started, with the ends of its pipes Krampsta reads.
pub struct Started {
    process: Process,
    stdout: ChildStdout,
    stderr: ChildStderr,
}

/// Starts `cmd` with `token`: no input, output and errors on pipes. With `temp`, its temporary
/// folder is that one (`TEMP`, `TMP`), where it may write.
pub fn spawn(token: &Token, cmd: &Command, temp: Option<&Path>) -> io::Result<Started> {
    let args: Vec<_> = cmd.get_args().collect();
    let cwd = match cmd.get_current_dir() {
        Some(dir) => plain(dir),
        None => std::env::current_dir()?,
    };
    let launch = Launch { program: cmd.get_program(), args, cwd: &cwd, env: environment(cmd, temp) };
    let (stdout, stdout_end) = krampsta_sandbox_windows::output_pipe()?;
    let (stderr, stderr_end) = krampsta_sandbox_windows::output_pipe()?;
    let stdin = OwnedHandle::from(std::fs::File::open("NUL")?);
    let process = Process::spawn(token, &launch, stdin, stdout_end, stderr_end)?;
    Ok(Started { process, stdout: ChildStdout::from(stdout), stderr: ChildStderr::from(stderr) })
}

/// `dir` without the `\\?\` a canonical path has (`\\?\C:\p` → `C:\p`, `\\?\UNC\s\x` →
/// `\\s\x`) while it fits a normal path: Windows PowerShell, started in a `\\?\` folder,
/// can't create files there ("no object at the specified path").
fn plain(dir: &Path) -> std::path::PathBuf {
    let text = dir.to_string_lossy();
    let plain = match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(unc), _) => format!(r"\\{unc}"),
        (None, Some(rest)) if rest.as_bytes().get(1) == Some(&b':') => rest.to_owned(),
        _ => return dir.to_owned(),
    };
    if plain.len() < 248 { plain.into() } else { dir.to_owned() }
}

/// Krampsta's environment with `cmd`'s changes (names ignore case, as Windows'), and `temp`.
fn environment(cmd: &Command, temp: Option<&Path>) -> Vec<(OsString, OsString)> {
    let key = |name: &std::ffi::OsStr| name.to_string_lossy().to_uppercase();
    let mut env: BTreeMap<String, (OsString, OsString)> =
        std::env::vars_os().map(|(name, value)| (key(&name), (name, value))).collect();
    for (name, value) in cmd.get_envs() {
        match value {
            Some(value) => env.insert(key(name), (name.to_owned(), value.to_owned())),
            None => env.remove(&key(name)),
        };
    }
    if let Some(temp) = temp {
        for name in ["TEMP", "TMP"] {
            env.insert(name.into(), (name.into(), temp.as_os_str().to_owned()));
        }
    }
    env.into_values().collect()
}

/// For `run_command`, as `process_wrap::std` children.
#[derive(Debug)]
pub struct StdChild {
    process: Process,
    stdin: Option<ChildStdin>,
    stdout: Option<ChildStdout>,
    stderr: Option<ChildStderr>,
}

impl From<Started> for StdChild {
    fn from(started: Started) -> Self {
        StdChild { process: started.process, stdin: None, stdout: Some(started.stdout), stderr: Some(started.stderr) }
    }
}

impl process_wrap::std::ChildWrapper for StdChild {
    fn inner(&self) -> &dyn process_wrap::std::ChildWrapper {
        self
    }

    fn inner_mut(&mut self) -> &mut dyn process_wrap::std::ChildWrapper {
        self
    }

    fn into_inner(self: Box<Self>) -> Box<dyn process_wrap::std::ChildWrapper> {
        self
    }

    fn process_handle(&self) -> Option<BorrowedHandle<'_>> {
        Some(self.process.handle())
    }

    fn stdin(&mut self) -> &mut Option<ChildStdin> {
        &mut self.stdin
    }

    fn stdout(&mut self) -> &mut Option<ChildStdout> {
        &mut self.stdout
    }

    fn stderr(&mut self) -> &mut Option<ChildStderr> {
        &mut self.stderr
    }

    fn id(&self) -> u32 {
        self.process.id()
    }

    fn start_kill(&mut self) -> io::Result<()> {
        self.process.kill()
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Ok(self.process.try_wait()?.map(ExitStatus::from_raw))
    }

    fn wait(&mut self) -> io::Result<ExitStatus> {
        self.process.wait().map(ExitStatus::from_raw)
    }
}

/// For background commands, as `process_wrap::tokio` children. Made inside the runtime (its
/// pipes are tokio's).
#[derive(Debug)]
pub struct TokioChild {
    process: Process,
    stdin: Option<tokio::process::ChildStdin>,
    stdout: Option<tokio::process::ChildStdout>,
    stderr: Option<tokio::process::ChildStderr>,
}

impl TryFrom<Started> for TokioChild {
    type Error = io::Error;

    fn try_from(started: Started) -> io::Result<Self> {
        Ok(TokioChild {
            stdout: Some(tokio::process::ChildStdout::from_std(started.stdout)?),
            stderr: Some(tokio::process::ChildStderr::from_std(started.stderr)?),
            process: started.process,
            stdin: None,
        })
    }
}

impl process_wrap::tokio::ChildWrapper for TokioChild {
    fn inner(&self) -> &dyn process_wrap::tokio::ChildWrapper {
        self
    }

    fn inner_mut(&mut self) -> &mut dyn process_wrap::tokio::ChildWrapper {
        self
    }

    fn into_inner(self: Box<Self>) -> Box<dyn process_wrap::tokio::ChildWrapper> {
        self
    }

    fn process_handle(&self) -> Option<BorrowedHandle<'_>> {
        Some(self.process.handle())
    }

    fn stdin(&mut self) -> &mut Option<tokio::process::ChildStdin> {
        &mut self.stdin
    }

    fn stdout(&mut self) -> &mut Option<tokio::process::ChildStdout> {
        &mut self.stdout
    }

    fn stderr(&mut self) -> &mut Option<tokio::process::ChildStderr> {
        &mut self.stderr
    }

    fn id(&self) -> Option<u32> {
        Some(self.process.id())
    }

    fn start_kill(&mut self) -> io::Result<()> {
        self.process.kill()
    }

    fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        Ok(self.process.try_wait()?.map(ExitStatus::from_raw))
    }

    /// Waits on a blocking thread, with a handle of its own to the process.
    fn wait(&mut self) -> std::pin::Pin<Box<dyn Future<Output = io::Result<ExitStatus>> + Send + '_>> {
        let handle = self.process.handle().try_clone_to_owned();
        Box::pin(async move {
            let handle = handle?;
            let code = tokio::task::spawn_blocking(move || krampsta_sandbox_windows::wait_for(handle.as_handle()))
                .await
                .map_err(io::Error::other)??;
            Ok(ExitStatus::from_raw(code))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Output bigger than a pipe's buffer, read while it comes, as `run_command` reads it: a
    /// pipe `ChildStdout` can't read stops after the first read and the command waits forever.
    #[test]
    fn a_long_output_reads_whole_while_the_command_writes_it() {
        use process_wrap::std::ChildWrapper;
        use std::io::Read;

        let dir = tempfile::tempdir().unwrap();
        let temp = std::env::temp_dir().join("krampsta-sandbox");
        std::fs::create_dir_all(&temp).unwrap();
        let token = krampsta_sandbox_windows::prepare(dir.path(), std::slice::from_ref(&temp), None).unwrap();
        let mut cmd = crate::command::shell("1..20000 | ForEach-Object { \"line $_\" }");
        crate::command::prepare(&mut cmd, dir.path());
        let mut child = StdChild::from(spawn(&token, &cmd, Some(&temp)).unwrap());
        let mut stdout = child.stdout().take().unwrap();
        let reader = std::thread::spawn(move || {
            let mut text = String::new();
            stdout.read_to_string(&mut text).map(|_| text)
        });
        let text = reader.join().unwrap().unwrap();
        assert_eq!(child.wait().unwrap().code(), Some(0));
        assert_eq!(text.lines().count(), 20000);
        assert_eq!(text.lines().last(), Some("line 20000"));
    }

    #[test]
    fn the_folder_loses_its_verbatim_prefix_while_it_fits_a_normal_path() {
        assert_eq!(plain(Path::new(r"\\?\C:\p\x")), Path::new(r"C:\p\x"));
        assert_eq!(plain(Path::new(r"\\?\UNC\server\share\x")), Path::new(r"\\server\share\x"));
        assert_eq!(plain(Path::new(r"C:\p")), Path::new(r"C:\p"));
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(plain(Path::new(&long)), Path::new(&long), "too long without it");
    }

    #[test]
    fn the_command_keeps_its_environment_changes_and_gets_the_temporary_folder() {
        let mut cmd = Command::new("x");
        cmd.env("KRAMPSTA_TEST_SET", "1").env_remove("PATH");
        let env = environment(&cmd, Some(Path::new(r"C:\t")));
        let get = |name: &str| env.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
        assert_eq!(get("KRAMPSTA_TEST_SET"), Some("1".into()));
        assert_eq!(get("PATH"), None, "removed whatever its case");
        assert_eq!((get("TEMP"), get("TMP")), (Some(r"C:\t".into()), Some(r"C:\t".into())));
    }
}
