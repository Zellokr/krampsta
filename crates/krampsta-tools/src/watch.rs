//! Watching the project folder ([`Toolbox::watch`](krampsta_agent::Toolbox::watch)): the
//! system's notifications (`notify`), on a thread of its own, reduced to one call per burst of
//! changes. What the file tree leaves out never counts: `.git` and what the project's
//! `.gitignore` or `.ignore` names (a `target/` busy with a build), read again at each burst so
//! an edit to them counts from the next one. Nested ignore files are not read: a change under
//! one only costs a needless refresh.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use krampsta_agent::{Notifier, Watch};
use notify::event::{EventKind, ModifyKind};
use notify::{RecursiveMode, Watcher as _};

/// How long the folder stays still before a burst counts as over.
const QUIET: Duration = Duration::from_millis(150);
/// The longest a burst that never stills waits to be told.
const MAX_WAIT: Duration = Duration::from_secs(1);

enum Msg {
    Event(notify::Result<notify::Event>),
    Stop,
}

/// Ends the watching thread when dropped.
struct Stop(Sender<Msg>);

impl Drop for Stop {
    fn drop(&mut self) {
        // An error means the thread already ended (its watcher failed): nothing left to stop.
        let _ = self.0.send(Msg::Stop);
    }
}

/// Watches `root` until the returned [`Watch`] is dropped, calling `changed` after each burst of
/// changes that count.
pub fn watch(root: &Path, changed: Notifier) -> Result<Watch, String> {
    let (tx, rx) = channel();
    let stop = Stop(tx.clone());
    let root = root.to_owned();
    std::thread::Builder::new()
        .name("krampsta-watch".into())
        .spawn(move || {
            if let Err(why) = run(&root, tx, &rx, &changed) {
                eprintln!("krampsta: {} isn't watched for changes: {why}", root.display());
            }
        })
        .map_err(|e| format!("the folder can't be watched: {e}"))?;
    Ok(Watch::new(stop))
}

fn run(root: &Path, tx: Sender<Msg>, rx: &Receiver<Msg>, changed: &Notifier) -> Result<(), String> {
    let mut watcher = notify::recommended_watcher(move |event| {
        // A send fails only once this thread has ended: nobody is left to tell.
        let _ = tx.send(Msg::Event(event));
    })
    .map_err(|e| e.to_string())?;
    watcher.watch(root, RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    loop {
        let Ok(Msg::Event(event)) = rx.recv() else { return Ok(()) };
        let ignored = Ignored::read(root);
        if !ignored.counts(&event) {
            continue;
        }
        // The burst goes on while changes that count keep coming, up to `MAX_WAIT`.
        let deadline = Instant::now() + MAX_WAIT;
        let mut last = Instant::now();
        loop {
            let wait = (last + QUIET).min(deadline).saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(Msg::Event(event)) => {
                    if ignored.counts(&event) {
                        last = Instant::now();
                    }
                }
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => break,
            }
        }
        changed();
    }
}

/// What the file tree leaves out of `root`.
struct Ignored {
    root: PathBuf,
    rules: Gitignore,
}

impl Ignored {
    fn read(root: &Path) -> Self {
        let mut rules = GitignoreBuilder::new(root);
        for name in [".gitignore", ".ignore"] {
            let path = root.join(name);
            if path.is_file()
                && let Some(why) = rules.add(&path)
            {
                eprintln!("krampsta: {} is read only in part: {why}", path.display());
            }
        }
        let rules = rules.build().unwrap_or_else(|why| {
            eprintln!("krampsta: the ignore rules of {} can't be read: {why}", root.display());
            Gitignore::empty()
        });
        Ignored { root: root.to_owned(), rules }
    }

    /// Whether `event` changes what the project's views show.
    fn counts(&self, event: &notify::Result<notify::Event>) -> bool {
        let Ok(event) = event else {
            // The system lost track (too many changes at once): read everything again.
            return true;
        };
        match event.kind {
            // Reading a file changes nothing, nor do its dates or permissions.
            EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(_)) => false,
            // No paths: the system asks for everything to be read again.
            _ => event.paths.is_empty() || event.paths.iter().any(|p| !self.leaves_out(p)),
        }
    }

    fn leaves_out(&self, path: &Path) -> bool {
        let Ok(inside) = path.strip_prefix(&self.root) else { return true };
        inside.components().any(|c| c.as_os_str() == ".git")
            || self.rules.matched_path_or_any_parents(path, path.is_dir()).is_ignore()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::mpsc::Receiver;

    use super::*;

    /// Watches `root`; each burst told arrives on the receiver.
    fn watched(root: &Path) -> (Watch, Receiver<()>) {
        let (tx, rx) = channel();
        let tx = std::sync::Mutex::new(tx);
        let changed: Notifier = Arc::new(move || {
            let sent = tx.lock().map(|tx| tx.send(()));
            assert!(matches!(sent, Ok(Ok(()))), "the test is listening");
        });
        let watch = watch(root, changed).unwrap();
        // The watcher starts on its own thread: give it a moment to be in place.
        std::thread::sleep(Duration::from_millis(300));
        (watch, rx)
    }

    #[test]
    fn a_new_file_is_told_once_and_ignored_ones_and_git_are_not() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        std::fs::create_dir_all(root.join("target/debug")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let (watch, told) = watched(root);

        for i in 0..5 {
            std::fs::write(root.join(format!("new{i}.rs")), "fn main() {}").unwrap();
        }
        told.recv_timeout(Duration::from_secs(5)).expect("a burst of new files is told");
        assert!(told.recv_timeout(Duration::from_millis(600)).is_err(), "once, not per file");

        std::fs::write(root.join("target/debug/out.o"), "bits").unwrap();
        std::fs::write(root.join(".git/index"), "index").unwrap();
        assert!(told.recv_timeout(Duration::from_millis(800)).is_err(), "what the tree leaves out isn't told");

        std::fs::remove_file(root.join("new0.rs")).unwrap();
        told.recv_timeout(Duration::from_secs(5)).expect("a removed file is told");

        drop(watch);
        std::thread::sleep(Duration::from_millis(200));
        std::fs::write(root.join("late.rs"), "").unwrap();
        assert!(told.recv_timeout(Duration::from_millis(800)).is_err(), "nothing once the watch is dropped");
    }

    #[test]
    fn reading_a_file_or_touching_its_dates_does_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let ignored = Ignored::read(dir.path());
        let path = dir.path().join("a.rs");
        let event = |kind| Ok(notify::Event::new(kind).add_path(path.clone()));
        assert!(!ignored.counts(&event(EventKind::Access(notify::event::AccessKind::Any))));
        assert!(!ignored.counts(&event(EventKind::Modify(ModifyKind::Metadata(notify::event::MetadataKind::Any)))));
        assert!(ignored.counts(&event(EventKind::Modify(ModifyKind::Any))));
        assert!(ignored.counts(&Ok(notify::Event::new(EventKind::Any))), "no paths: read everything again");
        assert!(ignored.counts(&Err(notify::Error::generic("overflow"))));
    }
}
