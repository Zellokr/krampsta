//! The files a session changed, over its composer: what it wrote (its checkpoints,
//! `Session::writes`, from the first state of each file to the last) and what it proposed and
//! still waits for review in the workspace on screen, each with the lines it adds and removes.
//! Pressing one shows its diff: in "Changes" while it waits, in "Git" once written.
//!
//! The list is worked out when what it depends on changes (a stamp of the session's writes and
//! proposals, checked in `pump` and whenever the review changes), never in `view`.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use krampsta_core::SessionId;
use rune::Tx;
use rune_kit::diff::FileDiff;

use crate::files::Inspector;
use crate::state::KrampstaApp;

/// A file the session changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TouchedFile {
    pub path: String,
    pub adds: usize,
    pub dels: usize,
    /// Proposed and waiting for review (else written).
    pub pending: bool,
}

/// A session's changed files, and the stamp of what they were worked out from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// `None`: never worked out (as for a session that changed nothing).
    stamp: Option<u64>,
    pub files: Vec<TouchedFile>,
    /// The list is unfolded over the composer.
    pub open: bool,
}

impl Touched {
    /// Lines added and removed in all.
    pub fn totals(&self) -> (usize, usize) {
        self.files.iter().fold((0, 0), |(a, d), f| (a + f.adds, d + f.dels))
    }
}

/// The text behind an `Arc<str>`, as an address: a new version of a file is a new allocation.
fn address(text: &Arc<str>) -> usize {
    Arc::as_ptr(text).cast::<u8>() as usize
}

impl KrampstaApp {
    /// What `session`'s list depends on: its writes and the proposals it waits on, on screen.
    fn touched_stamp(&self, session: SessionId) -> u64 {
        let mut hash = DefaultHasher::new();
        if let Some(x) = self.session(session) {
            for w in x.writes() {
                (&w.path, address(&w.after)).hash(&mut hash);
            }
        }
        if self.shows_review_of(session) {
            for (i, change) in self.review.proposals().iter().enumerate() {
                if self.review.proposer(i) == Some(session) {
                    (&change.path, address(&change.after)).hash(&mut hash);
                }
            }
        }
        hash.finish()
    }

    /// Whether the review on screen is `session`'s workspace's.
    fn shows_review_of(&self, session: SessionId) -> bool {
        let root = self.session(session).and_then(|x| x.project.as_deref());
        root == self.project.as_ref().map(|p| p.root.as_path())
    }

    /// Works out again the lists whose writes or proposals changed. True if one did.
    pub(crate) fn refresh_touched(&mut self) -> bool {
        // A session that changed nothing hashes as nothing: it needs no view state for it.
        let nothing = DefaultHasher::new().finish();
        let sessions: Vec<SessionId> = self.sessions.iter().map(|x| x.id).collect();
        let mut changed = false;
        for session in sessions {
            let stamp = self.touched_stamp(session);
            let known = self.views.get(&session).and_then(|v| v.touched.stamp).unwrap_or(nothing);
            if known == stamp {
                continue;
            }
            let files = self.touched_files(session);
            let view = self.view_mut(session);
            view.touched.stamp = Some(stamp);
            if view.touched.files != files {
                view.touched.files = files;
                changed = true;
            }
        }
        changed
    }

    fn touched_files(&self, session: SessionId) -> Vec<TouchedFile> {
        let mut by_path: BTreeMap<&str, TouchedFile> = BTreeMap::new();
        if let Some(x) = self.session(session) {
            // Each file from what it held before the first write to what the last one left.
            let mut spans: BTreeMap<&str, (Option<&Arc<str>>, &Arc<str>)> = BTreeMap::new();
            for w in x.writes() {
                spans.entry(&w.path).and_modify(|span| span.1 = &w.after).or_insert((w.before.as_ref(), &w.after));
            }
            for (path, (before, after)) in spans {
                let diff = FileDiff::between(
                    before.map(|_| path.to_owned()),
                    Some(path.to_owned()),
                    before.map_or("", |b| b),
                    after,
                );
                let (adds, dels) = (diff.additions(), diff.deletions());
                if adds + dels > 0 {
                    by_path.insert(path, TouchedFile { path: path.to_owned(), adds, dels, pending: false });
                }
            }
        }
        if self.shows_review_of(session) {
            for (i, change) in self.review.proposals().iter().enumerate() {
                if self.review.proposer(i) != Some(session) {
                    continue;
                }
                let Some(diff) = self.review.file_diff(i) else { continue };
                let (adds, dels) = (diff.additions(), diff.deletions());
                by_path.insert(&change.path, TouchedFile { path: change.path.clone(), adds, dels, pending: true });
            }
        }
        by_path.into_values().collect()
    }

