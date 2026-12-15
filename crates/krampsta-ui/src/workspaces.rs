//! Several project folders open at once, each a workspace: its tools, its proposed changes, its
//! file tree and its Git diff.
//!
//! The workspace on screen keeps them in the app's own fields (`project`, `tools`, `review`,
//! `files`, `repo`), so the panels read them as before. The others wait in `parked`, and their
//! sessions keep running: whatever happens to one of them (a proposal, a finished write, a yolo
//! write) is done with it put on screen for that moment ([`KrampstaApp::in_workspace`]), so the
//! code that handles the shown one handles them all.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use krampsta_agent::{OpenedProject, Toolbox};
use krampsta_core::SessionId;

use crate::changes::Changes;
use crate::files::ProjectTree;
use crate::git::RepoView;
use crate::projects::ProjectInfo;
use crate::state::KrampstaApp;

/// A workspace off screen, with everything the window keeps for its folder.
#[derive(Default)]
pub struct Workspace {
    pub(crate) project: Option<ProjectInfo>,
    pub(crate) tools: Option<Arc<dyn Toolbox>>,
    pub(crate) review: Changes,
    pub(crate) repo: RepoView,
    /// A Git operation failed while this workspace was off screen. Show it on return.
    pub(crate) git_notice: Option<String>,
    pub(crate) files: ProjectTree,
}

impl Workspace {
    /// A folder just opened, its file tree and Git diff still to read.
    pub(crate) fn of(project: OpenedProject) -> Self {
        Workspace { project: Some(ProjectInfo::of(&project)), tools: Some(project.tools), ..Workspace::default() }
    }
}

impl KrampstaApp {
    /// The folders open, the one on screen first.
    pub fn open_projects(&self) -> impl Iterator<Item = &ProjectInfo> {
        self.project.iter().chain(self.parked.iter().filter_map(|w| w.project.as_ref()))
    }

    /// The folders of the workspaces off screen, in their order.
    pub(crate) fn parked_roots(&self) -> impl Iterator<Item = &Path> {
        self.parked.iter().filter_map(|w| w.project.as_ref().map(|p| p.root.as_path()))
    }

    /// Opens `roots` again in the background, off screen: the workspaces open when the app last
    /// closed. One that can't open any more (moved, deleted) is left out; its sessions still list.
    pub fn reopen_workspaces(&mut self, roots: &[PathBuf]) {
        let Some(opener) = self.opener.clone() else { return };
        for root in roots {
            if self.is_open(root) || !self.reopening.insert(root.clone()) {
                continue;
            }
            if self.agent.open_project(opener.clone(), root.clone()).is_err() {
                self.reopening.remove(root);
            }
        }
    }

    /// `land_projects`: a folder opening again off screen joins the workspaces. True when
    /// `path` was one.
    pub(crate) fn land_reopened(&mut self, path: &Path, result: Result<OpenedProject, String>) -> bool {
        if !self.reopening.remove(path) {
            return false;
        }
        if let Ok(project) = result
            && !self.is_open(&project.root)
        {
            self.parked.push(Workspace::of(project));
        }
        true
    }

    /// Whether `root` is open, on screen or not.
    pub fn is_open(&self, root: &Path) -> bool {
        self.open_projects().any(|p| p.root == root)
    }

    /// Whether `root`'s workspace is the one on screen.
    pub fn is_shown(&self, root: &Path) -> bool {
        self.project.as_ref().is_some_and(|p| p.root == root)
    }

    fn parked_index(&self, root: &Path) -> Option<usize> {
        self.parked.iter().position(|w| w.project.as_ref().is_some_and(|p| p.root == root))
    }

    /// The tools a session in `root` runs with: its workspace's, or with no folder the loose ones.
    pub(crate) fn tools_for(&self, root: Option<&Path>) -> Option<Arc<dyn Toolbox>> {
        match root {
            None => self.loose_tools.clone(),
            Some(root) if self.is_shown(root) => self.tools.clone(),
            Some(root) => self.parked_index(root).and_then(|i| self.parked[i].tools.clone()),
        }
    }

    /// The folder `session` works in, if it has one.
    pub(crate) fn root_of(&self, session: SessionId) -> Option<PathBuf> {
        self.session(session).and_then(|s| s.project.clone())
    }

    /// Runs `f` with `root`'s workspace on screen, and puts back the one that was. None when
    /// `root` isn't open. No folder: the one on screen. Cheap (a few
    /// swaps), and `f` must not redraw the changes panel: that panel shows the one on screen.
    pub(crate) fn in_workspace<R>(&mut self, root: Option<&Path>, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let Some(root) = root.filter(|r| !self.is_shown(r)) else { return Some(f(self)) };
        let i = self.parked_index(root)?;
        let mut parked = std::mem::take(&mut self.parked[i]);
        self.swap_workspace(&mut parked);
        let result = f(self);
        self.swap_workspace(&mut parked);
        self.parked[i] = parked;
        Some(result)
    }

