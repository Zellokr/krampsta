//! The Windows sandbox for Krampsta's commands, as Codex's "restricted token" sandbox does it.
//!
//! A command starts with a *write-restricted* copy of Krampsta's own token: it reads and runs
//! what the user can, but a write must also be allowed to one of the token's restricting SIDs —
//! a SID of Krampsta's own for each folder it may write in (random, kept in `sandbox-sids.json`),
//! the session's logon SID and *Everyone*. Each of those folders gets an inheritable ACE that
//! lets its SID write, so the folders and what is in them stay writable and the rest of the disk
//! doesn't (anything that grants writing to *Everyone* stays writable, as it is for anyone).
//!
//! A SID per folder, not one for all: an ACE stays on the disk, and a folder taken off the list
//! keeps it, but the next token no longer carries that SID, so it can't write there any more.
//!
//! The ACE is added once (the first command checks it and finds it) and Windows copies it to
//! everything already in the folder: in a big project, the first command waits for that.
//!
//! The token can't write in the registry (HKCU) either, and the process it starts gets a
//! default DACL that only its logon session can open, so commands can't reach each other's
//! processes. This is the only crate of Krampsta where `unsafe` is allowed: Win32 needs it.

#![cfg(windows)]

mod acl;
mod pipe;
mod process;
mod sid;
mod token;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub use acl::grant_write;
pub use pipe::output_pipe;
pub use process::{Launch, Process, command_line, wait_for};
pub use sid::Sid;
pub use token::Token;

/// One grant at a time, Krampsta-wide: the SIDs file is read and written whole, and the first
/// grant on a big folder takes a while (a second command waits instead of doing it again).
static PREPARING: Mutex<()> = Mutex::new(());

/// The token for a command that writes only in `project` and `writable`: each folder that
/// exists gets its SID's ACE (if it lacks it) and its SID goes in the token. A folder whose ACE
/// can't be added (the user may not change its permissions) is left out; the project can't,
/// and then this fails. `sids` is the file that keeps the SIDs (None: new ones each time).
pub fn prepare(project: &Path, writable: &[PathBuf], sids: Option<&Path>) -> io::Result<Token> {
    let _one = PREPARING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut store = Store::load(sids)?;
    let mut granted = Vec::new();
    for folder in std::iter::once(project).chain(writable.iter().map(PathBuf::as_path)) {
        let Ok(real) = std::fs::canonicalize(folder) else { continue };
        let sid = store.sid_for(&real)?;
        match grant_write(&real, &sid) {
            Ok(_) => granted.push(sid),
            Err(e) if folder == project => {
                return Err(io::Error::new(
                    e.kind(),
                    format!("could not let commands write in {}: {e}", folder.display()),
                ));
            }
            Err(_) => {}
        }
    }
    if granted.is_empty() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("{} does not exist", project.display())));
    }
    store.save()?;
    Token::write_restricted(&granted)
}

/// The SIDs of the folders, by their real path, as `sandbox-sids.json` keeps them.
struct Store {
    path: Option<PathBuf>,
    sids: BTreeMap<String, String>,
    changed: bool,
}

