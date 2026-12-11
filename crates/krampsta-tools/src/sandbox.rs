//! Commands' sandbox: they read and run anything, but write only in the project, its Cargo build
//! folder, the temporary folders, `/dev` and the usual tool caches (`~/.cargo`, `~/.rustup`,
//! `~/.cache`, `~/.npm`), plus what the user adds in `permissions.json`. The sandbox builds the
//! shell command itself ([`start`]), so each system confines it its own way:
//!
//! - Linux: the shell starts from a thread confined with Landlock, which the shell and everything
//!   it starts inherit. No `pre_exec` (that would need `unsafe`): the restriction is applied to a
//!   thread made for the spawn, which then ends. It also sets `no_new_privs`, so `sudo` and other
//!   setuid programs can't raise privileges inside it. A kernel without Landlock runs the command
//!   unconfined, and `commands.log` says so.
//! - macOS: the shell runs under `/usr/bin/sandbox-exec` with a Seatbelt profile that denies every
//!   write but those folders (by their real path: `/tmp` is `/private/tmp`), plus the cache folder
//!   beside `$TMPDIR` that clang and Apple's tools use. Without `sandbox-exec` the command runs
//!   unconfined, and `commands.log` says so.
//! - Windows has no sandbox yet: confining a process there needs Win32 calls (`unsafe`).
//!
//! ```json
//! { "sandbox": { "enabled": true, "writable": ["~/.gradle", "/opt/tools/state"] } }
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::command::shell;

/// Whether this system has a sandbox for commands.
pub const SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// The user's sandbox settings (`sandbox` in `permissions.json`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxRules {
    /// On unless the user turns it off.
    #[serde(default = "on")]
    pub enabled: bool,
    /// More folders commands may write in (`~` is the home folder).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub writable: Vec<String>,
}

fn on() -> bool {
    true
}

impl Default for SandboxRules {
    fn default() -> Self {
        SandboxRules { enabled: true, writable: Vec::new() }
    }
}

impl SandboxRules {
    pub fn is_default(&self) -> bool {
        *self == SandboxRules::default()
    }
}

/// How confined a command ran, for `commands.log`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(
    not(target_os = "linux"),
    expect(
        dead_code,
        reason = "only Landlock enforces part of a sandbox; Windows has none, so every command runs `Off`"
    )
)]
pub enum Confinement {
    /// Every restriction asked for holds.
    Full,
    /// The kernel enforces only part of it (an older Landlock).
    Partial,
    /// The system can't confine it; it ran without.
    Unavailable,
    /// The user turned the sandbox off, or this system has none.
    Off,
}

impl Confinement {
    pub fn describe(&self) -> &'static str {
        match self {
            Confinement::Full => "on",
            Confinement::Partial => "partial",
            Confinement::Unavailable => "unavailable on this system",
            Confinement::Off => "off",
        }
    }
}

/// Where a command may write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sandbox {
    writable: Vec<PathBuf>,
}

impl Sandbox {
    /// The sandbox for a command in `root` (and building in `cargo_target`), or `None` when
    /// the user turned it off or this system has none.
    pub fn for_command(root: &Path, cargo_target: Option<&Path>, rules: &SandboxRules) -> Option<Sandbox> {
        if !rules.enabled || !SUPPORTED {
            return None;
        }
        let home = dirs::home_dir();
        let temp = std::env::temp_dir();
        let mut writable = vec![root.to_owned(), "/tmp".into(), "/var/tmp".into(), "/dev".into()];
        // macOS: clang's module cache and Apple's tools write beside `$TMPDIR` (`…/T` and `…/C`).
        if cfg!(target_os = "macos") && temp.file_name() == Some("T".as_ref()) {
            writable.extend(temp.parent().map(|p| p.join("C")));
        }
        writable.push(temp);
        writable.extend(cargo_target.map(Path::to_owned));
        writable.extend(dirs::cache_dir());
        if let Some(home) = &home {
            writable.extend([".cargo", ".rustup", ".npm", ".cache"].map(|d| home.join(d)));
        }
        writable.extend(rules.writable.iter().map(|w| expand(w, home.as_deref())));
        Some(Sandbox::writing_in(writable))
    }

    /// A sandbox that writes only in `writable`.
    pub fn writing_in(writable: Vec<PathBuf>) -> Sandbox {
        Sandbox { writable }
    }
}

/// Starts the shell running `command`, confined by `sandbox` if any: `spawn` gets the command
/// to start (the shell's, or the sandbox's around it), adds its folder, environment and pipes,
/// and starts it.
pub fn start<T: Send>(
    sandbox: Option<&Sandbox>,
    command: &str,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    match sandbox {
        Some(sandbox) => confined(&sandbox.writable, command, spawn),
        None => Ok((spawn(shell(command)), Confinement::Off)),
    }
}

/// `~/x` as a path in the home folder.
fn expand(path: &str, home: Option<&Path>) -> PathBuf {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// Starts the shell from a thread confined with Landlock: read and run everywhere, write only
/// beneath `writable` (the folders that exist). Only that thread is confined, and it ends.
#[cfg(target_os = "linux")]
fn confined<T: Send>(
    writable: &[PathBuf],
    command: &str,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let confinement = landlock(writable);
                (spawn(shell(command)), confinement)
            })
            .join()
            .map_err(|_| "the sandboxed start of the command failed".to_owned())
    })
}

