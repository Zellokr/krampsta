//! The pipe a command writes its output to, as Rust's standard library makes them for its own
//! children: a named pipe whose reading end (Krampsta's) is asynchronous, as `ChildStdout` needs
//! (it reads with `ReadFileEx`), and whose writing end (the command's) is an ordinary one. An
//! anonymous pipe (`CreatePipe`, `std::io::pipe`) is synchronous: read as a `ChildStdout`, it
//! stops after the first read.

use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE,
    OPEN_EXISTING, PIPE_ACCESS_INBOUND,
};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::HSTRING;

/// What each pipe's buffer holds before the command waits for Krampsta to read.
const BUFFER: u32 = 64 * 1024;

/// A pipe for a command's output: (Krampsta's end, asynchronous, to read; the command's end, to
/// write).
pub fn output_pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    // Unique, and not guessable by another program that would open it first.
    let name = HSTRING::from(format!(
        r"\\.\pipe\krampsta-sandbox-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed),
        crate::Sid::random_text()?.replace('-', "")
    ));
    // SAFETY: a new pipe by that name with default security; it fails if one already exists.
    let ours = unsafe {
        CreateNamedPipeW(
            &name,
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            BUFFER,
            BUFFER,
            0,
            None,
        )
    };
    if ours == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `ours` is the pipe just created, owned by nobody else.
    let ours = unsafe { OwnedHandle::from_raw_handle(ours.0) };
    // SAFETY: opens the other end of the pipe just made, synchronous (no flags).
    let theirs = unsafe {
        CreateFileW(&name, GENERIC_WRITE.0, FILE_SHARE_NONE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
    }
    .map_err(io::Error::other)?;
    // SAFETY: `theirs` is the handle just opened, owned by nobody else.
    let theirs = unsafe { OwnedHandle::from_raw_handle(theirs.0) };
    Ok((ours, theirs))
}
