//! Committing from the "Git" view: what the agent reads to propose a message (the project's
//! uncommitted changes as a unified diff, the new files' names and the last commits' subjects,
//! for their style), and the commit itself, of everything that differs in the project folder.
//!
//! Only the project folder's part of the repository counts (the project may be a subfolder),
//! as in the Git view's diff.

use crate::git::{git, text};
use crate::project::Project;

/// The most diff text the agent reads, in bytes: past it the rest is left out, with a note.
pub const MAX_DIFF: usize = 48 * 1024;
/// How many recent subjects show the repository's style.
const RECENT: &str = "10";

pub fn context(project: &Project) -> Result<String, String> {
    let root = project.root();
    let has_head = git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    let untracked = text(git(root, &["ls-files", "--others", "--exclude-standard", "--", "."])?);
    let (stat, mut diff) = if has_head {
        (
            text(git(root, &["diff", "HEAD", "--stat", "--", "."])?),
            text(git(root, &["-c", "core.quotepath=off", "diff", "HEAD", "--no-color", "--", "."])?),
        )
    } else {
        (String::new(), text(git(root, &["diff", "--cached", "--no-color", "--", "."])?))
    };
    if diff.trim().is_empty() && untracked.trim().is_empty() {
        return Err("Nothing to commit: the folder holds what the last commit does".into());
    }
    if diff.len() > MAX_DIFF {
        let mut cut = MAX_DIFF;
        while !diff.is_char_boundary(cut) {
            cut -= 1;
        }
        diff.truncate(cut);
        diff.push_str("\n[the rest of the diff is left out]\n");
    }
    let recent = if has_head { text(git(root, &["log", "-n", RECENT, "--format=%s"])?) } else { String::new() };
    let mut out = String::new();
    if !recent.trim().is_empty() {
        out.push_str("Recent commit subjects, newest first:\n");
        out.push_str(recent.trim_end());
        out.push_str("\n\n");
    }
    if !stat.trim().is_empty() {
        out.push_str("Changed files:\n");
        out.push_str(stat.trim_end());
        out.push_str("\n\n");
    }
    if !untracked.trim().is_empty() {
        out.push_str("New files (not in the diff):\n");
        out.push_str(untracked.trim_end());
        out.push_str("\n\n");
    }
    if !diff.trim().is_empty() {
        out.push_str("Diff:\n");
        out.push_str(&diff);
    }
    Ok(out)
}

/// Commits everything that differs in the project folder (new files too) with `message`. The
/// new commit's short hash and subject.
pub fn commit(project: &Project, message: &str) -> Result<String, String> {
    let root = project.root();
    let message = message.trim();
    if message.is_empty() {
        return Err("A commit needs a message".into());
    }
    let has_head = git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    git(root, &["add", "--all", "--", "."])?;
    // Only the project folder's files, even if other parts of the repository are staged; a
    // repository's first commit takes what is staged.
    let mut args = vec!["commit", "--quiet", "-m", message];
    if has_head {
        args.extend(["--only", "--", "."]);
    }
    git(root, &args)?;
    Ok(text(git(root, &["log", "-n", "1", "--format=%h %s"])?).trim().to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    fn run(dir: &Path, args: &[&str]) -> String {
        text(git(dir, args).unwrap())
    }

    /// A repository with one commit; the project is its `app` folder.
    fn repo() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        run(top, &["init", "--quiet", "--initial-branch=main"]);
        run(top, &["config", "user.email", "test@example.com"]);
        run(top, &["config", "user.name", "Test"]);
        run(top, &["config", "commit.gpgsign", "false"]);
        fs::create_dir(top.join("app")).unwrap();
        fs::write(top.join("app/main.rs"), "fn main() {}\n").unwrap();
        fs::write(top.join("other.txt"), "one\n").unwrap();
        run(top, &["add", "."]);
        run(top, &["commit", "--quiet", "-m", "Start the app"]);
        let project = Project::open(top.join("app")).unwrap();
        (dir, project)
    }

    #[test]
    fn the_context_has_the_diff_the_new_files_and_the_recent_subjects() {
        let (dir, project) = repo();
        assert!(context(&project).unwrap_err().contains("Nothing to commit"));
        fs::write(dir.path().join("app/main.rs"), "fn main() { run() }\n").unwrap();
        fs::write(dir.path().join("app/run.rs"), "pub fn run() {}\n").unwrap();
        fs::write(dir.path().join("other.txt"), "two\n").unwrap();
        let context = context(&project).unwrap();
        assert!(context.contains("Start the app"), "{context}");
        assert!(context.contains("+fn main() { run() }"), "{context}");
        assert!(context.contains("run.rs"), "{context}");
        assert!(!context.contains("other.txt"), "outside the project: {context}");
    }

    #[test]
    fn a_commit_takes_the_projects_changes_and_new_files_only() {
        let (dir, project) = repo();
        fs::write(dir.path().join("app/main.rs"), "fn main() { run() }\n").unwrap();
        fs::write(dir.path().join("app/run.rs"), "pub fn run() {}\n").unwrap();
        fs::write(dir.path().join("other.txt"), "two\n").unwrap();
        run(dir.path(), &["add", "other.txt"]);
        assert!(commit(&project, "  ").is_err(), "no message");

        let made = commit(&project, "Run the app\n\nIt runs now.").unwrap();
        assert!(made.ends_with(" Run the app"), "{made}");
        let files = run(dir.path(), &["show", "--name-only", "--format=", "HEAD"]);
        assert_eq!(files.trim_end().lines().collect::<Vec<_>>(), ["app/main.rs", "app/run.rs"]);
        let left = run(dir.path(), &["status", "--porcelain"]);
        assert!(left.contains("other.txt"), "the rest of the repository waits: {left}");
        assert_eq!(run(dir.path(), &["log", "-n", "1", "--format=%b"]).trim(), "It runs now.");
    }
}
