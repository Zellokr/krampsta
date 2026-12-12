//! Project folders: opening one, and the sessions by project as the sidebar lists them.
//!
//! A folder is chosen in the native dialog (or given at launch), opened off the UI thread by the
//! [`ProjectOpener`] the app wires in, and only then does it become a workspace with its tools
//! (`workspaces.rs`). The workspaces open already stay open, their agents still working.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use krampsta_agent::{OpenedProject, ProjectOpened, ProjectOpener};
use krampsta_core::Session;
use rune::{FileDialogOptions, Tx};

use crate::state::KrampstaApp;
use crate::workspaces::Workspace;

/// The project open now, as the UI shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectInfo {
    pub root: PathBuf,
    pub name: String,
}

impl ProjectInfo {
    pub(crate) fn of(project: &OpenedProject) -> Self {
        ProjectInfo { root: project.root.clone(), name: project.name() }
    }

    /// The folder as a person reads it (no `\\?\` prefix from resolving it on Windows).
    pub fn display_root(&self) -> String {
        display_path(&self.root)
    }
}

/// `path` without the verbatim prefix Windows puts on resolved paths.
pub fn display_path(path: &Path) -> String {
    let shown = path.display().to_string();
    shown.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(shown)
}

/// The sessions the sidebar lists under one project's heading.
#[derive(Debug)]
pub struct Group<'a> {
    /// None: no project is open and these sessions aren't tied to one.
    pub root: Option<&'a Path>,
    pub name: String,
    /// Its folder is open as a workspace.
    pub open: bool,
    /// Its workspace is the one on screen.
    pub shown: bool,
    /// Newest first.
    pub sessions: Vec<&'a Session>,
}

