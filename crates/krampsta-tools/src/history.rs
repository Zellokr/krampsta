//! The repository's history for the "Git" view: its commits, of every branch and tag, and what
//! one of them changed. Read-only, with the user's `git` (see `git.rs`), capped like the diff of
//! what is uncommitted.

use krampsta_agent::{Commit, CommitLog, CommitRef, RefKind, RepoChange, RepoDiff};

use crate::git::{MAX_FILE, MAX_FILES, MAX_TOTAL, git, is_binary, text};
use crate::project::Project;

/// Fields of a commit, and commits, apart (`git log --format`): never in a subject.
const FIELD: char = '\u{1f}';
const RECORD: char = '\u{1e}';

pub fn history(project: &Project, limit: usize) -> Result<CommitLog, String> {
    let root = project.root();
    if git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        // A repository with no commit yet (or no repository: `git` says which).
        git(root, &["rev-parse", "--git-dir"])?;
        return Ok(CommitLog::default());
    }
    let count = format!("--max-count={}", limit + 1);
    let format = format!("--format=%H{FIELD}%P{FIELD}%an{FIELD}%at{FIELD}%D{FIELD}%s{RECORD}");
    let args = ["log", "--all", "--exclude=refs/stash", "--topo-order", "--decorate=full", &count, &format];
    let out = text(git(root, &args)?);
    let mut commits: Vec<Commit> = out.split(RECORD).filter_map(parse_commit).collect();
    let truncated = commits.len() > limit;
    commits.truncate(limit);
    Ok(CommitLog { commits, truncated })
}

fn parse_commit(record: &str) -> Option<Commit> {
    let mut fields = record.trim_start_matches('\n').split(FIELD);
    let hash = fields.next()?.trim().to_owned();
    if hash.is_empty() {
        return None;
    }
    let parents = fields.next()?.split_whitespace().map(str::to_owned).collect();
    let author = fields.next()?.to_owned();
    let time = fields.next()?.trim().parse().unwrap_or(0);
    let refs = parse_refs(fields.next()?);
    let subject = fields.next()?.trim_end().to_owned();
    Some(Commit { hash, parents, author, time, subject, refs })
}

/// `%D` with full names: `HEAD -> refs/heads/main, refs/remotes/origin/main, tag: refs/tags/v1`.
/// A remote's `HEAD` (where its default branch is) is left out.
fn parse_refs(decoration: &str) -> Vec<CommitRef> {
    let mut refs = Vec::new();
    for part in decoration.split(", ").map(str::trim).filter(|p| !p.is_empty()) {
        let (head, name) = match part.strip_prefix("HEAD -> ") {
            Some(name) => (true, name),
            None => (false, part),
        };
        let name = name.strip_prefix("tag: ").unwrap_or(name);
        let found = if let Some(branch) = name.strip_prefix("refs/heads/") {
            (branch, if head { RefKind::Head } else { RefKind::Branch })
        } else if let Some(remote) = name.strip_prefix("refs/remotes/") {
            if remote.ends_with("/HEAD") {
                continue;
            }
            (remote, RefKind::Remote)
        } else if let Some(tag) = name.strip_prefix("refs/tags/") {
            (tag, RefKind::Tag)
        } else {
            // A detached `HEAD` alone, or a ref of another kind: not a name to show.
            continue;
        };
        refs.push(CommitRef { name: found.0.to_owned(), kind: found.1 });
    }
    refs
}

pub fn commit_diff(project: &Project, hash: &str) -> Result<RepoDiff, String> {
    // Only a hash: never something `git` could read as an option or a range.
    if hash.len() < 4 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("`{hash}` isn't a commit"));
    }
    let root = project.root();
    let parent = git(root, &["rev-parse", "--verify", "--quiet", &format!("{hash}^1")]).ok().map(text);
    let parent = parent.map(|p| p.trim().to_owned());
    let names = match &parent {
        Some(parent) => git(root, &["diff", "--name-status", "-z", "-M", "--no-ext-diff", parent, hash])?,
        None => git(root, &["diff-tree", "--root", "-r", "--name-status", "-z", "-M", "--no-commit-id", hash])?,
    };
    let mut diff = RepoDiff::default();
    let mut total = 0;
    for change in parse_name_status(&names) {
        if diff.changes.len() + diff.skipped.len() == MAX_FILES {
            diff.truncated = true;
            break;
        }
        let show = |rev: &str, path: &str| git(root, &["show", &format!("{rev}:{path}")]).ok();
        let before = match (&parent, change.status) {
            (Some(parent), status) if status != 'A' => show(parent, change.old_path.as_deref().unwrap_or(&change.path)),
            _ => None,
        };
        let after = if change.status == 'D' { None } else { show(hash, &change.path) };
        let size = before.as_ref().map_or(0, Vec::len) + after.as_ref().map_or(0, Vec::len);
        let big = [&before, &after].iter().any(|side| side.as_ref().is_some_and(|b| b.len() > MAX_FILE));
        let binary = [&before, &after].iter().any(|side| side.as_deref().is_some_and(is_binary));
        if big || binary || total + size > MAX_TOTAL {
            diff.skipped.push(change.path);
            continue;
        }
        total += size;
        let shared = |bytes: Vec<u8>| -> std::sync::Arc<str> { text(bytes).into() };
        diff.changes.push(RepoChange { path: change.path, before: before.map(shared), after: after.map(shared) });
    }
    Ok(diff)
}

/// One file of `--name-status -z`.
#[derive(Debug, PartialEq, Eq)]
struct NameStatus {
    status: char,
    path: String,
    /// A rename's or copy's old name.
    old_path: Option<String>,
}

