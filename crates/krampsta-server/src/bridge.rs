//! `krampsta-server stdio`: what `ssh user@host krampsta-server stdio` runs. It connects to the
//! account's server (starting one if none answers) and copies its stdin there and the server's
//! lines to its stdout, so the app speaks to the server through `ssh`'s pipes. The server outlives
//! it: when the app or the network goes, only this bridge ends.
//!
//! If it can't reach a server, it says why as the protocol's `error` on its stdout, where the app
//! reads, and exits.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use krampsta_remote::{ServerMsg, encode};

use crate::endpoint::{self, Knock};

/// How long a server started here may take to listen.
const START: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("krampsta-server couldn't be started on this machine: {0}")]
    Start(std::io::Error),
    #[error("krampsta-server didn't start listening within {} s; see {}", START.as_secs(), .0)]
    Silent(String),
    #[error("the connection to krampsta-server failed: {0}")]
    Io(#[from] std::io::Error),
}

/// Bridges this process's stdin and stdout to the server whose folder is `dir`.
pub fn run(dir: &Path) -> Result<(), BridgeError> {
    let (stream, token) = match connect(dir) {
        Some(found) => found,
        None => {
            start(dir)?;
            wait(dir)?
        }
    };
    let mut knock = serde_json::to_string(&Knock { token }).map_err(std::io::Error::other)?;
    knock.push('\n');
    (&stream).write_all(knock.as_bytes())?;
    let up = stream.try_clone()?;
    std::thread::spawn(move || {
        let mut up = up;
        // The app closed its side: the server hears the end of the stream.
        if std::io::copy(&mut std::io::stdin().lock(), &mut up).is_ok() {
            let _ = up.shutdown(Shutdown::Write);
        }
    });
    // Line by line, flushed, so the app gets each message as it comes.
    let mut out = std::io::stdout().lock();
    for line in BufReader::new(stream).lines() {
        let line = line?;
        out.write_all(line.as_bytes())?;
        out.write_all(b"\n")?;
        out.flush()?;
    }
    Ok(())
}

/// Tells the app why the bridge can't go on, as the protocol's `error`.
pub fn fail(error: &BridgeError) {
    let message = ServerMsg::Error { id: None, message: error.to_string() };
    if let Ok(line) = encode(&message) {
        let mut out = std::io::stdout().lock();
        // Nothing else can be told: stdout is the only way back.
        let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
    }
}

/// The running server of `dir` and its token, if one answers.
pub fn connect(dir: &Path) -> Option<(TcpStream, String)> {
    let address = endpoint::address(dir)?;
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], address.port));
    let stream = TcpStream::connect_timeout(&at, Duration::from_secs(2)).ok()?;
    Some((stream, address.token))
}

/// Starts `krampsta-server run` for `dir`, apart from this process: it goes on when this ends,
/// and holds none of its handles (`ssh`'s pipes among them), so its session can end.
fn start(dir: &Path) -> Result<(), BridgeError> {
    std::fs::create_dir_all(dir).map_err(BridgeError::Start)?;
    let exe = std::env::current_exe().map_err(BridgeError::Start)?;
    #[cfg(windows)]
    {
        // A process made here would inherit every handle this one may pass on, ssh's pipes too,
        // and keep them open. Start-Process launches it through the shell, which passes none.
        let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
        let arguments = format!("'run','--data','\"{}\"'", dir.display().to_string().replace('\'', "''"));
        let script = format!("Start-Process -WindowStyle Hidden -FilePath {} -ArgumentList {arguments}", quote(&exe));
        let status = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(BridgeError::Start)?;
        if !status.success() {
            return Err(BridgeError::Start(std::io::Error::other(format!(
                "PowerShell's Start-Process failed ({status})"
            ))));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        // Here a child gets only the descriptors it is given: every other closes on exec.
        let mut command = Command::new(exe);
        command.arg("run").arg("--data").arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Its own group: what ends the ssh session's doesn't reach it.
            command.process_group(0);
        }
        command.spawn().map(drop).map_err(BridgeError::Start)
    }
}

/// Waits for the server just started to answer.
fn wait(dir: &Path) -> Result<(TcpStream, String), BridgeError> {
    let deadline = Instant::now() + START;
    while Instant::now() < deadline {
        if let Some(found) = connect(dir) {
            return Ok(found);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(BridgeError::Silent(dir.join("server.log").display().to_string()))
}