    /// Unfolds (or folds) the list over `session`'s composer.
    pub fn toggle_touched(&mut self, session: SessionId) {
        let view = self.view_mut(session);
        view.touched.open = !view.touched.open;
    }

    /// Shows `path`'s diff: in "Changes" while it waits for review, else in "Git".
    pub fn reveal_touched(&mut self, session: SessionId, path: &str, tx: &mut Tx) {
        self.focus_session(session);
        let pending =
            self.views.get(&session).is_some_and(|v| v.touched.files.iter().any(|f| f.path == path && f.pending));
        let (inspector, diff) =
            if pending { (Inspector::Changes, &mut self.diff) } else { (Inspector::Git, &mut self.repo.diff) };
        if let Some(file) = diff.file_index(path) {
            diff.set_collapsed(file, false);
            diff.scroll_to_file(file, tx);
        }
        self.show_inspector(inspector);
    }
}

/// The `touched` scene: a session that wrote one file and proposed two more, its list open.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use krampsta_core::{FileWrite, MessageRole};

    let id = s.new_session();
    let changes = crate::sample::changes();
    let Some(x) = s.session_mut(id) else { return };
    x.title = "Add jitter to retry backoff".into();
    let turn = x.push_message(MessageRole::User, "Add jitter to the retry backoff, and document it.");
    x.push_message(
        MessageRole::Assistant,
        "Done: the backoff spreads retries now. Review the two changes on the right.",
    );
    x.record_write(FileWrite {
        turn,
        path: "CHANGELOG.md".into(),
        before: None,
        after: "# Changelog\n\n- Retries wait with up to 20% jitter.\n".into(),
    });
    for change in changes {
        s.stage_proposal_from(id, change);
    }
    s.refresh_diff();
    s.view_mut(id).touched.open = true;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use krampsta_agent::{MockCatalog, MockConfig};
    use krampsta_core::{FileChange, FileWrite, MessageRole};

    use super::*;

    fn write(turn: krampsta_core::MessageId, path: &str, before: Option<&str>, after: &str) -> FileWrite {
        FileWrite { turn, path: path.into(), before: before.map(Into::into), after: after.into() }
    }

    #[test]
    fn writes_span_from_the_first_state_to_the_last_and_proposals_wait_on_top() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let id = app.new_session();
        let other = app.new_session();
        let x = app.session_mut(id).unwrap();
        let turn = x.push_message(MessageRole::User, "go");
        x.record_write(write(turn, "a.rs", Some("1\n"), "1\n2\n"));
        x.record_write(write(turn, "a.rs", Some("1\n2\n"), "1\n2\n3\n"));
        x.record_write(write(turn, "same.rs", Some("x\n"), "y\n"));
        x.record_write(write(turn, "same.rs", Some("y\n"), "x\n"));
        app.session_mut(other).unwrap().push_message(MessageRole::User, "go");
        app.stage_proposal_from(id, FileChange { path: "b.rs".into(), before: None, after: "new\n".into() });
        app.stage_proposal_from(other, FileChange { path: "c.rs".into(), before: None, after: "theirs\n".into() });
        app.refresh_diff();

        let files = &app.views[&id].touched.files;
        let summary: Vec<(&str, usize, usize, bool)> =
            files.iter().map(|f| (f.path.as_str(), f.adds, f.dels, f.pending)).collect();
        assert_eq!(summary, [("a.rs", 2, 0, false), ("b.rs", 1, 0, true)], "back where it was: not listed");
        assert_eq!(app.views[&other].touched.files.len(), 1, "each session its own");
        assert!(!app.refresh_touched(), "nothing changed since");
    }

    #[test]
    fn a_waiting_file_shows_in_changes_and_a_written_one_in_git() {
        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let id = app.new_session();
        // A proposal comes from a turn: a message of the user's.
        app.session_mut(id).unwrap().push_message(MessageRole::User, "go");
        app.stage_proposal_from(id, FileChange { path: "b.rs".into(), before: None, after: "new\n".into() });
        app.refresh_diff();
        let mut tx = rune::Tx::default();
        app.reveal_touched(id, "b.rs", &mut tx);
        assert_eq!(app.inspector, Inspector::Changes);
        app.reveal_touched(id, "a.rs", &mut tx);
        assert_eq!(app.inspector, Inspector::Git);
    }
}
