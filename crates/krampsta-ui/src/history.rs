//! The "Git" view's history: the repository's commits as a graph (`graph.rs`), with their names
//! and authors, and one commit opened on what it changed. The log and a commit's diff come from
//! the tools through the host (`GitAsk::History`, `GitAsk::Show`), off the UI thread; the graph,
//! the dates and the diff are worked out once when they land, never per frame. The history is read
//! when it first shows and again after the folder changes (a commit, a checkout). The view is
//! `views/history.rs`.

use krampsta_agent::{CommitLog, GitAsk, GitDone, RepoDiff};
use rune_kit::diff::{DiffState, FileDiff};

use crate::files::{Inspector, Listing};
use crate::graph::{GraphRow, layout};
use crate::state::KrampstaApp;

/// The most commits read.
pub const LIMIT: usize = 400;

/// What the "Git" view shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitTab {
    /// What differs from the last commit, and the commit box.
    #[default]
    Changes,
    History,
}

/// The history, as last read.
pub struct HistoryView {
    pub listing: Listing,
    pub log: CommitLog,
    pub rows: Vec<GraphRow>,
    /// Lanes the widest row needs.
    pub lanes: usize,
    /// When each commit was made, as words ("3 days ago"), from when the log landed.
    pub when: Vec<String>,
    /// The commit opened on its changes.
    pub open: Option<OpenCommit>,
    /// What the commit opened changed (here, not in `OpenCommit`, for `DiffView`'s lenses).
    pub diff: DiffState,
    /// The action under way (`git_actions.rs`), and its request.
    pub acting: Option<(u64, crate::git_actions::GitStep)>,
    /// What the last action did, or why it failed.
    pub said: Option<Result<String, String>>,
    ask: u64,
}

impl Default for HistoryView {
    fn default() -> Self {
        let mut diff = DiffState::new(Vec::new());
        // Long lines wrap in the panel's narrow column, as in "Changes".
        diff.set_wrap(true);
        HistoryView {
            listing: Listing::Stale,
            log: CommitLog::default(),
            rows: Vec::new(),
            lanes: 0,
            when: Vec::new(),
            open: None,
            diff,
            acting: None,
            said: None,
            ask: 0,
        }
    }
}

/// A commit opened on what it changed.
pub struct OpenCommit {
    /// Its place in the log.
    pub index: usize,
    pub listing: Listing,
    /// Changed files named but not compared (binary, or too big).
    pub skipped: Vec<String>,
    pub truncated: bool,
    ask: u64,
}

impl KrampstaApp {
    pub fn show_git_tab(&mut self, tab: GitTab) {
        self.repo.tab = tab;
        if tab == GitTab::History && self.history.listing == Listing::Stale {
            self.refresh_history();
        }
    }