    /// Runs `f` in every open workspace, the one on screen last. True when any returned true.
    pub(crate) fn in_every_workspace(&mut self, mut f: impl FnMut(&mut Self) -> bool) -> bool {
        let roots: Vec<PathBuf> =
            self.parked.iter().filter_map(|w| w.project.as_ref().map(|p| p.root.clone())).collect();
        let mut any = false;
        for root in roots {
            any |= self.in_workspace(Some(&root), &mut f).unwrap_or(false);
        }
        any | f(self)
    }

    /// Whether `run` belongs to a session of the workspace on screen (or of no folder).
    pub(crate) fn run_on_screen(&self, run: krampsta_core::RunId) -> bool {
        let session = self.sessions.iter().find(|s| s.messages.iter().any(|m| m.run == Some(run)));
        session.and_then(|s| s.project.as_deref()).is_none_or(|root| self.is_shown(root))
    }

    /// Lands finished writes, each in the workspace it was written for. Returns (visible
    /// change, the changes panel on screen needs redrawing).
    pub(crate) fn land_writes_everywhere(&mut self, writes: Vec<krampsta_agent::Written>) -> (bool, bool) {
        let (mut changed, mut panel_dirty) = (false, false);
        for write in writes {
            let root = write.project.clone();
            if let Some((c, dirty)) = self.in_workspace(root.as_deref(), |s| s.land_writes(vec![write])) {
                changed |= c;
                panel_dirty |= dirty && root.as_deref().is_none_or(|r| self.is_shown(r));
            }
        }
        (changed, panel_dirty)
    }

    /// Whether `root`'s workspace has changes waiting for review.
    pub fn has_proposals(&self, root: Option<&Path>) -> bool {
        match root {
            Some(root) if !self.is_shown(root) => {
                self.parked_index(root).is_some_and(|i| !self.parked[i].review.proposals().is_empty())
            }
            _ => !self.review.proposals().is_empty(),
        }
    }

    /// Puts `root`'s workspace on screen, the one there now waiting in its place. False when
    /// `root` isn't open.
    pub fn show_workspace(&mut self, root: &Path) -> bool {
        if self.is_shown(root) {
            return true;
        }
        let Some(i) = self.parked_index(root) else { return false };
        let mut next = self.parked.remove(i);
        let notice = next.git_notice.take();
        self.swap_workspace(&mut next);
        if next.project.is_some() {
            self.parked.insert(i, next);
        }
        self.workspace_shown(notice);
        true
    }

    /// Why `root`'s workspace can't close now, if it can't: what runs or waits there would lose
    /// its folder.
    pub fn workspace_busy(&self, root: &Path) -> Option<String> {
        let name = krampsta_agent::project_name(root);
        if self.sessions.iter().any(|s| s.project.as_deref() == Some(root) && s.status.is_running()) {
            Some(format!("Stop the agent working in {name} before closing it."))
        } else if self.has_proposals(Some(root)) {
            Some(format!("Apply or reject {name}'s proposed changes before closing it."))
        } else {
            None
        }
    }

    /// Closes `root`'s workspace; its sessions stay, listed under its name, and opening it again
    /// goes on with them. The one on screen gives its place to the next open one.
    pub fn close_workspace(&mut self, root: &Path) {
        if let Some(why) = self.workspace_busy(root) {
            self.notice = Some(why);
            return;
        }
        if self.is_shown(root) {
            let mut gone = if self.parked.is_empty() { Workspace::default() } else { self.parked.remove(0) };
            self.swap_workspace(&mut gone);
            self.workspace_shown(gone.git_notice);
        } else if let Some(i) = self.parked_index(root) {
            self.parked.remove(i);
        } else {
            return;
        }
        self.closed(crate::reopen::Closed::Workspace(root.to_owned()));
    }

    /// Starts a session in `root`'s workspace, bringing it on screen.
    pub fn new_session_in(&mut self, root: &Path) {
        if self.is_open(root) {
            self.add_session(Some(root.to_owned()));
        }
    }

    /// Opens `workspace` on screen; the one there now, if it has a folder, waits in `parked`.
    pub(crate) fn add_workspace(&mut self, mut workspace: Workspace) {
        let notice = workspace.git_notice.take();
        self.swap_workspace(&mut workspace);
        if workspace.project.is_some() {
            self.parked.push(workspace);
        }
        self.workspace_shown(notice);
    }

    fn swap_workspace(&mut self, other: &mut Workspace) {
        std::mem::swap(&mut self.project, &mut other.project);
        std::mem::swap(&mut self.tools, &mut other.tools);
        std::mem::swap(&mut self.review, &mut other.review);
        std::mem::swap(&mut self.repo, &mut other.repo);
        std::mem::swap(&mut self.files, &mut other.files);
    }

    /// Another workspace is on screen: its panels read its folder again.
    fn workspace_shown(&mut self, git_notice: Option<String>) {
        self.follow_shown_folder();
        self.refresh_diff();
        self.disk_changed();
        self.notice = git_notice.or_else(|| {
            self.foreign_project(self.selected).map(|name| crate::state::SendError::OtherProject(name).to_string())
        });
    }

    /// A fresh number for a request whose answer comes back later: unique across workspaces, so
    /// an answer meant for one never lands in another.
    pub(crate) fn next_ask(&mut self) -> u64 {
        self.asks += 1;
        self.asks
    }
}
