//! What the server tells whoever looks after it: on its stderr, and appended to `server.log` in
//! its folder (started by a bridge, its stderr goes nowhere).

use std::io::Write as _;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

/// Appends from now on to `server.log` in `dir` too.
pub fn to_folder(dir: &Path) -> std::io::Result<()> {
    let file = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("server.log"))?;
    // Set once: a second call keeps the first file.
    let _ = FILE.set(Mutex::new(file));
    Ok(())
}

/// One line, with the time it was said.
pub fn say(line: impl std::fmt::Display) {
    let line = format!("{} krampsta-server: {line}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    eprint!("{line}");
    if let Some(file) = FILE.get()
        && let Ok(mut file) = file.lock()
        && let Err(e) = file.write_all(line.as_bytes())
    {
        eprintln!("krampsta-server: server.log can't be written: {e}");
    }
}