    /// Reads the history again.
    pub fn refresh_history(&mut self) {
        let ask = self.next_ask();
        self.history.ask = ask;
        self.history.listing = Listing::Loading;
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::History(LIMIT)) {
            self.history.listing = Listing::Failed(e.to_string());
        }
    }

    /// The folder changed: the history reads again if it shows, else when it next does.
    pub(crate) fn history_changed(&mut self) {
        if self.inspector == Inspector::Git && self.changes.is_open() && self.repo.tab == GitTab::History {
            self.refresh_history();
        } else {
            self.history.ask = self.next_ask();
            self.history.listing = Listing::Stale;
        }
    }

    /// Opens commit `index` on what it changed.
    pub fn open_commit(&mut self, index: usize) {
        let Some(commit) = self.history.log.commits.get(index) else { return };
        let hash = commit.hash.clone();
        let ask = self.next_ask();
        self.history.diff.set_files(Vec::new());
        self.history.open =
            Some(OpenCommit { index, listing: Listing::Loading, skipped: Vec::new(), truncated: false, ask });
        if let Err(e) = self.agent.git(self.tools.clone(), ask, GitAsk::Show(hash))
            && let Some(open) = &mut self.history.open
        {
            open.listing = Listing::Failed(e.to_string());
        }
    }

    /// Back from a commit to the history.
    pub fn close_commit(&mut self) {
        self.history.open = None;
    }

    /// Lands a history or a commit's changes if `ask` asked for one; true if it did.
    pub(crate) fn land_commits(&mut self, ask: u64, result: &Result<GitDone, String>) -> bool {
        if ask == self.history.ask && self.history.listing == Listing::Loading {
            match result {
                Ok(GitDone::History(log)) => self.take_history(log.clone(), chrono::Utc::now().timestamp()),
                Ok(_) => {}
                Err(why) => self.history.listing = Listing::Failed(why.clone()),
            }
            return true;
        }
        let history = &mut self.history;
        let Some(open) = history.open.as_mut().filter(|open| open.ask == ask) else { return false };
        match result {
            Ok(GitDone::Shown(_, diff)) => {
                history.diff.set_files(file_diffs(diff));
                open.skipped = diff.skipped.clone();
                open.truncated = diff.truncated;
                open.listing = Listing::Ready;
            }
            Ok(_) => {}
            Err(why) => open.listing = Listing::Failed(why.clone()),
        }
        true
    }

    /// Takes `log` as the history, its dates put in words as of `now` (seconds since 1970).
    pub(crate) fn take_history(&mut self, log: CommitLog, now: i64) {
        let (rows, lanes) = layout(&log.commits);
        let history = &mut self.history;
        history.when = log.commits.iter().map(|c| ago(c.time, now)).collect();
        history.rows = rows;
        history.lanes = lanes;
        // The commit opened stays open if it is still there, at its new place.
        let opened = history.open.as_ref().and_then(|o| history.log.commits.get(o.index)).map(|c| c.hash.clone());
        history.open = None;
        history.log = log;
        history.listing = Listing::Ready;
        if let Some(index) = opened.and_then(|hash| self.history.log.commits.iter().position(|c| c.hash == hash)) {
            self.open_commit(index);
        }
    }
}

/// Each changed file as a diff, as the "Git" view compares them.
pub(crate) fn file_diffs(diff: &RepoDiff) -> Vec<FileDiff> {
    diff.changes
        .iter()
        .map(|c| {
            let old_path = c.before.is_some().then(|| c.path.clone());
            let new_path = c.after.is_some().then(|| c.path.clone());
            FileDiff::between(
                old_path,
                new_path,
                c.before.as_deref().unwrap_or_default(),
                c.after.as_deref().unwrap_or_default(),
            )
        })
        .collect()
}

/// How long before `now` `time` was (both in seconds since 1970), in words; a date past a month.
pub fn ago(time: i64, now: i64) -> String {
    let seconds = (now - time).max(0);
    let (minutes, hours, days) = (seconds / 60, seconds / 3600, seconds / 86_400);
    match () {
        () if minutes < 1 => "just now".to_owned(),
        () if hours < 1 => format!("{minutes} min ago"),
        () if days < 1 => format!("{hours} h ago"),
        () if days == 1 => "yesterday".to_owned(),
        () if days < 30 => format!("{days} days ago"),
        () => chrono::DateTime::from_timestamp(time, 0).map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string()),
    }
}

/// The history the scenes show: a merged branch, a tag, a remote, as of a fixed day.
pub(crate) fn sample_log() -> CommitLog {
    use krampsta_agent::{Commit, CommitRef, RefKind};
    let now = SCENE_NOW;
    let commit = |hash: &str, parents: &[&str], author: &str, hours: i64, subject: &str, refs: Vec<CommitRef>| Commit {
        hash: format!("{hash}{}", "0".repeat(40 - hash.len())),
        parents: parents.iter().map(|p| format!("{p}{}", "0".repeat(40 - p.len()))).collect(),
        author: author.into(),
        time: now - hours * 3600,
        subject: subject.into(),
        refs,
    };
    let name = |name: &str, kind| CommitRef { name: name.into(), kind };
    CommitLog {
        commits: vec![
            commit(
                "9f3a1c2",
                &["4be8d10", "71c0e9a"],
                "Ada Lovelace",
                2,
                "Merge branch 'retry-jitter'",
                vec![name("main", RefKind::Head), name("origin/main", RefKind::Remote)],
            ),
            commit(
                "71c0e9a",
                &["2d6f4b7"],
                "Grace Hopper",
                5,
                "Spread retries by ±20%",
                vec![name("retry-jitter", RefKind::Branch)],
            ),
            commit("4be8d10", &["c81e2a5"], "Ada Lovelace", 20, "Show the export's progress", vec![]),
            commit("2d6f4b7", &["c81e2a5"], "Grace Hopper", 30, "Add a backoff test", vec![]),
            commit(
                "c81e2a5",
                &["5a0b3f9"],
                "Linus Torvalds",
                26 * 24,
                "Write totals as CSV",
                vec![name("v0.3.0", RefKind::Tag)],
            ),
            commit("5a0b3f9", &["e17d6c4"], "Ada Lovelace", 40 * 24, "Round cents half to even", vec![]),
            commit("e17d6c4", &[], "Ada Lovelace", 41 * 24, "First commit", vec![]),
        ],
        truncated: false,
    }
}

