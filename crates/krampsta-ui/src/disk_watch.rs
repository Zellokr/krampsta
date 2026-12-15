//! Keeping the views of the folder on screen (files, docs, Git, the map) in step with the disk,
//! whoever changes it: an editor, a terminal, a command of the agent's. Three ways in:
//! the tools watch the folder (`Toolbox::watch`) and a burst of changes marks it dirty, which
//! `pump` turns into one `disk_changed`; coming back to the window reads it again (a commit in
//! a terminal only touches `.git`, which the watch leaves out); and so does the end of a command
//! the agent ran in it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use krampsta_agent::{Notifier, Watch};
use krampsta_core::{SessionId, ToolCallId};

use crate::state::KrampstaApp;

/// The watch on the folder on screen, and what it tells.
#[derive(Default)]
pub struct DiskWatch {
    /// Watching the folder on screen; dropped (and so stopped) when another shows.
    watch: Option<Watch>,
    /// Set by the watch's thread; taken in `pump`.
    dirty: Arc<AtomicBool>,
    /// What wakes the window, once it has one (`set_notifier`).
    notify: Option<Notifier>,
    /// The window went behind; its first focus, as it opens, isn't a coming back.
    behind: bool,
}

impl KrampstaApp {
    /// Watches the folder on screen from now on, if there is one and a window to wake.
    pub(crate) fn watch_disk(&mut self) {
        // The folder that was on screen stops being watched first.
        self.disk_watch.watch = None;
        let (Some(_), Some(tools), Some(notify)) = (&self.project, &self.tools, &self.disk_watch.notify) else {
            return;
        };
        // A fresh flag: a late burst of the old folder's watch marks nothing.
        let dirty = Arc::new(AtomicBool::new(false));
        self.disk_watch.dirty = dirty.clone();
        let notify = notify.clone();
        let changed: Notifier = Arc::new(move || {
            dirty.store(true, Ordering::Release);
            notify();
        });
        match tools.watch(changed) {
            Ok(watch) => self.disk_watch.watch = watch,
            Err(why) => eprintln!("krampsta: changes made outside Krampsta show after a refresh: {why}"),
        }
    }

    /// What wakes the window when the folder changes; the folder on screen is watched with it.
    pub(crate) fn set_disk_notifier(&mut self, notify: Notifier) {
        self.disk_watch.notify = Some(notify);
        self.watch_disk();
    }

    /// Another folder is on screen: its map and graph wait for its own lists, never showing the
    /// last folder's meanwhile, and it is watched instead.
    pub(crate) fn follow_shown_folder(&mut self) {
        self.rebuild_repo_map();
        self.repo_map.modules.graph = krampsta_agent::ModuleGraph::default();
        self.watch_disk();
    }

    /// Reads the folder again if its watch told of changes. Nothing shows until the lists land,
    /// so it never asks for a frame itself.
    pub(crate) fn land_disk_changes(&mut self) {
        if self.disk_watch.dirty.swap(false, Ordering::AcqRel) {
            self.disk_changed();
        }
    }

    /// The window went behind (`focused` false) or came to the front: coming back, what changed
    /// while it was behind shows.
    pub(crate) fn window_moved(&mut self, focused: bool) {
        let was_behind = std::mem::replace(&mut self.disk_watch.behind, !focused);
        if focused && was_behind && self.project.is_some() {
            self.disk_changed();
        }
    }

    /// Call `call` of `session` ended: if it ran a command in the folder on screen, the folder
    /// is read again (the command may have made, moved or deleted files).
    pub(crate) fn call_ended(&mut self, session: SessionId, call: &ToolCallId) {
        let Some(x) = self.session(session) else { return };
        let ran = x.messages.iter().rev().flat_map(|m| &m.tool_calls).find(|c| &c.id == call);
        if !ran.is_some_and(|c| crate::approvals::runs_commands(&c.name)) {
            return;
        }
        // Another workspace's folder is read when it shows.
        if self.root_of(session).is_some_and(|root| self.is_shown(&root)) {
            self.disk_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use krampsta_agent::{Call, MockCatalog, MockConfig, OpenedProject, ToolOutput, ToolSpec, Toolbox};
    use krampsta_core::{AgentEvent, RunId, ToolCall};

    use super::*;
    use crate::files::{Inspector, Listing};

    /// Tools whose watch hands its `changed` to the test, to tell a change by hand.
    #[derive(Default)]
    struct Watched {
        changed: Mutex<Option<Notifier>>,
    }

    impl Toolbox for Watched {
        fn specs(&self) -> Arc<[ToolSpec]> {
            Arc::from([])
        }

        fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
            Err("no tools".into())
        }

        fn watch(&self, changed: Notifier) -> Result<Option<Watch>, String> {
            *self.changed.lock().unwrap() = Some(changed);
            Ok(Some(Watch::new(())))
        }
    }

    fn app() -> (KrampstaApp, Arc<Watched>) {
        let tools = Arc::new(Watched::default());
        let project = OpenedProject { root: std::path::PathBuf::from("/code/watched"), tools: tools.clone() };
        let catalog = Arc::new(MockCatalog::new(MockConfig::instant()));
        let mut app = KrampstaApp::new(catalog).with_project(project);
        app.show_inspector(Inspector::Files);
        (app, tools)
    }

    #[test]
    fn a_change_the_watch_tells_reads_the_files_again_once_the_window_is_woken() {
        let (mut app, tools) = app();
        assert!(tools.changed.lock().unwrap().is_none(), "no window to wake yet: nothing watched");
        let woken = Arc::new(AtomicBool::new(false));
        let wake = woken.clone();
        app.set_notifier(Arc::new(move || wake.store(true, Ordering::Release)));
        let changed = tools.changed.lock().unwrap().clone().expect("the folder on screen is watched");

        app.files.listing = Listing::Ready;
        app.land_disk_changes();
        assert_eq!(app.files.listing, Listing::Ready, "nothing told, nothing read");
        changed();
        assert!(woken.load(Ordering::Acquire), "the window wakes");
        app.land_disk_changes();
        assert_eq!(app.files.listing, Listing::Loading, "the files are read again");
    }

    #[test]
    fn coming_back_to_the_window_and_a_command_ending_read_the_folder_again() {
        let (mut app, _) = app();
        app.files.listing = Listing::Ready;
        app.window_focus(true);
        assert_eq!(app.files.listing, Listing::Ready, "the window opening isn't a coming back");
        app.window_focus(false);
        app.window_focus(true);
        assert_eq!(app.files.listing, Listing::Loading, "back from behind, the folder is read again");

        let session = app.add_session(app.project.as_ref().map(|p| p.root.clone()));
        let run = RunId(7);
        let call =
            |id: &str, name: &str| ToolCall { id: ToolCallId(id.into()), name: name.into(), arguments: "{}".into() };
        let x = app.session_mut(session).unwrap();
        x.submit("Tidy the folder.", run).unwrap();
        x.apply(&AgentEvent::Started { run });
        x.apply(&AgentEvent::ToolCallStarted { run, call: call("read", "read_file") });
        x.apply(&AgentEvent::ToolCallStarted { run, call: call("cmd", "run_command") });
        app.files.listing = Listing::Ready;
        app.call_ended(session, &ToolCallId("read".into()));
        assert_eq!(app.files.listing, Listing::Ready, "a read changes nothing on disk");
        app.call_ended(session, &ToolCallId("cmd".into()));
        assert_eq!(app.files.listing, Listing::Loading, "a command may have");
    }
}
