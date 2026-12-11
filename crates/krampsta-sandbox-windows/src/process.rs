//! Starting a command with the restricted token: `CreateProcessAsUserW`, its standard handles
//! (and only those) inherited, in a job object that kills the whole tree when closed.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::Token;

/// What to start: a program, its arguments, where and with what environment.
#[derive(Debug)]
pub struct Launch<'a> {
    pub program: &'a OsStr,
    pub args: Vec<&'a OsStr>,
    pub cwd: &'a Path,
    /// The whole environment (not changes to Krampsta's).
    pub env: Vec<(OsString, OsString)>,
}

/// A command started with a restricted token, and the job that holds it and what it starts.
/// Dropping it closes the job, which kills them all.
#[derive(Debug)]
pub struct Process {
    process: OwnedHandle,
    job: OwnedHandle,
    id: u32,
}

impl Process {
    /// Starts `launch` with `token`, its standard input, output and error on those handles (the
    /// child gets its own copies; these close when this returns).
    pub fn spawn(
        token: &Token,
        launch: &Launch<'_>,
        stdin: OwnedHandle,
        stdout: OwnedHandle,
        stderr: OwnedHandle,
    ) -> io::Result<Process> {
        let job = kill_on_close_job()?;
        let inherited = [stdin.as_raw_handle(), stdout.as_raw_handle(), stderr.as_raw_handle()].map(HANDLE);
        for handle in inherited {
            // SAFETY: each is an open handle we own, made inheritable only for this start (the
            // attribute list below limits the child to exactly these).
            unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
                .map_err(io::Error::other)?;
        }
        let jobs = [HANDLE(job.as_raw_handle())];
        let mut attributes = Attributes::new(2)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &inherited)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;

        let mut command_line = command_line(launch.program, &launch.args);
        command_line.push(0);
        let environment = environment_block(&launch.env);
        let cwd = wide(launch.cwd.as_os_str());
        // A restricted token can't open a desktop it isn't told about: PowerShell then fails to
        // start (`STATUS_DLL_INIT_FAILED`).
        let mut desktop = wide(OsStr::new(r"Winsta0\Default"));
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = inherited[0];
        startup.StartupInfo.hStdOutput = inherited[1];
        startup.StartupInfo.hStdError = inherited[2];
        startup.StartupInfo.lpDesktop = PWSTR(desktop.as_mut_ptr());
        startup.lpAttributeList = attributes.list();
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: every buffer (command line, environment, folder, desktop, attribute list and
        // the handles it names) lives until this returns; `info` receives the new handles.
        unsafe {
            CreateProcessAsUserW(
                Some(token.handle()),
                PCWSTR::null(),
                Some(PWSTR(command_line.as_mut_ptr())),
                None,
                None,
                true,
                CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                Some(environment.as_ptr().cast()),
                PCWSTR(cwd.as_ptr()),
                &startup.StartupInfo,
                &mut info,
            )
        }
        .map_err(|e| io::Error::from_raw_os_error(e.code().0 & 0xFFFF))?;
        // SAFETY: both handles were just created for us and nobody else owns them.
        let (process, thread) =
            unsafe { (OwnedHandle::from_raw_handle(info.hProcess.0), OwnedHandle::from_raw_handle(info.hThread.0)) };
        drop(thread);
        Ok(Process { process, job, id: info.dwProcessId })
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    /// The process, to wait for it from elsewhere (`try_clone_to_owned`, then [`wait_for`]).
    pub fn handle(&self) -> BorrowedHandle<'_> {
        self.process.as_handle()
    }

    /// Its exit code, if it has ended.
    pub fn try_wait(&self) -> io::Result<Option<u32>> {
        wait(self.handle(), 0)
    }

    /// Waits for it to end; its exit code.
    pub fn wait(&self) -> io::Result<u32> {
        wait_for(self.handle())
    }

    /// Ends it and everything it started.
    pub fn kill(&self) -> io::Result<()> {
        // SAFETY: the job handle is open and has the access its creator gets.
        unsafe { TerminateJobObject(HANDLE(self.job.as_raw_handle()), 1) }.map_err(io::Error::other)
    }
}

/// Waits for the process `handle` to end; its exit code.
pub fn wait_for(handle: BorrowedHandle<'_>) -> io::Result<u32> {
    wait(handle, INFINITE)?.ok_or_else(|| io::Error::other("the wait for the command ended early"))
}

fn wait(handle: BorrowedHandle<'_>, millis: u32) -> io::Result<Option<u32>> {
    let raw = HANDLE(handle.as_raw_handle());
    // SAFETY: `raw` is an open process handle for as long as `handle` borrows it.
    let event = unsafe { WaitForSingleObject(raw, millis) };
    if event == WAIT_TIMEOUT {
        return Ok(None);
    }
    if event != WAIT_OBJECT_0 {
        return Err(io::Error::last_os_error());
    }
    let mut code = 0u32;
    // SAFETY: as above; `code` receives the exit code.
    unsafe { GetExitCodeProcess(raw, &mut code) }.map_err(io::Error::other)?;
    Ok(Some(code))
}