/// The scenes' "now": 2026-12-10 12:00 UTC.
const SCENE_NOW: i64 = 1_796_904_000;

/// The `history` scene: the Git view's history.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::git::scene(s);
    s.repo.tab = GitTab::History;
    s.take_history(sample_log(), SCENE_NOW);
}

/// The `history-commit` scene: a commit opened on its changes.
pub(crate) fn commit_scene(s: &mut KrampstaApp) {
    scene(s);
    let changes = crate::sample::changes()
        .into_iter()
        .map(|c| krampsta_agent::RepoChange { path: c.path, before: c.before, after: Some(c.after) })
        .collect();
    // Opened as if Git had answered (a scene has no repository to ask).
    let diff = RepoDiff { changes, skipped: Vec::new(), truncated: false };
    s.history.diff.set_files(file_diffs(&diff));
    let ask = s.next_ask();
    s.history.open = Some(OpenCommit { index: 1, listing: Listing::Ready, skipped: Vec::new(), truncated: false, ask });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};

    use super::*;

    fn app() -> KrampstaApp {
        KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())))
    }

    #[test]
    fn dates_read_as_words_then_as_a_day() {
        let now = SCENE_NOW;
        assert_eq!(ago(now - 20, now), "just now");
        assert_eq!(ago(now - 5 * 60, now), "5 min ago");
        assert_eq!(ago(now - 3 * 3600, now), "3 h ago");
        assert_eq!(ago(now - 30 * 3600, now), "yesterday");
        assert_eq!(ago(now - 9 * 86_400, now), "9 days ago");
        assert_eq!(ago(now - 40 * 86_400, now), "2026-10-31");
    }

    #[test]
    fn only_the_last_ask_lands_and_an_open_commit_follows_a_new_read() {
        let mut app = app();
        app.show_git_tab(GitTab::History);
        assert_eq!(app.history.listing, Listing::Loading);
        let ask = app.history.ask;
        assert!(!app.land_commits(ask + 100, &Ok(GitDone::History(sample_log()))), "not asked for");
        assert!(app.land_commits(ask, &Ok(GitDone::History(sample_log()))));
        assert_eq!(app.history.listing, Listing::Ready);
        assert_eq!((app.history.rows.len(), app.history.lanes), (7, 2));
        // Dates as of a fixed time (landing uses the clock).
        app.take_history(sample_log(), SCENE_NOW);
        assert_eq!(app.history.when[0], "2 h ago");

        app.open_commit(2);
        let opened = app.history.open.as_ref().unwrap().ask;
        assert!(app.land_commits(opened, &Ok(GitDone::Shown(String::new(), RepoDiff::default()))));
        assert_eq!(app.history.open.as_ref().unwrap().listing, Listing::Ready);

        // A new commit on top: the one opened is still open, one place down.
        let mut log = sample_log();
        let mut newer = log.commits[0].clone();
        newer.hash = "f".repeat(40);
        newer.parents = vec![log.commits[0].hash.clone()];
        log.commits.insert(0, newer);
        app.take_history(log, SCENE_NOW);
        assert_eq!(app.history.open.as_ref().map(|o| o.index), Some(3));
        app.close_commit();
        assert!(app.history.open.is_none());
    }

    #[test]
    fn a_failure_says_why_and_a_change_reads_it_again_when_it_shows() {
        let mut app = app();
        app.show_git_tab(GitTab::History);
        let ask = app.history.ask;
        app.land_commits(ask, &Err("The project folder isn't in a Git repository".into()));
        assert!(matches!(&app.history.listing, Listing::Failed(why) if why.contains("Git")));
        app.history_changed();
        assert_eq!(app.history.listing, Listing::Stale, "the Git view isn't on screen");
        app.show_inspector(Inspector::Git);
        app.show_git_tab(GitTab::History);
        assert_eq!(app.history.listing, Listing::Loading);
    }
}
