//! Commands' sandbox: they read and run anything, but write only in the project, its Cargo build
//! folder, the temporary folders and the usual tool caches (`~/.cargo`, `~/.rustup`, `~/.cache`,
//! `~/.npm`), plus what the user adds in `permissions.json`. The caller prepares the shell
//! command (folder, environment) and [`start`] starts it, so each system confines it its own way:
//!
//! - Linux: the shell starts from a thread confined with Landlock, which the shell and everything
//!   it starts inherit. No `pre_exec` (that would need `unsafe`): the restriction is applied to a
//!   thread made for the spawn, which then ends. It also sets `no_new_privs`, so `sudo` and other
//!   setuid programs can't raise privileges inside it. `/dev` is writable too. A kernel without
//!   Landlock runs the command unconfined, and `commands.log` says so.
//! - macOS: the shell runs under `/usr/bin/sandbox-exec` with a Seatbelt profile that denies every
//!   write but those folders (by their real path: `/tmp` is `/private/tmp`), `/dev`, and the cache
//!   folder beside `$TMPDIR` that clang and Apple's tools use. Without `sandbox-exec` the command
//!   runs unconfined, and `commands.log` says so.
//! - Windows: `krampsta-sandbox-windows` starts the shell with a write-restricted token, and each
//!   folder grants its own SID the right to write (see that crate). The temporary folder is one
//!   of the commands' own (`%TEMP%\krampsta-sandbox`, as `TEMP` and `TMP`), not the user's, and
//!   npm's cache is `%LOCALAPPDATA%\npm-cache`. The registry (HKCU) isn't writable either. If the
//!   token can't be made, the command runs unconfined, and `commands.log` says so.
//!
//! ```json
//! { "sandbox": { "enabled": true, "writable": ["~/.gradle", "/opt/tools/state"] } }
//! ```

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

/// Whether this system has a sandbox for commands.
pub const SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos", windows));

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

pub use krampsta_agent::command::Confinement;

/// The user's folders the sandbox needs: the home folder (tool caches), the cache folder, and
/// Krampsta's config folder (on Windows, the folders' SIDs). Tests leave them out, so their
/// commands don't touch the user's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    pub home: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub config: Option<PathBuf>,
}

impl Places {
    pub fn user() -> Places {
        Places {
            home: dirs::home_dir(),
            cache: dirs::cache_dir(),
            config: dirs::config_dir().map(|d| d.join("krampsta")),
        }
    }
}

/// Where a command may write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sandbox {
    pub(crate) required: bool,
    /// The project first, then the other folders.
    writable: Vec<PathBuf>,
    /// The commands' own temporary folder (`TEMP`, `TMP`).
    #[cfg(windows)]
    temp: Option<PathBuf>,
    /// The file that keeps the folders' SIDs.
    #[cfg(windows)]
    sids: Option<PathBuf>,
}

impl Sandbox {
    /// The sandbox for a command in `root` (and building in `cargo_target`), or `None` when
    /// the user turned it off or this system has none.
    pub fn for_command(
        root: &Path,
        cargo_target: Option<&Path>,
        rules: &SandboxRules,
        places: &Places,
    ) -> Option<Sandbox> {
        if !rules.enabled || !SUPPORTED {
            return None;
        }
        let mut writable = vec![root.to_owned()];
        writable.extend(cargo_target.map(Path::to_owned));
        if let Some(home) = &places.home {
            writable.extend([".cargo", ".rustup", ".npm", ".cache"].map(|d| home.join(d)));
        }
        writable.extend(rules.writable.iter().map(|w| expand(w, places.home.as_deref())));
        Some(Sandbox::with_system_folders(writable, places))
    }

    /// A sandbox that writes only in `writable` (the project first).
    #[cfg_attr(not(test), expect(dead_code, reason = "tests confine commands to their own folders"))]
    pub fn writing_in(writable: Vec<PathBuf>) -> Sandbox {
        #[cfg(windows)]
        {
            let mut writable = writable;
            let temp = commands_temp();
            writable.extend(temp.clone());
            Sandbox { required: false, writable, temp, sids: None }
        }
        #[cfg(not(windows))]
        Sandbox { required: false, writable }
    }