impl Store {
    fn load(path: Option<&Path>) -> io::Result<Store> {
        let sids = match path.map(std::fs::read_to_string) {
            Some(Ok(text)) => serde_json::from_str(&text).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} is not valid: {e}", path.unwrap_or(Path::new("")).display()),
                )
            })?,
            Some(Err(e)) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => BTreeMap::new(),
        };
        Ok(Store { path: path.map(Path::to_owned), sids, changed: false })
    }

    /// The SID for `folder` (a real path), made now if it has none yet.
    fn sid_for(&mut self, folder: &Path) -> io::Result<Sid> {
        let key = folder.to_string_lossy().to_lowercase();
        if let Some(sid) = self.sids.get(&key) {
            return Sid::parse(sid);
        }
        let text = Sid::random_text()?;
        let sid = Sid::parse(&text)?;
        self.sids.insert(key, text);
        self.changed = true;
        Ok(sid)
    }

    /// Writes the SIDs back if there are new ones (to a temporary file first, then renamed).
    fn save(&self) -> io::Result<()> {
        let (Some(path), true) = (&self.path, self.changed) else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(&self.sids).map_err(io::Error::other)?;
        let partial = path.with_extension("json.partial");
        std::fs::write(&partial, text)?;
        std::fs::rename(&partial, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_keeps_its_sid_and_each_folder_has_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sandbox-sids.json");
        let (a, b) = (Path::new(r"C:\project"), Path::new(r"C:\other"));
        let mut store = Store::load(Some(&file)).unwrap();
        let (first, other) = (store.sid_for(a).unwrap(), store.sid_for(b).unwrap());
        assert_ne!(first.to_string(), other.to_string());
        store.save().unwrap();
        let mut again = Store::load(Some(&file)).unwrap();
        assert_eq!(again.sid_for(a).unwrap().to_string(), first.to_string());
        assert_eq!(
            again.sid_for(Path::new(r"c:\PROJECT")).unwrap().to_string(),
            first.to_string(),
            "paths compare without case"
        );
        assert!(first.to_string().starts_with("S-1-5-21-"), "{first}");
    }

    /// Runs PowerShell's `script` in `folder` with `token`; its exit code, output and errors.
    fn powershell(token: &Token, folder: &Path, script: &str) -> (u32, String, String) {
        use std::ffi::OsStr;
        use std::io::Read;

        let args = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script].map(OsStr::new).to_vec();
        let launch =
            Launch { program: OsStr::new("powershell.exe"), args, cwd: folder, env: std::env::vars_os().collect() };
        let (mut out, out_w) = std::io::pipe().unwrap();
        let (mut err, err_w) = std::io::pipe().unwrap();
        let stdin = std::fs::File::open("NUL").unwrap();
        let process = Process::spawn(token, &launch, stdin.into(), out_w.into(), err_w.into()).unwrap();
        // In the console's code page, not UTF-8 (the tests print ASCII markers).
        let (mut said, mut complained) = (Vec::new(), Vec::new());
        out.read_to_end(&mut said).unwrap();
        err.read_to_end(&mut complained).unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        (process.wait().unwrap(), text(&said), text(&complained))
    }

    #[test]
    fn a_command_writes_in_the_project_and_nowhere_else() {
        let (project, outside) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(project.path().join("old.txt"), "before").unwrap();
        let token = prepare(project.path(), &[], None).unwrap();
        let escaped = outside.path().join("escaped.txt");
        // Markers, not Windows' messages: those come in the system's language.
        let script = format!(
            "Set-Content -Path new.txt -Value in; Add-Content -Path old.txt -Value after; Get-Content old.txt; \
             try {{ Set-Content -ErrorAction Stop -Path '{}' -Value out; 'ESCAPED' }} \
             catch {{ if ($_.Exception -is [UnauthorizedAccessException]) {{ 'DENIED' }} else {{ \"OTHER $_\" }} }}",
            escaped.display()
        );
        let (code, said, complained) = powershell(&token, project.path(), &script);
        assert!(said.contains("before") && said.contains("after"), "{said} {complained}");
        assert!(project.path().join("new.txt").exists(), "{complained}");
        assert!(said.contains("DENIED"), "{said} {complained}");
        assert!(!escaped.exists());
        assert_eq!(code, 0, "{complained}");
        assert!(std::fs::write(outside.path().join("later.txt"), "ok").is_ok(), "only the command is confined");
    }

    #[test]
    fn killing_a_command_ends_it() {
        let project = tempfile::tempdir().unwrap();
        let token = prepare(project.path(), &[], None).unwrap();
        let args = ["-NoProfile", "-Command", "Start-Sleep 30"].map(std::ffi::OsStr::new).to_vec();
        let launch = Launch {
            program: std::ffi::OsStr::new("powershell.exe"),
            args,
            cwd: project.path(),
            env: std::env::vars_os().collect(),
        };
        let nul = || std::os::windows::io::OwnedHandle::from(std::fs::File::open("NUL").unwrap());
        let (_out, out_w) = std::io::pipe().unwrap();
        let (_err, err_w) = std::io::pipe().unwrap();
        let process = Process::spawn(&token, &launch, nul(), out_w.into(), err_w.into()).unwrap();
        assert_eq!(process.try_wait().unwrap(), None);
        process.kill().unwrap();
        assert_eq!(process.wait().unwrap(), 1);
    }

    #[test]
    fn a_broken_sids_file_is_an_error_not_new_sids() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sandbox-sids.json");
        std::fs::write(&file, "not json").unwrap();
        assert!(Store::load(Some(&file)).is_err());
    }
}
