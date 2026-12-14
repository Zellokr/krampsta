//! `search` through a ripgrep-compatible program the user picked (ripgrep itself, bgrep…),
//! instead of the built-in walk: it runs with `--json`, in the commands' sandbox, and what it
//! prints becomes the same [`Hits`] the built-in search makes, so pages, cursors and the caps
//! work the same.
//!
//! It searches the files on disk, so a search over pending edits stays built in
//! ([`super::run`] decides). Files of secrets are still never shown: the program may read them,
//! but their lines are dropped here, before anything reaches the model.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use base64::Engine as _;
use krampsta_agent::CancellationToken;
use serde::Deserialize;

use super::{Hits, MAX_FOUND, MAX_LINE_CHARS, stamp};
use crate::overlay::Overlay;
use crate::project::Project;
use crate::read::push_cut;
use crate::sandbox::Sandbox;

/// The program `search` runs, and the sandbox it runs in.
#[derive(Clone, Debug)]
pub struct External {
    pub program: PathBuf,
    pub sandbox: Option<Sandbox>,
}

/// What to search for, as the tool was asked.
pub(super) struct Query<'a> {
    pub pattern: &'a str,
    pub base: &'a Path,
    pub literal: bool,
    pub glob: Option<&'a str>,
    pub case_sensitive: Option<bool>,
    pub context: usize,
    pub paths_only: bool,
}

/// The most of the program's error output kept, to explain a failure.
const MAX_STDERR: usize = 4 * 1024;

/// The arguments for `query`, run from the project's root: the same files the built-in walk
/// visits (hidden ones too, `.gitignore` even outside Git, never `.git`).
fn arguments(project: &Project, query: &Query<'_>) -> Vec<String> {
    let mut args: Vec<String> = ["--json", "--hidden", "--no-require-git", "--glob", "!.git"].map(String::from).into();
    args.push(
        match query.case_sensitive {
            None => "--smart-case",
            Some(true) => "--case-sensitive",
            Some(false) => "--ignore-case",
        }
        .into(),
    );
    if query.literal {
        args.push("--fixed-strings".into());
    }
    if query.paths_only {
        // One match is enough to name the file, as the built-in search stops at it.
        args.extend(["--max-count".into(), "1".into()]);
    } else if query.context > 0 {
        args.extend(["--context".into(), query.context.to_string()]);
    }
    if let Some(glob) = query.glob {
        args.extend(["--glob".into(), glob.into()]);
    }
    args.extend(["--regexp".into(), query.pattern.into()]);
    // Relative to the root, so the paths it prints are too (no `\\?\` prefix on Windows).
    if let Ok(relative) = query.base.strip_prefix(project.root())
        && !relative.as_os_str().is_empty()
    {
        args.extend(["--".into(), relative.to_string_lossy().into_owned()]);
    }
    args
}

/// One line of `--json` output; only what `search` uses.
#[derive(Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "lowercase")]
enum Message {
    Begin {
        path: Data,
    },
    Match {
        lines: Data,
        line_number: Option<u64>,
    },
    Context {
        lines: Data,
        line_number: Option<u64>,
    },
    End {},
    #[serde(other)]
    Other,
}

/// Text, or bytes that aren't UTF-8 (base64).
#[derive(Deserialize)]
struct Data {
    text: Option<String>,
    bytes: Option<String>,
}

impl Data {
    fn bytes(&self) -> Vec<u8> {
        match (&self.text, &self.bytes) {
            (Some(text), _) => text.as_bytes().to_vec(),
            (None, Some(b64)) => base64::engine::general_purpose::STANDARD.decode(b64).unwrap_or_default(),
            (None, None) => Vec::new(),
        }
    }

    fn path(&self, root: &Path) -> PathBuf {
        let raw = String::from_utf8_lossy(&self.bytes()).into_owned();
        let relative = raw.strip_prefix("./").or_else(|| raw.strip_prefix(".\\")).unwrap_or(&raw);
        root.join(relative)
    }
}

/// The file being read: its path, its lines so far, and its last match.
struct Current {
    file: PathBuf,
    lines: Vec<(u64, bool, String)>,
    last_match: Option<u64>,
}