    /// Adds the temporary folders, `/dev` and the cache folder.
    #[cfg(not(windows))]
    fn with_system_folders(mut writable: Vec<PathBuf>, places: &Places) -> Sandbox {
        let temp = std::env::temp_dir();
        // macOS: clang's module cache and Apple's tools write beside `$TMPDIR` (`…/T` and `…/C`).
        if cfg!(target_os = "macos") && temp.file_name() == Some("T".as_ref()) {
            writable.extend(temp.parent().map(|p| p.join("C")));
        }
        writable.extend([temp, "/tmp".into(), "/var/tmp".into(), "/dev".into()]);
        writable.extend(places.cache.clone());
        Sandbox { required: false, writable }
    }

    /// Adds the commands' own temporary folder and npm's cache. Not the user's temporary
    /// folder, nor the whole cache folder: they hold everything else's files, and the first
    /// grant would walk them all.
    #[cfg(windows)]
    fn with_system_folders(mut writable: Vec<PathBuf>, places: &Places) -> Sandbox {
        let temp = commands_temp();
        writable.extend(temp.clone());
        writable.extend(places.cache.as_ref().map(|c| c.join("npm-cache")));
        Sandbox { required: false, writable, temp, sids: places.config.as_ref().map(|c| c.join("sandbox-sids.json")) }
    }
}

/// The commands' own temporary folder on Windows, `%TEMP%\krampsta-sandbox`, made if missing.
/// They need one they can write in: Windows PowerShell checks its language mode by writing a
/// script there, and without it runs "constrained" (no `[Console]::OutputEncoding = …`).
#[cfg(windows)]
fn commands_temp() -> Option<PathBuf> {
    let temp = std::env::temp_dir().join("krampsta-sandbox");
    match std::fs::create_dir_all(&temp) {
        Ok(()) => Some(temp),
        Err(e) => {
            eprintln!("krampsta: no temporary folder for commands ({}): {e}", temp.display());
            None
        }
    }
}

/// What `start`'s `spawn` makes. On Windows the sandbox starts a confined command itself, not
/// through `spawn`, and turns it into the same thing.
pub trait Spawned: Sized {
    #[cfg(windows)]
    fn restricted(started: std::io::Result<crate::restricted::Started>) -> Self;
}

#[cfg(not(windows))]
impl<T> Spawned for T {}

#[cfg(windows)]
impl Spawned for std::io::Result<Box<dyn process_wrap::std::ChildWrapper>> {
    fn restricted(started: std::io::Result<crate::restricted::Started>) -> Self {
        started.map(|s| Box::new(crate::restricted::StdChild::from(s)) as Box<dyn process_wrap::std::ChildWrapper>)
    }
}

#[cfg(windows)]
impl Spawned for std::io::Result<Box<dyn process_wrap::tokio::ChildWrapper>> {
    fn restricted(started: std::io::Result<crate::restricted::Started>) -> Self {
        let child = started.and_then(crate::restricted::TokioChild::try_from)?;
        Ok(Box::new(child))
    }
}

/// Starts `cmd` (the shell, its folder and environment set), confined by `sandbox` if any:
/// `spawn` adds the pipes and starts it, or what the sandbox put around it.
pub fn start<T: Spawned + Send>(
    sandbox: Option<&Sandbox>,
    cmd: Command,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    match sandbox {
        Some(sandbox) => confined(sandbox, cmd, spawn),
        None => Ok((spawn(cmd), Confinement::Off)),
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
    sandbox: &Sandbox,
    cmd: Command,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let confinement = landlock(&sandbox.writable);
                if sandbox.required && confinement != Confinement::Full {
                    return Err("command refused: Landlock not fully enforced".to_owned());
                }
                Ok((spawn(cmd), confinement))
            })
            .join()
            .map_err(|_| "the sandboxed start of the command failed".to_owned())?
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