/// A job whose processes all die when its last handle closes.
fn kill_on_close_job() -> io::Result<OwnedHandle> {
    // SAFETY: an anonymous job with default security.
    let raw = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(io::Error::other)?;
    // SAFETY: `raw` is the job just created, owned by nobody else.
    let job = unsafe { OwnedHandle::from_raw_handle(raw.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: `limits` is the structure this information class takes, with its size.
    unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
    .map_err(io::Error::other)?;
    Ok(job)
}

/// A process-thread attribute list, in a buffer of its own.
struct Attributes {
    /// `u64`s: the list holds pointers.
    buffer: Vec<u64>,
}

impl Attributes {
    fn new(count: u32) -> io::Result<Attributes> {
        let mut size = 0usize;
        // SAFETY: asking for the size only; it fails with "insufficient buffer".
        let _ = unsafe { InitializeProcThreadAttributeList(None, count, None, &mut size) };
        let mut attributes = Attributes { buffer: vec![0u64; size.div_ceil(8)] };
        // SAFETY: the buffer has `size` bytes, as asked.
        unsafe { InitializeProcThreadAttributeList(Some(attributes.list()), count, None, &mut size) }
            .map_err(io::Error::other)?;
        Ok(attributes)
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.buffer.as_mut_ptr().cast())
    }

    /// Sets `attribute` to `handles`, which must outlive the process start.
    fn set(&mut self, attribute: u32, handles: &[HANDLE]) -> io::Result<()> {
        // SAFETY: the list was initialized; `handles` is read during the start, before which the
        // caller keeps it alive.
        unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0,
                attribute as usize,
                Some(handles.as_ptr().cast()),
                size_of_val(handles),
                None,
                None,
            )
        }
        .map_err(io::Error::other)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: the list was initialized and is not used after this.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// `program` and `args` as one Windows command line, quoted as programs split it again
/// (`CommandLineToArgvW` and the C runtime's rules), without the final NUL.
pub fn command_line(program: &OsStr, args: &[&OsStr]) -> Vec<u16> {
    let mut line = Vec::new();
    for (i, arg) in std::iter::once(program).chain(args.iter().copied()).enumerate() {
        if i > 0 {
            line.push(u16::from(b' '));
        }
        quote(arg, &mut line);
    }
    line
}

fn quote(arg: &OsStr, line: &mut Vec<u16>) {
    let units: Vec<u16> = arg.encode_wide().collect();
    let plain = !units.is_empty() && !units.iter().any(|&u| matches!(u, 0x20 | 0x09 | 0x0A | 0x0B | 0x22));
    if plain {
        line.extend(units);
        return;
    }
    let (backslash, quote_mark) = (u16::from(b'\\'), u16::from(b'"'));
    line.push(quote_mark);
    let mut backslashes = 0;
    for unit in units {
        if unit == backslash {
            backslashes += 1;
            continue;
        }
        // Backslashes before a quote are doubled, and the quote escaped; elsewhere they stay.
        let count = if unit == quote_mark { backslashes * 2 + 1 } else { backslashes };
        line.extend(std::iter::repeat_n(backslash, count));
        line.push(unit);
        backslashes = 0;
    }
    // Before the closing quote, too.
    line.extend(std::iter::repeat_n(backslash, backslashes * 2));
    line.push(quote_mark);
}

/// `NAME=value` entries, NUL after each and after the last, sorted by name ignoring case as
/// Windows expects.
fn environment_block(env: &[(OsString, OsString)]) -> Vec<u16> {
    let mut sorted: Vec<&(OsString, OsString)> = env.iter().collect();
    sorted.sort_by_cached_key(|(name, _)| name.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (name, value) in sorted {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(program: &str, args: &[&str]) -> String {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        String::from_utf16(&command_line(OsStr::new(program), &args)).unwrap()
    }

    #[test]
    fn arguments_are_quoted_as_windows_splits_them() {
        assert_eq!(
            line("powershell.exe", &["-NoLogo", "-Command", "echo hi"]),
            r#"powershell.exe -NoLogo -Command "echo hi""#
        );
        assert_eq!(line(r"C:\Program Files\x.exe", &[""]), r#""C:\Program Files\x.exe" """#);
        assert_eq!(line("x", &[r#"say "hi""#]), r#"x "say \"hi\"""#);
        assert_eq!(
            line("x", &[r"C:\dir\ end\"]),
            r#"x "C:\dir\ end\\""#,
            "trailing backslashes doubled before the quote"
        );
        assert_eq!(line("x", &[r"a\\b"]), r"x a\\b", "backslashes alone stay");
    }

    #[test]
    fn the_environment_block_is_sorted_and_ends_with_two_nuls() {
        let env = [("b", "2"), ("A", "1")].map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let block = String::from_utf16(&environment_block(&env)).unwrap();
        assert_eq!(block, "A=1\0b=2\0\0");
        assert_eq!(environment_block(&[]), vec![0, 0]);
    }
}