/// Runs `query` with `external`: the files with matches (not yet sorted), and whether it ran to
/// its end rather than stopping at [`MAX_FOUND`].
pub(super) fn search(
    external: &External,
    project: &Project,
    overlay: &Overlay,
    query: &Query<'_>,
    cancel: &CancellationToken,
) -> Result<(Vec<Hits>, bool), String> {
    let name = external.program.display().to_string();
    // Found first, so a missing one says so on every system (macOS starts it through
    // `sandbox-exec`, which would only exit with an error of its own) and the sandbox gets a
    // full path.
    let program = locate(&external.program)
        .ok_or_else(|| format!("the search program `{name}` could not start: it is not a file, nor on the PATH"))?;
    let mut cmd = Command::new(&program);
    cmd.args(arguments(project, query));
    crate::command::prepare(&mut cmd, project.root());
    // The user's ripgrep config must not change what the agent sees.
    cmd.env_remove("RIPGREP_CONFIG_PATH");
    let (started, _) = crate::sandbox::start(external.sandbox.as_ref(), cmd, crate::command::spawn)?;
    let mut child = started.map_err(|e| format!("the search program `{name}` could not start: {e}"))?;

    let (tx, rx) = mpsc::sync_channel::<String>(256);
    let stdout = child.stdout().take().ok_or("the search program has no output")?;
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let stderr = child.stderr().take().map(|pipe| {
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            let _ = pipe.take(MAX_STDERR as u64).read_to_end(&mut kept);
            String::from_utf8_lossy(&kept).into_owned()
        })
    });

    let root = project.root();
    let (mut hits, mut count, mut current, mut stopped) = (Vec::new(), 0usize, None::<Current>, false);
    loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            return Err("stopped".into());
        }
        let line = match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // A line that isn't one of its messages (a warning on stdout) is skipped.
        let Ok(message) = serde_json::from_str::<Message>(&line) else { continue };
        let (lines, line_number, matched) = match message {
            Message::Begin { path } => {
                let file = path.path(root);
                // A file of secrets is never shown, nor counted against the cap, as built in.
                current =
                    (!crate::secrets::is_secret(&file)).then(|| Current { file, lines: Vec::new(), last_match: None });
                continue;
            }
            Message::End {} => {
                hits.extend(current.take().and_then(|c| finish(c, project, overlay)));
                if count >= MAX_FOUND {
                    stopped = true;
                    let _ = child.kill();
                    break;
                }
                continue;
            }
            Message::Match { lines, line_number } => (lines, line_number, true),
            Message::Context { lines, line_number } => (lines, line_number, false),
            Message::Other => continue,
        };
        let (Some(c), Some(number)) = (current.as_mut(), line_number) else { continue };
        let tail = c.last_match.is_some_and(|last| number - last <= query.context as u64);
        let matched = if matched && count < MAX_FOUND {
            count += 1;
            c.last_match = Some(number);
            true
        } else if tail || (!matched && count < MAX_FOUND) {
            // Past the cap a match is only context for the one before it, as built in.
            false
        } else {
            continue;
        };
        let mut text = String::new();
        if !query.paths_only {
            let bytes = lines.bytes();
            push_cut(&mut text, String::from_utf8_lossy(&bytes).trim_end_matches(['\n', '\r']), MAX_LINE_CHARS);
        }
        c.lines.push((number, matched, text));
    }
    hits.extend(current.take().and_then(|c| finish(c, project, overlay)));
    let status = child.wait().map_err(|e| format!("could not wait for the search program: {e}"))?;
    let errors = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
    // 0: matches, 1: none, 2: an error, which ripgrep also gives for one unreadable file among
    // many: only an error with nothing found is the search's.
    if !stopped && !matches!(status.code(), Some(0 | 1)) && hits.is_empty() {
        let why = errors.lines().find(|l| !l.trim().is_empty()).unwrap_or("no reason given");
        return Err(format!("the search program `{name}` failed ({}): {why}", describe(status.code())));
    }
    Ok((hits, !stopped))
}

/// A file read to its end, as [`Hits`]: none if it had no match.
fn finish(c: Current, project: &Project, overlay: &Overlay) -> Option<Hits> {
    c.last_match?;
    let stamp = stamp(overlay, &c.file);
    Some(Hits { path: project.show(&c.file), lines: c.lines, stamp, file: c.file })
}

/// `program` as a file: as given if it is a path, else the first in a folder of the `PATH` (on
/// Windows, with each extension of `PATHEXT` too).
fn locate(program: &Path) -> Option<PathBuf> {
    if program.components().count() > 1 || program.is_absolute() {
        return program.is_file().then(|| program.to_owned());
    }
    let extensions: Vec<String> = if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into());
        std::iter::once(String::new()).chain(pathext.split(';').filter(|e| !e.is_empty()).map(String::from)).collect()
    } else {
        vec![String::new()]
    };
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| {
        extensions.iter().map(|ext| dir.join(format!("{}{ext}", program.display()))).find(|p| p.is_file())
    })
}