/// Starts the shell under `sandbox-exec`, with a profile that writes only beneath `writable`,
/// keeping the command's folder and environment.
#[cfg(target_os = "macos")]
fn confined<T: Send>(
    sandbox: &Sandbox,
    cmd: Command,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    if !Path::new(SANDBOX_EXEC).exists() {
        if sandbox.required {
            return Err("command refused: sandbox-exec unavailable".into());
        }
        return Ok((spawn(cmd), Confinement::Unavailable));
    }
    let mut sandboxed = Command::new(SANDBOX_EXEC);
    sandboxed.arg("-p").arg(profile(&sandbox.writable)).arg(cmd.get_program()).args(cmd.get_args());
    for (name, value) in cmd.get_envs() {
        match value {
            Some(value) => sandboxed.env(name, value),
            None => sandboxed.env_remove(name),
        };
    }
    if let Some(dir) = cmd.get_current_dir() {
        sandboxed.current_dir(dir);
    }
    Ok((spawn(sandboxed), Confinement::Full))
}

/// Starts the shell with a write-restricted token. When the token can't be made (the project's
/// permissions can't be changed), it runs unconfined, as without Landlock on Linux.
#[cfg(windows)]
fn confined<T: Spawned>(
    sandbox: &Sandbox,
    cmd: Command,
    spawn: impl FnOnce(Command) -> T,
) -> Result<(T, Confinement), String> {
    let Some((project, others)) = sandbox.writable.split_first() else {
        if sandbox.required {
            return Err("command refused: missing sandbox project".into());
        }
        return Ok((spawn(cmd), Confinement::Off));
    };
    match krampsta_sandbox_windows::prepare(project, others, sandbox.sids.as_deref()) {
        Ok(token) => {
            let started = crate::restricted::spawn(&token, &cmd, sandbox.temp.as_deref());
            Ok((T::restricted(started), Confinement::Full))
        }
        Err(e) if sandbox.required => Err(format!("command refused: sandbox unavailable: {e}")),
        Err(e) => {
            eprintln!("krampsta: the command runs without a sandbox: {e}");
            Ok((spawn(cmd), Confinement::Unavailable))
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn confined<T: Send>(
    _: &Sandbox,
    cmd: Command,
    spawn: impl FnOnce(Command) -> T + Send,
) -> Result<(T, Confinement), String> {
    Ok((spawn(cmd), Confinement::Off))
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

    #[cfg(windows)]
    #[test]
    fn required_sandbox_never_starts_an_unrestricted_shell() {
        let sandbox = Sandbox { required: true, writable: Vec::new(), temp: None, sids: None };
        type Child = std::io::Result<Box<dyn process_wrap::std::ChildWrapper>>;
        let result = confined::<Child>(&sandbox, Command::new("cmd"), |_| panic!("unrestricted spawn"));
        assert!(result.is_err());
    }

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
        assert_eq!(Sandbox::for_command(Path::new("/p"), None, &off, &Places::default()), None);
        let on = Sandbox::for_command(Path::new("/p"), None, &SandboxRules::default(), &Places::default());
        assert_eq!(on.is_some(), SUPPORTED, "on where this system has a sandbox, and only there");
    }

    #[test]
    fn the_project_comes_first_then_its_build_and_the_tool_caches() {
        let places = Places { home: Some(PathBuf::from("/home/me")), cache: None, config: None };
        let rules = SandboxRules { enabled: true, writable: vec!["~/.gradle".into()] };
        let sandbox = Sandbox::for_command(Path::new("/p"), Some(Path::new("/t")), &rules, &places).unwrap();
        let home = Path::new("/home/me");
        assert_eq!(sandbox.writable[..3], [PathBuf::from("/p"), PathBuf::from("/t"), home.join(".cargo")]);
        assert!(sandbox.writable.contains(&home.join(".gradle")));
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
        let mut cmd = crate::command::shell(&format!("echo yes > in.txt; echo no > '{}'", outside_file.display()));
        cmd.current_dir(project.path());
        let (output, confinement) = start(Some(&sandbox), cmd, |mut cmd| cmd.output()).unwrap();
        if confinement == Confinement::Unavailable {
            // CI's machines (Linux, macOS, Windows) all confine: there a skip would hide a break.
            assert!(std::env::var_os("CI").is_none(), "CI's machines must confine commands");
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
