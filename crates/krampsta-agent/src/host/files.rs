//! The host's file chores outside runs: putting files back for a rewind, and opening a file
//! with the system's application. Both run off the UI thread.

use krampsta_core::{Restore, SessionId};

use super::{AgentHost, Restored};
use crate::AgentError;

impl AgentHost {
    /// Puts files back for a rewind of `session`, one after another, off the UI thread; the
    /// answer arrives through [`drain_restores`](Self::drain_restores).
    pub fn restore_files(&mut self, session: SessionId, restores: Vec<Restore>) -> Result<(), AgentError> {
        let tools = self.tools.clone().ok_or_else(|| AgentError::Runtime("there is no project to restore".into()))?;
        let (tx, notify) = (self.restores_tx.clone(), self.notify.clone());
        self.runtime()?.spawn(async move {
            let job = tokio::task::spawn_blocking(move || {
                let mut done = Restored { session, restored: 0, failures: Vec::new() };
                for r in &restores {
                    match tools.restore(&r.path, &r.expected, r.content.as_deref()) {
                        Ok(()) => done.restored += 1,
                        Err(why) => done.failures.push(why),
                    }
                }
                done
            });
            let done = job.await.unwrap_or_else(|e| Restored {
                session,
                restored: 0,
                failures: vec![format!("putting the files back stopped abnormally: {e}")],
            });
            if tx.send(done).is_ok() {
                notify();
            }
        });
        Ok(())
    }

    pub fn drain_restores(&mut self) -> Vec<Restored> {
        self.restores_rx.try_iter().collect()
    }

    /// Opens `path` (a file of the project) with the application the system has for it, off
    /// the UI thread. A failure is only logged: the user sees nothing open and can try again.
    pub fn open_path(&mut self, path: std::path::PathBuf) -> Result<(), AgentError> {
        self.runtime()?.spawn(async move {
            let opened = tokio::task::spawn_blocking(move || system_open(&path)).await;
            match opened {
                Ok(Ok(())) => {}
                Ok(Err(why)) => eprintln!("krampsta: {why}"),
                Err(e) => eprintln!("krampsta: opening the file stopped abnormally: {e}"),
            }
        });
        Ok(())
    }
}

/// Hands `path` to the system's opener: `explorer` on Windows, `open` on macOS, `xdg-open`
/// elsewhere. Only a file that exists is opened.
fn system_open(path: &std::path::Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("{} is not a file that can be opened", path.display()));
    }
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|e| format!("could not open {} with {opener}: {e}", path.display()))
}