/// `S\0path\0`, or `R100\0old\0new\0` for a rename or copy.
fn parse_name_status(output: &[u8]) -> Vec<NameStatus> {
    let mut fields =
        output.split(|b| *b == 0).filter(|f| !f.is_empty()).map(|f| String::from_utf8_lossy(f).into_owned());
    let mut changes = Vec::new();
    while let Some(code) = fields.next() {
        let Some(status) = code.chars().next() else { continue };
        let Some(first) = fields.next() else { break };
        let (path, old_path) = if matches!(status, 'R' | 'C') {
            match fields.next() {
                Some(new) => (new, Some(first)),
                None => (first, None),
            }
        } else {
            (first, None)
        };
        changes.push(NameStatus { status, path, old_path });
    }
    changes
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::path::Path;
    use std::process::Command;

    use super::*;

    fn run(dir: &Path, args: &[&str]) {
        let out = Command::new("git").args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn commit(dir: &Path, message: &str) {
        run(dir, &["add", "-A"]);
        run(dir, &["commit", "-q", "-m", message]);
    }

    /// main: first, second (tagged v1); a branch `topic` from first, merged into main.
    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run(root, &["init", "-q", "-b", "main"]);
        run(root, &["config", "user.email", "test@example.com"]);
        run(root, &["config", "user.name", "Ada"]);
        run(root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("a.txt"), "one\n").unwrap();
        std::fs::write(root.join("old.txt"), "moved\n").unwrap();
        commit(root, "first");
        run(root, &["checkout", "-q", "-b", "topic"]);
        std::fs::write(root.join("topic.txt"), "topic\n").unwrap();
        commit(root, "on topic");
        run(root, &["checkout", "-q", "main"]);
        std::fs::write(root.join("a.txt"), "two\n").unwrap();
        std::fs::rename(root.join("old.txt"), root.join("new.txt")).unwrap();
        commit(root, "second");
        run(root, &["tag", "v1"]);
        run(root, &["merge", "-q", "--no-ff", "-m", "merge topic", "topic"]);
        dir
    }

    #[test]
    fn the_history_has_every_branch_newest_first_with_its_names() {
        let dir = repo();
        let project = Project::open(dir.path()).unwrap();
        let log = history(&project, 50).unwrap();
        let subjects: Vec<&str> = log.commits.iter().map(|c| c.subject.as_str()).collect();
        assert_eq!(subjects.len(), 4);
        assert_eq!(subjects[0], "merge topic");
        assert_eq!(subjects[3], "first");
        assert!(!log.truncated);
        let merge = &log.commits[0];
        assert_eq!(merge.parents.len(), 2);
        assert_eq!(merge.author, "Ada");
        assert!(merge.time > 1_600_000_000);
        assert_eq!(merge.refs, [CommitRef { name: "main".into(), kind: RefKind::Head }]);
        let second = log.commits.iter().find(|c| c.subject == "second").unwrap();
        assert!(second.refs.contains(&CommitRef { name: "v1".into(), kind: RefKind::Tag }));
        let topic = log.commits.iter().find(|c| c.subject == "on topic").unwrap();
        assert!(topic.refs.contains(&CommitRef { name: "topic".into(), kind: RefKind::Branch }));

        let capped = history(&project, 2).unwrap();
        assert_eq!((capped.commits.len(), capped.truncated), (2, true));
    }

    #[test]
    fn a_commit_shows_what_it_changed_against_its_first_parent() {
        let dir = repo();
        let project = Project::open(dir.path()).unwrap();
        let log = history(&project, 50).unwrap();
        let hash_of = |subject: &str| log.commits.iter().find(|c| c.subject == subject).unwrap().hash.clone();

        let second = commit_diff(&project, &hash_of("second")).unwrap();
        let paths: Vec<&str> = second.changes.iter().map(|c| c.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "new.txt"]);
        assert_eq!(
            (second.changes[0].before.as_deref(), second.changes[0].after.as_deref()),
            (Some("one\n"), Some("two\n"))
        );
        assert_eq!(second.changes[1].before.as_deref(), Some("moved\n"), "a rename compares with the old name");

        let first = commit_diff(&project, &hash_of("first")).unwrap();
        assert!(first.changes.iter().all(|c| c.before.is_none()), "the first commit adds everything");

        let merge = commit_diff(&project, &hash_of("merge topic")).unwrap();
        assert_eq!(merge.changes.iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["topic.txt"]);

        assert!(commit_diff(&project, "--output=x").is_err());
    }

    #[test]
    fn a_repository_with_no_commit_has_an_empty_history() {
        let dir = tempfile::tempdir().unwrap();
        run(dir.path(), &["init", "-q"]);
        let project = Project::open(dir.path()).unwrap();
        assert_eq!(history(&project, 10).unwrap(), CommitLog::default());
        let plain = tempfile::tempdir().unwrap();
        assert!(history(&Project::open(plain.path()).unwrap(), 10).is_err());
    }

    #[test]
    fn names_parse_with_heads_remotes_and_tags() {
        let refs = parse_refs(
            "HEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1",
        );
        let kinds: Vec<(&str, RefKind)> = refs.iter().map(|r| (r.name.as_str(), r.kind)).collect();
        assert_eq!(kinds, [("main", RefKind::Head), ("origin/main", RefKind::Remote), ("v1", RefKind::Tag)]);
        assert!(parse_refs("HEAD").is_empty(), "a detached HEAD names nothing");
    }
}
