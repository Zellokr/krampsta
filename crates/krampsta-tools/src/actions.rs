//! What the "Git" view's history does to the repository: fetch, pull (fast-forward only), push,
//! and checkout, cherry-pick and revert of one commit. Each runs the user's `git` (see `git.rs`)
//! and says in a line what happened. A cherry-pick or revert that conflicts is aborted, so the
//! repository is never left half-way; a pull that would need a merge is refused.

use std::path::Path;

use krampsta_agent::GitAction;

use crate::git::{git, text};
use crate::project::Project;

pub fn act(project: &Project, action: &GitAction) -> Result<String, String> {
    let root = project.root();
    match action {
        GitAction::Fetch => {
            remote(root)?;
            git(root, &["fetch", "--all", "--prune", "--quiet"])?;
            Ok("Fetched every remote.".to_owned())
        }
        GitAction::Pull => {
            let (branch, upstream) = (branch(root)?, upstream(root)?);
            let before = head(root)?;
            git(root, &["pull", "--ff-only", "--quiet"]).map_err(|why| {
                if why.contains("Not possible to fast-forward") || why.contains("diverging") {
                    format!(
                        "{branch} and {upstream} have both moved on: pulling would need a merge, so nothing changed."
                    )
                } else {
                    why
                }
            })?;
            let after = head(root)?;
            Ok(if before == after {
                format!("{branch} was already up to date with {upstream}.")
            } else {
                format!("Pulled {upstream} into {branch} ({} → {}).", short(&before), short(&after))
            })
        }
        GitAction::Push => {
            let branch = branch(root)?;
            match upstream(root) {
                Ok(upstream) => {
                    git(root, &["push", "--quiet"])?;
                    Ok(format!("Pushed {branch} to {upstream}."))
                }
                Err(_) => {
                    let remote = remote(root)?;
                    git(root, &["push", "--quiet", "--set-upstream", &remote, &branch])?;
                    Ok(format!("Pushed {branch} to {remote}/{branch}, now its upstream."))
                }
            }
        }
        GitAction::Checkout(hash) => {
            let hash = commit(hash)?;
            git(root, &["checkout", "--quiet", "--detach", hash])?;
            Ok(format!("Checked out {} (detached: no branch moves with new commits).", short(hash)))
        }
        GitAction::CherryPick(hash) => {
            let hash = commit(hash)?;
            let mut args = vec!["cherry-pick"];
            args.extend(mainline(root, hash));
            args.push(hash);
            apply(root, &args, "cherry-pick")?;
            Ok(format!("Applied {} on top as {}.", short(hash), short(&head(root)?)))
        }
        GitAction::Revert(hash) => {
            let hash = commit(hash)?;
            let mut args = vec!["revert", "--no-edit"];
            args.extend(mainline(root, hash));
            args.push(hash);
            apply(root, &args, "revert")?;
            Ok(format!("Reverted {} as {}.", short(hash), short(&head(root)?)))
        }
    }
}

/// Runs a cherry-pick or revert; if it stops on a conflict, aborts it and says so.
fn apply(root: &Path, args: &[&str], what: &str) -> Result<(), String> {
    let Err(why) = git(root, args) else { return Ok(()) };
    if git(root, &[what, "--abort"]).is_ok() {
        return Err(format!("The {what} conflicted with what the branch has, so it was undone: nothing changed."));
    }
    Err(why)
}

/// A merge commit is applied (or undone) against its first parent.
fn mainline(root: &Path, hash: &str) -> Option<&'static str> {
    let parents = git(root, &["rev-list", "--parents", "-n", "1", hash]).ok().map(text)?;
    (parents.split_whitespace().count() > 2).then_some("--mainline=1")
}

/// Only a hash reaches `git`: never something it could read as an option.
fn commit(hash: &str) -> Result<&str, String> {
    if hash.len() >= 4 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(hash)
    } else {
        Err(format!("`{hash}` isn't a commit"))
    }
}

fn short(hash: &str) -> &str {
    hash.get(..7).unwrap_or(hash)
}

fn head(root: &Path) -> Result<String, String> {
    Ok(text(git(root, &["rev-parse", "HEAD"])?).trim().to_owned())
}

/// The branch checked out; detached, there is none to pull or push.
fn branch(root: &Path) -> Result<String, String> {
    git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map(|b| text(b).trim().to_owned())
        .map_err(|_| "No branch is checked out (HEAD is detached): check one out first.".to_owned())
}

