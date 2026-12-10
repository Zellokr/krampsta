//! Finding Edge or Chrome on this machine and starting it without a window, with a fresh profile
//! of its own (never the user's, with their sign-ins), its DevTools on a free loopback port.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Overrides which browser runs: the path of a Chromium-based browser's executable.
pub const BROWSER_VAR: &str = "KRAMPSTA_BROWSER";
/// The page's size, in CSS pixels: what the agent sees and the panel shows.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 800;
/// How long the browser may take to open its DevTools port.
const START: Duration = Duration::from_secs(20);

/// A running browser: killed (its whole process tree) and its profile removed when dropped.
pub struct Launched {
    /// The browser's DevTools websocket.
    pub socket: String,
    process: Box<dyn process_wrap::tokio::ChildWrapper>,
    /// Removed by hand once the browser has let go of it (see `Drop`).
    profile: PathBuf,
}

impl Drop for Launched {
    /// Kills the browser, waits (briefly) for it to go, then removes its profile, which Windows
    /// won't delete while the browser still has files in it open.
    fn drop(&mut self) {
        // Already gone if this fails: the profile is removed all the same.
        let _ = self.process.start_kill();
        let deadline = Instant::now() + Duration::from_secs(3);
        while matches!(self.process.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        while let Err(e) = std::fs::remove_dir_all(&self.profile) {
            if e.kind() == std::io::ErrorKind::NotFound {
                return;
            }
            if Instant::now() >= deadline {
                eprintln!("krampsta: the browser's profile `{}` stays: {e}", self.profile.display());
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Where the browser is: [`BROWSER_VAR`], else Edge or Chrome where they install.
pub fn find() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os(BROWSER_VAR).filter(|p| !p.is_empty()) {
        let path = PathBuf::from(path);
        return if path.is_file() {
            Ok(path)
        } else {
            Err(format!("{BROWSER_VAR} names `{}`, which isn't a file", path.display()))
        };
    }
    candidates().into_iter().find(|p| p.is_file()).ok_or_else(|| {
        format!("no Edge or Chrome was found: install one, or set {BROWSER_VAR} to a Chromium-based browser")
    })
}

/// Where Chromium-based browsers install, most likely first.
fn candidates() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if cfg!(windows) {
        let roots = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"];
        let apps = [r"Microsoft\Edge\Application\msedge.exe", r"Google\Chrome\Application\chrome.exe"];
        for app in apps {
            for root in roots.iter().filter_map(std::env::var_os) {
                found.push(Path::new(&root).join(app));
            }
        }
    } else if cfg!(target_os = "macos") {
        found.push("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into());
        found.push("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge".into());
        found.push("/Applications/Chromium.app/Contents/MacOS/Chromium".into());
    } else {
        let names = ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"];
        let path = std::env::var_os("PATH").unwrap_or_default();
        for name in names {
            found.extend(std::env::split_paths(&path).map(|dir| dir.join(name)));
        }
    }
    found
}

/// The flags it starts with: no window, no first-run pages, no sync, a fixed page size.
fn args(profile: &Path) -> Vec<String> {
    vec![
        "--headless=new".into(),
        "--remote-debugging-port=0".into(),
        format!("--user-data-dir={}", profile.display()),
        format!("--window-size={WIDTH},{HEIGHT}"),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
        "--disable-sync".into(),
        "--disable-extensions".into(),
        "--mute-audio".into(),
        "--hide-scrollbars".into(),
        "about:blank".into(),
    ]
}

/// Starts the browser and waits for its DevTools port.
pub async fn start() -> Result<Launched, String> {
    let program = find()?;
    let profile = tempfile::Builder::new()
        .prefix("krampsta-browser-")
        .tempdir()
        .map_err(|e| format!("the browser's profile folder can't be made: {e}"))?;
    let mut command = tokio::process::Command::new(&program);
    command
        .args(args(profile.path()))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut wrapped = process_wrap::tokio::CommandWrap::from(command);
    #[cfg(windows)]
    {
        use process_wrap::tokio::{CreationFlags, JobObject};
        use windows::Win32::System::Threading::CREATE_NO_WINDOW;
        wrapped.wrap(CreationFlags(CREATE_NO_WINDOW)).wrap(JobObject);
    }
    #[cfg(unix)]
    wrapped.wrap(process_wrap::tokio::ProcessGroup::leader());
    wrapped.wrap(process_wrap::tokio::KillOnDrop);
    let mut process = wrapped.spawn().map_err(|e| format!("`{}` didn't start: {e}", program.display()))?;

    // The browser writes the port it picked, and the socket's path, into its profile.
    let port_file = profile.path().join("DevToolsActivePort");
    let deadline = Instant::now() + START;
    loop {
        if let Ok(text) = tokio::fs::read_to_string(&port_file).await
            && let Some(socket) = socket(&text)
        {
            return Ok(Launched { socket, process, profile: profile.keep() });
        }
        if let Ok(Some(status)) = process.try_wait() {
            return Err(format!("`{}` closed as it started ({status})", program.display()));
        }
        if Instant::now() > deadline {
            return Err(format!("`{}` didn't open its DevTools in {} s", program.display(), START.as_secs()));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The websocket a `DevToolsActivePort` file names: its port, then its path.
fn socket(file: &str) -> Option<String> {
    let mut lines = file.lines();
    let port: u16 = lines.next()?.trim().parse().ok()?;
    let path = lines.next()?.trim();
    path.starts_with('/').then(|| format!("ws://127.0.0.1:{port}{path}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn the_port_file_names_the_socket_once_it_is_whole() {
        let whole = "53412\n/devtools/browser/9f1c\n";
        assert_eq!(socket(whole).as_deref(), Some("ws://127.0.0.1:53412/devtools/browser/9f1c"));
        // Read while the browser is still writing it.
        assert_eq!(socket("53412\n"), None);
        assert_eq!(socket(""), None);
    }

    #[test]
    fn it_never_uses_the_users_profile_and_has_no_window() {
        let args = args(Path::new("/tmp/p"));
        assert!(args.contains(&"--headless=new".to_owned()));
        assert!(args.iter().any(|a| a == "--user-data-dir=/tmp/p"));
    }
}