impl KrampstaApp {
    /// The sessions by project: the open workspaces first (by name, so choosing one never moves
    /// the list), then the others by their latest session, and sessions with no project last, under
    /// "No project". Empty groups are left out, but for open workspaces while nothing is searched.
    pub fn groups(&self) -> Vec<Group<'_>> {
        let open = self.project.as_ref().map(|p| p.root.as_path());
        let mut groups: Vec<Group<'_>> = self
            .open_projects()
            .map(|p| Group {
                root: Some(p.root.as_path()),
                name: self.workspace_name(&p.root),
                open: true,
                shown: open == Some(p.root.as_path()),
                sessions: Vec::new(),
            })
            .collect();
        groups.sort_by_cached_key(|g| g.name.to_lowercase());
        // Another machine's sessions are under "Machines", by their machine.
        for session in self.sessions.iter().filter(|s| !krampsta_agent::is_remote(s.id) && self.shows(s.id)) {
            let root = session.project.as_deref();
            match groups.iter_mut().find(|g| g.root == root) {
                Some(group) => group.sessions.push(session),
                None => groups.push(Group {
                    root,
                    name: root.map_or_else(|| "No project".to_owned(), |r| self.workspace_name(r)),
                    open: false,
                    shown: false,
                    sessions: vec![session],
                }),
            }
        }
        let searching = self.search.is_active();
        groups.retain(|g| !g.sessions.is_empty() || (g.open && !searching));
        // Stable: the order above stays within each side.
        groups.sort_by_key(|g| g.root.is_none());
        groups
    }

    pub fn is_group_collapsed(&self, root: Option<&Path>) -> bool {
        self.collapsed_groups.contains(&root.map(Path::to_path_buf))
    }

    /// Folds a project's sessions away, or shows them again.
    pub fn toggle_group(&mut self, root: Option<PathBuf>) {
        if !self.collapsed_groups.remove(&root) {
            self.collapsed_groups.insert(root);
        }
    }

    /// Starts with `project` open, on screen: its runs get its tools. Several calls open several
    /// workspaces, the last one on screen.
    pub fn with_project(mut self, project: OpenedProject) -> Self {
        self.add_workspace(Workspace::of(project));
        self.adopt_untouched();
        self
    }

    /// While the app is being built, the sessions already there with no folder (the empty one
    /// at launch, the examples) belong to the workspace on screen. History loads later.
    fn adopt_untouched(&mut self) {
        let root = self.project.as_ref().map(|p| p.root.clone());
        for x in self.sessions.iter_mut().filter(|x| x.project.is_none()) {
            x.project.clone_from(&root);
        }
    }

    /// Shows the example project (stills): the same folder on every machine, with no tools.
    pub fn with_sample_project(mut self) -> Self {
        self.project = Some(crate::sample::project());
        self.adopt_untouched();
        self
    }

    /// Lets the user open other folders, which `opener` turns into tools.
    pub fn with_opener(mut self, opener: Arc<dyn ProjectOpener>) -> Self {
        self.opener = Some(opener);
        self
    }

    /// Shows the native folder dialog (a handler's job); the folder picked is then opened.
    pub fn choose_project(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: "Open a project folder".into(),
            directory: self.project.as_ref().map(|p| p.root.clone()),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, |s: &mut KrampstaApp, result, _tx: &mut Tx| match result {
            Ok(Some(path)) => s.open_project(path),
            Ok(None) => {}
            Err(e) => s.notice = Some(format!("The folder dialog couldn't open: {e}")),
        });
    }

    /// Opens `path` as a workspace in the background; it comes on screen in
    /// [`pump`](Self::pump) once the folder checks out. The workspaces open now stay open, their
    /// agents still working. A folder open already only comes on screen.
    pub fn open_project(&mut self, path: PathBuf) {
        if self.show_workspace(&path) {
            self.opening_project = None;
            return;
        }
        let Some(opener) = self.opener.clone() else {
            self.notice = Some("This build can't open folders.".into());
            return;
        };
        match self.agent.open_project(opener, path.clone()) {
            Ok(()) => {
                self.opening_project = Some(path);
                self.notice = None;
            }
            Err(e) => self.notice = Some(e.to_string()),
        }
    }

    /// Puts on screen the folders that finished opening (the last one asked for wins).
    pub(crate) fn land_projects(&mut self, opened: Vec<ProjectOpened>) -> bool {
        let mut changed = false;
        for ProjectOpened { path, result } in opened {
            if self.opening_project.as_ref() != Some(&path) {
                // One open when the app last closed, back off screen; else superseded by a later
                // choice.
                changed |= self.land_reopened(&path, result);
                continue;
            }
            self.opening_project = None;
            // Asked for on screen while it was reopening: on screen it goes.
            self.reopening.remove(&path);
            changed = true;
            match result {
                // Opened twice meanwhile (another path to the same folder): it only comes on screen.
                Ok(project) if self.is_open(&project.root) => {
                    self.show_workspace(&project.root);
                    self.worktree_opened(&path);
                    self.show_waiting_session(&project.root);
                }
                Ok(project) => {
                    let root = project.root.clone();
                    self.add_workspace(Workspace::of(project));
                    self.worktree_opened(&path);
                    self.show_waiting_session(&root);
                }
                Err(why) => self.notice = Some(why),
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use krampsta_agent::{MockCatalog, MockConfig, Toolbox};
    use krampsta_core::FileChange;

    use super::*;

    /// No tools at all: what a project needs here is only its root.
    struct NoTools;

    impl Toolbox for NoTools {
        fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
            Arc::from(Vec::new())
        }
        fn run(&self, _: &str, _: &str, _: &krampsta_agent::Call<'_>) -> Result<krampsta_agent::ToolOutput, String> {
            Err("no tools".into())
        }
    }

    /// Opens any folder whose name doesn't start with "missing".
    struct Opens;

    impl ProjectOpener for Opens {
        fn open(&self, root: &Path) -> Result<OpenedProject, String> {
            if root.file_name().is_some_and(|n| n.to_string_lossy().starts_with("missing")) {
                return Err(format!("{} doesn't exist", root.display()));
            }
            Ok(OpenedProject { root: root.to_owned(), tools: Arc::new(NoTools) })
        }
    }

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
            .with_sample_sessions()
            .with_project(OpenedProject { root: PathBuf::from("/code/first"), tools: Arc::new(NoTools) })
            .with_opener(Arc::new(Opens))
    }

    fn pump_until_opened(app: &mut KrampstaApp) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.opening_project.is_some() {
            assert!(Instant::now() < deadline, "the folder never opened");
            app.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn open_names(app: &KrampstaApp) -> Vec<&str> {
        app.open_projects().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn a_closed_workspace_opens_again_on_screen() {
        let mut app = app();
        app.open_project(PathBuf::from("/code/second"));
        pump_until_opened(&mut app);
        app.close_workspace(Path::new("/code/second"));
        assert_eq!(open_names(&app), ["first"]);
        assert!(app.can_reopen());
        assert!(app.reopen_closed());
        pump_until_opened(&mut app);
        assert_eq!(open_names(&app), ["second", "first"], "back, on screen");
        assert!(!app.can_reopen(), "open again: nothing left to reopen");
    }

    #[test]
    fn picking_a_session_of_a_closed_folder_opens_the_folder_then_the_session() {
        let mut app = app();
        app.open_project(PathBuf::from("/code/second"));
        pump_until_opened(&mut app);
        let elsewhere = app.selected;
        app.new_session_in(Path::new("/code/second"));
        let id = app.selected;
        app.close_workspace(Path::new("/code/second"));
        app.select(elsewhere);
        assert!(app.sessions.iter().any(|s| s.id == id), "the session outlives its workspace");

        app.open_session(id);
        assert_ne!(app.selected, id, "not until the folder opened");
        pump_until_opened(&mut app);
        assert_eq!(app.selected, id);
        assert!(app.is_shown(Path::new("/code/second")));
    }

    #[test]
    fn opening_a_folder_adds_a_workspace_on_screen_once_it_checks_out() {
        let mut app = app();
        assert_eq!(open_names(&app), ["first"]);
        app.open_project(PathBuf::from("/code/second"));
        assert_eq!(app.opening_project, Some(PathBuf::from("/code/second")));
        assert_eq!(open_names(&app), ["first"], "not until it opened");
        pump_until_opened(&mut app);
        assert_eq!(open_names(&app), ["second", "first"], "the first stays open, off screen");
        assert_eq!(app.notice, None);

        // Opening it again only brings it back on screen.
        app.open_project(PathBuf::from("/code/first"));
        assert_eq!(app.opening_project, None);
        assert_eq!(open_names(&app), ["first", "second"]);
    }

    #[test]
    fn a_folder_that_cant_open_keeps_the_project_and_says_why() {
        let mut app = app();
        app.open_project(PathBuf::from("/code/missing"));
        pump_until_opened(&mut app);
        assert_eq!(app.project.as_ref().map(|p| p.name.as_str()), Some("first"));
        assert!(app.notice.as_deref().is_some_and(|n| n.ends_with("doesn't exist")), "{:?}", app.notice);
    }

    #[test]
    fn each_workspace_keeps_its_changes_while_another_is_on_screen() {
        let mut app = app();
        app.stage_proposal(FileChange { path: "a.txt".into(), before: Some("old\n".into()), after: "new\n".into() });
        app.open_project(PathBuf::from("/code/second"));
        pump_until_opened(&mut app);
        assert!(app.review.proposals().is_empty(), "the second has none");
        assert!(app.has_proposals(Some(Path::new("/code/first"))));

        // A change for the first lands there, off screen.
        let first = Path::new("/code/first");
        let staged = app.in_workspace(Some(first), |s| {
            s.stage_proposal(FileChange { path: "b.txt".into(), before: None, after: "b\n".into() })
        });
        assert_eq!(staged, Some(true));
        assert!(app.review.proposals().is_empty());
        assert!(app.show_workspace(first));
        let paths: Vec<_> = app.review.proposals().iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "b.txt"]);
        assert_eq!(app.in_workspace(Some(Path::new("/code/closed")), |_| ()), None, "not open");
    }

    #[test]
    fn the_workspaces_open_at_close_come_back_off_screen() {
        let mut app = app();
        app.open_project(PathBuf::from("/code/second"));
        pump_until_opened(&mut app);
        let prefs = app.prefs_now();
        assert_eq!(prefs.project, Some(PathBuf::from("/code/second")));
        assert_eq!(prefs.workspaces, [PathBuf::from("/code/first")]);

        // Started in a third folder: both come back, off screen.
        let mut next = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
            .with_opener(Arc::new(Opens))
            .with_project(OpenedProject { root: PathBuf::from("/code/third"), tools: Arc::new(NoTools) })
            .with_prefs(prefs, true);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !next.reopening.is_empty() {
            assert!(Instant::now() < deadline, "the folders never opened again");
            next.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
        let mut names = open_names(&next);
        assert_eq!(names.remove(0), "third", "the one started in stays on screen");
        names.sort_unstable();
        assert_eq!(names, ["first", "second"]);
    }

    #[test]
    fn a_session_runs_with_its_own_workspace_tools_on_screen_or_not() {
        let mut app = app();
        let first_tools = app.tools.clone().unwrap();
        app.open_project(PathBuf::from("/code/second"));
        pump_until_opened(&mut app);
        let second_tools = app.tools.clone().unwrap();
        let first = app.tools_for(Some(Path::new("/code/first"))).unwrap();
        assert!(Arc::ptr_eq(&first, &first_tools) && !Arc::ptr_eq(&first, &second_tools));
        assert!(app.tools_for(Some(Path::new("/code/closed"))).is_none());
        assert!(app.tools_for(None).is_none(), "no folder: no folder's tools");
    }

    /// A session from an earlier launch in `root`.
    fn from(app: &mut KrampstaApp, root: &str, title: &str) -> krampsta_core::SessionId {
        let id = app.new_session();
        let s = app.sessions.iter_mut().find(|s| s.id == id).unwrap();
        s.project = Some(PathBuf::from(root));
        s.title = title.into();
        id
    }

    fn group_names(app: &KrampstaApp) -> Vec<(String, usize)> {
        app.groups().iter().map(|g| (g.name.clone(), g.sessions.len())).collect()
    }

    #[test]
    fn sessions_group_by_project_open_one_first_then_by_their_latest_session() {
        let mut app = app();
        // The two samples were there when it opened: they are its.
        from(&mut app, "/code/rune", "Older rune work");
        from(&mut app, "/code/other", "Other work");
        from(&mut app, "/code/rune", "Newer rune work");
        app.new_session();
        app.new_session_without_project();
        assert_eq!(
            group_names(&app),
            [("first".into(), 3), ("rune".into(), 2), ("other".into(), 1), ("No project".into(), 1)]
        );
        let rune = &app.groups()[1];
        assert_eq!(rune.sessions[0].title, "Newer rune work", "newest first inside a group");
    }

    #[test]
    fn with_no_project_open_untied_sessions_go_last_under_no_project() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant()))).with_sample_sessions();
        from(&mut app, "/code/rune", "Rune work");
        let names = group_names(&app);
        assert_eq!(names.last(), Some(&("No project".into(), 2)));
        assert_eq!(names[0], ("rune".into(), 1));
    }

    #[test]
    fn a_session_from_another_project_says_so_and_wont_run_here() {
        let mut app = app();
        let theirs = from(&mut app, "/code/rune", "Rune work");
        app.select(theirs);
        assert_eq!(app.notice.as_deref(), Some("This session is from rune. Open that workspace to continue it."));
        app.set_draft("go on");
        assert!(matches!(app.send(), Err(crate::state::SendError::OtherProject(name)) if name == "rune"));
        assert_eq!(app.session(theirs).map(|s| s.messages.len()), Some(0), "nothing was sent");

        // Once that folder is open, it goes on there.
        app.open_project(PathBuf::from("/code/rune"));
        pump_until_opened(&mut app);
        assert_eq!(app.notice, None, "the session's workspace is open now");
        assert!(app.send().is_ok());

        // Its workspace stays open, and comes on screen when one of its sessions is chosen.
        let mine = from(&mut app, "/code/first", "Mine");
        app.select(mine);
        assert!(app.is_shown(Path::new("/code/first")));
        app.select(theirs);
        assert!(app.is_shown(Path::new("/code/rune")));
    }

    #[test]
    fn a_session_without_a_project_stays_so_while_a_workspace_is_open() {
        let mut app = app();
        let loose = app.new_session_without_project();
        assert_eq!(app.groups().last().map(|g| (g.name.as_str(), g.sessions[0].id)), Some(("No project", loose)));
        app.set_draft("hello");
        app.send().unwrap();
        assert_eq!(app.session(loose).and_then(|s| s.project.clone()), None, "it never takes the open folder");
        assert!(app.tools_for(app.root_of(loose).as_deref()).is_none(), "and runs with no tools");

        // A workspace's "+" makes one in it.
        app.new_session_in(Path::new("/code/first"));
        assert_eq!(app.current().and_then(|s| s.project.clone()), Some(PathBuf::from("/code/first")));
    }

    #[test]
    fn groups_fold_and_a_new_session_unfolds_its_own() {
        let mut app = app();
        let first = Some(PathBuf::from("/code/first"));
        app.toggle_group(first.clone());
        assert!(app.is_group_collapsed(first.as_deref()));
        app.new_session();
        assert!(!app.is_group_collapsed(first.as_deref()));
    }

    #[test]
    fn the_folder_shows_without_the_windows_verbatim_prefix() {
        assert_eq!(display_path(Path::new(r"\\?\C:\code\krampsta")), r"C:\code\krampsta");
        assert_eq!(display_path(Path::new("/code/krampsta")), "/code/krampsta");
    }
}
