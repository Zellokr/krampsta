//! Branches and worktrees, for the "Git" view: list the local branches, check one out, and make
//! a worktree (a second checkout of the repository in its own folder) for a new branch, so
//! another agent can work there without touching this folder's files.
//!
//! A worktree goes beside the repository, in `<repository>.worktrees/<branch>` (a `/` in the
//! branch becomes `-`), and starts from what the project folder has checked out.

use std::path::{Path, PathBuf};

use krampsta_agent::Branch;

use crate::git::{git, text};
use crate::project::Project;

pub fn branches(project: &Project) -> Result<Vec<Branch>, String> {
    let format = "--format=%(refname:short)%00%(HEAD)%00%(worktreepath)";
    let listed = text(git(project.root(), &["for-each-ref", format, "refs/heads"])?);
    let branches = listed
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\0');
            let (name, head, worktree) = (fields.next()?, fields.next()?, fields.next().unwrap_or_default());
            let current = head == "*";
            Some(Branch { name: name.to_owned(), current, elsewhere: !current && !worktree.is_empty() })
        })
        .collect();
    Ok(branches)
}

pub fn switch(project: &Project, branch: &str) -> Result<(), String> {
    // A name never starts with `-`: nothing here can pass as an option to `git switch`.
    if branch.starts_with('-') || branch.trim().is_empty() {
        return Err(format!("\"{branch}\" isn't a branch"));
    }
    git(project.root(), &["switch", "--no-guess", branch]).map(drop)
}

pub fn add_worktree(project: &Project, branch: &str) -> Result<PathBuf, String> {
    let root = project.root();
    let branch = branch.trim();
    if branch.starts_with('-') || git(root, &["check-ref-format", "--branch", branch]).is_err() {
        return Err(format!("\"{branch}\" isn't a name Git allows for a branch"));
    }
    if git(root, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
        return Err(format!("A branch called {branch} exists already"));
    }
    let top = PathBuf::from(text(git(root, &["rev-parse", "--show-toplevel"])?).trim());
    let prefix = text(git(root, &["rev-parse", "--show-prefix"])?).trim().to_owned();
    let dir = folder_for(&top, branch).ok_or("The repository has no folder around it for the worktree")?;
    if dir.exists() {
        return Err(format!("{} exists already", dir.display()));
    }
    let path = dir.to_str().ok_or("The worktree's folder has a name Git can't be given")?;
    git(root, &["worktree", "add", "--quiet", "-b", branch, path])?;
    // The project may be a subfolder of the repository: the same one in the worktree.
    Ok(if prefix.is_empty() { dir } else { dir.join(prefix) })
}

/// `<parent>/<repository>.worktrees/<branch, `/` as `-`>`.
fn folder_for(top: &Path, branch: &str) -> Option<PathBuf> {
    let name = top.file_name()?.to_string_lossy();
    Some(top.parent()?.join(format!("{name}.worktrees")).join(branch.replace('/', "-")))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn run(dir: &Path, args: &[&str]) {
        let out = Command::new("git").args(args).current_dir(dir).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    /// A folder holding a repository `repo` with one commit on `main` and a branch `other`.
    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join("app")).unwrap();
        run(&root, &["init", "-q", "-b", "main"]);
        run(&root, &["config", "user.email", "test@example.com"]);
        run(&root, &["config", "user.name", "Test"]);
        run(&root, &["config", "commit.gpgsign", "false"]);
        std::fs::write(root.join("app/main.rs"), "fn main() {}\n").unwrap();
        run(&root, &["add", "."]);
        run(&root, &["commit", "-q", "-m", "first"]);
        run(&root, &["branch", "other"]);
        (dir, root)
    }

    fn names(project: &Project) -> Vec<(String, bool, bool)> {
        branches(project).unwrap().into_iter().map(|b| (b.name, b.current, b.elsewhere)).collect()
    }

    #[test]
    fn branches_list_and_switch_in_the_project_folder() {
        let (_dir, root) = repo();
        let project = Project::open(&root).unwrap();
        assert_eq!(names(&project), [("main".into(), true, false), ("other".into(), false, false)]);
        switch(&project, "other").unwrap();
        assert_eq!(names(&project)[1], ("other".into(), true, false));
        assert!(switch(&project, "nope").unwrap_err().contains("git switch failed"));
        assert!(switch(&project, "--detach").is_err(), "never an option");
    }

    #[test]
    fn a_worktree_gets_its_own_folder_and_branch_beside_the_repository() {
        let (dir, root) = repo();
        let project = Project::open(root.join("app")).unwrap();
        let made = add_worktree(&project, "feature/login").unwrap();
        let expected = dir.path().join("repo.worktrees").join("feature-login").join("app");
        assert_eq!(made.canonicalize().unwrap(), expected.canonicalize().unwrap(), "the project's folder in it");
        // (Line endings as the machine's Git checks files out.)
        assert_eq!(std::fs::read_to_string(made.join("main.rs")).unwrap().trim_end(), "fn main() {}");

        let listed = names(&project);
        assert!(listed.contains(&("feature/login".into(), false, true)), "checked out there: {listed:?}");
        assert!(switch(&project, "feature/login").is_err(), "Git keeps one checkout per branch");
        assert!(add_worktree(&project, "feature/login").unwrap_err().contains("exists already"));
        assert!(add_worktree(&project, "bad name").unwrap_err().contains("isn't a name"));
        assert!(add_worktree(&project, "-x").is_err());
    }
}