/// The branch's upstream (`origin/main`).
fn upstream(root: &Path) -> Result<String, String> {
    git(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"])
        .map(|u| text(u).trim().to_owned())
        .map_err(|_| "The branch has no upstream: push it first.".to_owned())
}

/// The remote to push a new branch to: `origin`, else the only one.
fn remote(root: &Path) -> Result<String, String> {
    let remotes = text(git(root, &["remote"])?);
    let names: Vec<&str> = remotes.lines().map(str::trim).filter(|r| !r.is_empty()).collect();
    match names.as_slice() {
        [] => Err("This repository has no remote.".to_owned()),
        _ if names.contains(&"origin") => Ok("origin".to_owned()),
        [one] => Ok((*one).to_owned()),
        _ => Err(format!("This repository has several remotes ({}) and none is origin.", names.join(", "))),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use std::process::Command;

    use super::*;

    fn run(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git").args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn setup(dir: &Path) {
        run(dir, &["config", "user.email", "test@example.com"]);
        run(dir, &["config", "user.name", "Ada"]);
        run(dir, &["config", "commit.gpgsign", "false"]);
    }

    fn commit_file(dir: &Path, file: &str, body: &str, message: &str) -> String {
        std::fs::write(dir.join(file), body).unwrap();
        run(dir, &["add", "-A"]);
        run(dir, &["commit", "-q", "-m", message]);
        run(dir, &["rev-parse", "HEAD"])
    }

    /// A bare "remote", a clone of it to work in, and a second clone that pushes behind its back.
    fn repos() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let (remote, work, other) = (dir.path().join("remote.git"), dir.path().join("work"), dir.path().join("other"));
        run(dir.path(), &["init", "-q", "--bare", "-b", "main", remote.to_str().unwrap()]);
        run(dir.path(), &["clone", "-q", remote.to_str().unwrap(), work.to_str().unwrap()]);
        setup(&work);
        run(&work, &["checkout", "-q", "-b", "main"]);
        commit_file(&work, "a.txt", "one\n", "first");
        run(&work, &["push", "-q", "-u", "origin", "main"]);
        run(dir.path(), &["clone", "-q", remote.to_str().unwrap(), other.to_str().unwrap()]);
        setup(&other);
        (dir, work, other)
    }

    #[test]
    fn fetch_pull_and_push_move_the_branch_with_its_upstream() {
        let (_dir, work, other) = repos();
        let project = Project::open(&work).unwrap();
        commit_file(&other, "b.txt", "from the other clone\n", "theirs");
        run(&other, &["push", "-q"]);

        assert_eq!(act(&project, &GitAction::Fetch).unwrap(), "Fetched every remote.");
        let pulled = act(&project, &GitAction::Pull).unwrap();
        assert!(pulled.starts_with("Pulled origin/main into main"), "{pulled}");
        assert!(work.join("b.txt").is_file());
        assert!(act(&project, &GitAction::Pull).unwrap().contains("already up to date"));

        commit_file(&work, "c.txt", "mine\n", "mine");
        assert_eq!(act(&project, &GitAction::Push).unwrap(), "Pushed main to origin/main.");
        run(&work, &["checkout", "-q", "-b", "topic"]);
        let pushed = act(&project, &GitAction::Push).unwrap();
        assert_eq!(pushed, "Pushed topic to origin/topic, now its upstream.");
    }

    #[test]
    fn a_pull_that_needs_a_merge_changes_nothing() {
        let (_dir, work, other) = repos();
        let project = Project::open(&work).unwrap();
        commit_file(&other, "b.txt", "theirs\n", "theirs");
        run(&other, &["push", "-q"]);
        let mine = commit_file(&work, "c.txt", "mine\n", "mine");
        let why = act(&project, &GitAction::Pull).unwrap_err();
        assert!(why.contains("pulling would need a merge"), "{why}");
        assert_eq!(run(&work, &["rev-parse", "HEAD"]), mine);
    }

    #[test]
    fn cherry_pick_revert_and_checkout_one_commit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        run(root, &["init", "-q", "-b", "main"]);
        setup(root);
        commit_file(root, "a.txt", "one\n", "first");
        run(root, &["checkout", "-q", "-b", "topic"]);
        let picked = commit_file(root, "t.txt", "topic\n", "on topic");
        run(root, &["checkout", "-q", "main"]);
        let project = Project::open(root).unwrap();

        let said = act(&project, &GitAction::CherryPick(picked.clone())).unwrap();
        assert!(said.starts_with(&format!("Applied {}", &picked[..7])), "{said}");
        assert!(root.join("t.txt").is_file());

        let head = run(root, &["rev-parse", "HEAD"]);
        assert!(act(&project, &GitAction::Revert(head)).unwrap().starts_with("Reverted"));
        assert!(!root.join("t.txt").exists());

        // A conflicting cherry-pick is undone.
        let clash = commit_file(root, "a.txt", "two\n", "two");
        run(root, &["checkout", "-q", "topic"]);
        commit_file(root, "a.txt", "three\n", "three");
        let before = run(root, &["rev-parse", "HEAD"]);
        let why = act(&project, &GitAction::CherryPick(clash)).unwrap_err();
        assert!(why.contains("conflicted"), "{why}");
        assert_eq!(run(root, &["rev-parse", "HEAD"]), before);
        assert_eq!(run(root, &["status", "--porcelain"]), "", "nothing half-applied");

        assert!(act(&project, &GitAction::Checkout(picked.clone())).unwrap().contains("detached"));
        assert_eq!(run(root, &["rev-parse", "HEAD"]), picked);
        assert!(act(&project, &GitAction::Push).unwrap_err().contains("detached"));
        assert!(act(&project, &GitAction::Checkout("--orphan".into())).is_err());
    }
}