#[cfg(target_os = "linux")]
fn landlock(writable: &[PathBuf]) -> Confinement {
    use landlock::{
        ABI, Access, AccessFs, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, path_beneath_rules,
    };

    let abi = ABI::V5;
    let existing: Vec<&PathBuf> = writable.iter().filter(|p| p.exists()).collect();
    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .and_then(|r| r.create())
        .and_then(|r| r.add_rules(path_beneath_rules(["/"], AccessFs::from_read(abi))))
        .and_then(|r| r.add_rules(path_beneath_rules(existing, AccessFs::from_all(abi))))
        .and_then(|r| r.restrict_self());
    match status.map(|s| s.ruleset) {
        Ok(RulesetStatus::FullyEnforced) => Confinement::Full,
        Ok(RulesetStatus::PartiallyEnforced) => Confinement::Partial,
        Ok(RulesetStatus::NotEnforced) | Err(_) => Confinement::Unavailable,
    }
}

/// Where macOS keeps the tool that runs a program under a Seatbelt profile.
#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Starts the shell under `sandbox-exec`, with a profile that writes only beneath `writable`.
#[cfg(target_os = "macos")]
fn confined<T: Send>(
    writable: &[PathBuf],
    command: &str,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    let shell = shell(command);
    if !Path::new(SANDBOX_EXEC).exists() {
        return Ok((spawn(shell), Confinement::Unavailable));
    }
    let mut sandboxed = Command::new(SANDBOX_EXEC);
    sandboxed.arg("-p").arg(profile(writable)).arg(shell.get_program()).args(shell.get_args());
    Ok((spawn(sandboxed), Confinement::Full))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn confined<T: Send>(
    _: &[PathBuf],
    command: &str,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    Ok((spawn(shell(command)), Confinement::Off))
}

/// The Seatbelt profile: everything allowed but writing, which only `writable` may. Seatbelt
/// checks a file's real path, so a folder that exists goes by its own (`/tmp` → `/private/tmp`);
/// one that doesn't yet keeps its name, and the command may create it. The last rule that
/// matches wins.
#[cfg(any(target_os = "macos", test))]
fn profile(writable: &[PathBuf]) -> String {
    let mut profile = String::from("(version 1)\n(allow default)\n(deny file-write*)\n(allow file-write*");
    for path in writable {
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let quoted = real.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
        profile.push_str(&format!("\n  (subpath \"{quoted}\")"));
    }
    profile.push_str(")\n");
    profile
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_default_to_on_and_read_from_json() {
        let rules: SandboxRules = serde_json::from_str("{}").unwrap();
        assert!(rules.enabled && rules.is_default());
        let off: SandboxRules = serde_json::from_str(r#"{"enabled": false, "writable": ["~/.gradle"]}"#).unwrap();
        assert!(!off.enabled);
        assert_eq!(expand("~/.gradle", Some(Path::new("/home/me"))), PathBuf::from("/home/me/.gradle"));
        assert_eq!(expand("/opt/x", Some(Path::new("/home/me"))), PathBuf::from("/opt/x"));
    }

    #[test]
    fn turned_off_there_is_no_sandbox() {
        let off = SandboxRules { enabled: false, writable: Vec::new() };
        assert_eq!(Sandbox::for_command(Path::new("/p"), None, &off), None);
        let on = Sandbox::for_command(Path::new("/p"), None, &SandboxRules::default());
        assert_eq!(on.is_some(), SUPPORTED, "on where this system has a sandbox, and only there");
    }

    #[test]
    fn the_seatbelt_profile_denies_writes_but_in_the_writable_folders() {
        let profile = profile(&[PathBuf::from("/no/such/project"), PathBuf::from("/odd \"name\"\\dir")]);
        assert!(profile.starts_with("(version 1)\n(allow default)\n(deny file-write*)\n"), "{profile}");
        // The allow comes after the deny: in Seatbelt the last rule that matches wins.
        assert!(profile.contains("(allow file-write*\n  (subpath \"/no/such/project\")"), "{profile}");
        assert!(profile.contains(r#"(subpath "/odd \"name\"\\dir"))"#), "quotes and backslashes escaped: {profile}");
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn writes_outside_the_writable_folders_fail_and_inside_succeed() {
        let (project, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let sandbox = Sandbox::writing_in(vec![project.path().to_owned()]);
        let outside_file = outside.path().join("out.txt");
        let script = format!("echo yes > in.txt; echo no > '{}'", outside_file.display());
        let (output, confinement) =
            start(Some(&sandbox), &script, |mut cmd| cmd.current_dir(project.path()).output()).unwrap();
        if confinement == Confinement::Unavailable {
            eprintln!("this system can't confine commands; skipping");
            return;
        }
        let output = output.unwrap();
        let said = String::from_utf8_lossy(&output.stderr).to_ascii_lowercase();
        assert!(said.contains("permission denied") || said.contains("operation not permitted"), "{said}");
        assert!(project.path().join("in.txt").exists());
        assert!(!outside_file.exists());
        assert!(std::fs::write(outside.path().join("later.txt"), "ok").is_ok(), "only the command is confined");
    }
}