fn describe(code: Option<i32>) -> String {
    code.map_or_else(|| "killed".into(), |c| format!("exit code {c}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Pending;
    use crate::search::{Args, Searches, run};
    use krampsta_core::SessionId;

    /// ripgrep, the program the others copy, if this machine has it; or the one
    /// `KRAMPSTA_TEST_SEARCH_PROGRAM` names (bgrep), to check it against the built-in search.
    fn ripgrep() -> Option<External> {
        let program = std::env::var("KRAMPSTA_TEST_SEARCH_PROGRAM").unwrap_or_else(|_| "rg".into());
        let found = Command::new(&program).arg("--version").output().is_ok_and(|o| o.status.success());
        if !found {
            eprintln!("{program} is not installed: skipped");
        }
        found.then(|| External { program: program.into(), sandbox: None })
    }

    fn args(pattern: &str, f: impl FnOnce(&mut Args)) -> Args {
        let mut args = Args {
            pattern: pattern.into(),
            path: None,
            literal: false,
            glob: None,
            case_sensitive: None,
            context: 0,
            paths_only: false,
            page: None,
            cursor: None,
        };
        f(&mut args);
        args
    }

    fn search(p: &Project, external: Option<&External>, args: Args) -> Result<String, String> {
        run(p, &Pending::default(), &Searches::default(), SessionId(1), args, external, &CancellationToken::new())
    }

    #[test]
    fn ripgrep_finds_what_the_built_in_search_finds() {
        let Some(rg) = ripgrep() else { return };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for d in ["src/deep", "target", ".git", ".config"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let files: [(&str, &[u8]); 10] = [
            ("src/a.rs", b"fn main() {\n    run(1 + 2);\n}\n// Run it\nlet x = run;\n"),
            ("src/b.ts", b"export function Run() {}\n"),
            ("src/deep/c.rs", b"before\nrun\nafter\n\n\nbefore\nrun\nafter\n"),
            ("src/café.txt", "run, café\n".as_bytes()),
            ("target/gen.rs", b"fn run() {}\n"),
            (".git/HEAD", b"run\n"),
            (".config/hidden.toml", b"run = true\n"),
            (".env", b"RUN_KEY=run\n"),
            ("blob.bin", b"run\0\0\0"),
            (".gitignore", b"target/\n"),
        ];
        for (path, content) in files {
            std::fs::write(root.join(path), content).unwrap();
        }
        std::fs::write(root.join("many.txt"), "run\n".repeat(MAX_FOUND + 50)).unwrap();
        let p = Project::open(root).unwrap();

        type Case = (&'static str, fn(&mut Args));
        let cases: [Case; 13] = [
            (r"\brun\b", |_| {}),
            ("Run", |_| {}),
            ("run", |a| a.case_sensitive = Some(true)),
            ("RUN", |a| a.case_sensitive = Some(false)),
            ("run(1 + 2", |a| a.literal = true),
            ("run", |a| a.glob = Some("*.rs".into())),
            ("run", |a| a.path = Some("src".into())),
            ("run", |a| a.path = Some("src/deep/c.rs".into())),
            ("run", |a| a.context = 1),
            ("run", |a| a.context = 2),
            ("run", |a| a.paths_only = true),
            ("run", |a| a.page = Some(3)),
            ("nothing here", |_| {}),
        ];
        for (pattern, f) in cases {
            let built_in = search(&p, None, args(pattern, f)).unwrap();
            let external = search(&p, Some(&rg), args(pattern, f)).unwrap();
            // Past the cap, which files were found depends on the order they come in (bgrep sends
            // the big file first, ripgrep last): only a full page and the warning hold.
            if built_in.contains("Stopped at") {
                // The page's footer: how many were found, in how many pages, and the warning.
                let footer = |out: &str| out.lines().filter(|l| l.starts_with('(')).collect::<Vec<_>>().join("\n");
                assert_eq!(footer(&built_in), footer(&external), "`{pattern}`");
                assert!(external.contains("Stopped at"), "`{pattern}`");
            } else {
                assert_eq!(built_in, external, "`{pattern}`");
            }
            assert!(!external.contains(".env") && !external.contains("blob.bin") && !external.contains("target/"));
        }
    }

    #[test]
    fn a_program_that_cannot_start_says_so() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "needle\n").unwrap();
        let p = Project::open(dir.path()).unwrap();
        let missing = External { program: "krampsta-no-such-search-program".into(), sandbox: None };
        let err = search(&p, Some(&missing), args("needle", |_| {})).unwrap_err();
        assert!(err.starts_with("the search program `krampsta-no-such-search-program` could not start"), "{err}");
    }
}
