//! `git_status`: what the agent needs to know about the repository before or after a change,
//! without running a command (and asking the user to allow it): the branch, how it stands against
//! its upstream, and the files staged, not staged, untracked or in conflict, from the project
//! folder; plus the changes `edit_file` proposed that aren't on disk yet. It only reads.

use krampsta_agent::ToolSpec;
use serde_json::json;

use crate::git::{git, text};
use crate::project::Project;

pub const TOOL: &str = "git_status";
/// The most files listed in each group.
const MAX_LISTED: usize = 200;

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "The repository's state, read-only: the branch, its upstream and how far ahead or \
            behind it is, and the project's files staged, not staged, untracked or in conflict, plus the \
            changes you proposed with edit_file that aren't on disk yet. Use it instead of running \
            `git status`."
            .into(),
        parameters: json!({"type": "object", "properties": {}}),
    }
}

/// One file Git lists.
#[derive(Debug, Default, PartialEq, Eq)]
struct Entry {
    path: String,
    /// What the index holds against the last commit (`X`), and the folder against the index (`Y`);
    /// `.` for unchanged.
    staged: char,
    unstaged: char,
    /// A rename's or copy's old name.
    from: Option<String>,
    untracked: bool,
    conflicted: bool,
}

/// The branch lines of `--branch`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Branch {
    head: Option<String>,
    oid: Option<String>,
    upstream: Option<String>,
    ahead_behind: Option<(u32, u32)>,
}

/// `git status --porcelain=v2 --branch -z`, parsed.
fn parse(output: &[u8]) -> (Branch, Vec<Entry>) {
    let mut branch = Branch::default();
    let mut entries = Vec::new();
    let mut fields = output.split(|b| *b == 0).map(|f| String::from_utf8_lossy(f).into_owned());
    while let Some(line) = fields.next() {
        if let Some(header) = line.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.head" if value != "(detached)" => branch.head = Some(value.to_owned()),
                "branch.oid" if value != "(initial)" => branch.oid = Some(value.chars().take(7).collect()),
                "branch.upstream" => branch.upstream = Some(value.to_owned()),
                "branch.ab" => {
                    let mut counts = value.split(' ').map(|n| n.trim_start_matches(['+', '-']).parse().unwrap_or(0));
                    branch.ahead_behind = Some((counts.next().unwrap_or(0), counts.next().unwrap_or(0)));
                }
                _ => {}
            }
            continue;
        }
        let mut parts = line.splitn(2, ' ');
        let (kind, rest) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        // The XY field, then the fields each kind has before its path.
        let (skip, renamed) = match kind {
            "1" => (7, false),
            "2" => (8, true),
            "u" => (9, false),
            "?" => {
                entries.push(Entry { path: rest.to_owned(), untracked: true, ..Entry::default() });
                continue;
            }
            _ => continue,
        };
        let cols: Vec<&str> = rest.splitn(skip + 1, ' ').collect();
        let (Some(xy), Some(path)) = (cols.first(), cols.get(skip)) else { continue };
        let mut xy = xy.chars();
        let from = if renamed { fields.next() } else { None };
        entries.push(Entry {
            path: (*path).to_owned(),
            staged: xy.next().unwrap_or('.'),
            unstaged: xy.next().unwrap_or('.'),
            from,
            untracked: false,
            conflicted: kind == "u",
        });
    }
    (branch, entries)
}

/// The repository's state for the agent, paths from the project folder; `proposed` are the
/// paths `edit_file` proposed that aren't on disk yet.
pub fn run(project: &Project, mut proposed: Vec<String>) -> Result<String, String> {
    let root = project.root();
    let prefix = text(git(root, &["rev-parse", "--show-prefix"])?).trim().to_owned();
    let status = git(
        root,
        &["-c", "core.quotepath=off", "status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--", "."],
    )?;
    let (branch, entries) = parse(&status);
    let local = |path: &str| path.strip_prefix(prefix.as_str()).unwrap_or(path).to_owned();
    let mut out = branch_line(&branch);
    if !prefix.is_empty() {
        out.push_str(&format!(
            "\nThe project is the folder `{}` of the repository; paths are from it.",
            prefix.trim_end_matches('/')
        ));
    }
    let letter = |c: char| match c {
        'M' => "modified",
        'T' => "type changed",
        'A' => "added",
        'D' => "deleted",
        'R' => "renamed",
        'C' => "copied",
        _ => "changed",
    };
    let line = |e: &Entry, c: char| {
        let from = e.from.as_deref().map(|f| format!(" (from {})", local(f))).unwrap_or_default();
        format!("{} ({}){from}", local(&e.path), letter(c))
    };
    let conflicted: Vec<String> = entries.iter().filter(|e| e.conflicted).map(|e| local(&e.path)).collect();
    let staged: Vec<String> = entries
        .iter()
        .filter(|e| !e.conflicted && !e.untracked && e.staged != '.')
        .map(|e| line(e, e.staged))
        .collect();
    let unstaged: Vec<String> = entries
        .iter()
        .filter(|e| !e.conflicted && !e.untracked && e.unstaged != '.')
        .map(|e| line(e, e.unstaged))
        .collect();
    let untracked: Vec<String> = entries.iter().filter(|e| e.untracked).map(|e| local(&e.path)).collect();
    proposed.sort();
    let groups = [
        ("In conflict", conflicted),
        ("Staged", staged),
        ("Not staged", unstaged),
        ("Untracked", untracked),
        ("Proposed with edit_file, not on disk yet", proposed),
    ];
    if groups.iter().all(|(_, files)| files.is_empty()) {
        out.push_str("\nNothing differs from the last commit, and no change is proposed.");
    }
    for (title, files) in groups.iter().filter(|(_, files)| !files.is_empty()) {
        out.push_str(&format!("\n{title} ({}):", files.len()));
        for file in files.iter().take(MAX_LISTED) {
            out.push_str(&format!("\n  {file}"));
        }
        if files.len() > MAX_LISTED {
            out.push_str(&format!("\n  … and {} more", files.len() - MAX_LISTED));
        }
    }
    Ok(out)
}

fn branch_line(b: &Branch) -> String {
    let mut line = match (&b.head, &b.oid) {
        (Some(head), Some(_)) => format!("Branch: {head}"),
        (Some(head), None) => format!("Branch: {head}, with no commits yet"),
        (None, Some(oid)) => format!("Detached HEAD at {oid}"),
        (None, None) => "Detached HEAD".to_owned(),
    };
    match (&b.upstream, b.ahead_behind) {
        (Some(up), Some((0, 0))) => line.push_str(&format!(", up to date with {up}")),
        (Some(up), Some((ahead, behind))) => line.push_str(&format!(", {ahead} ahead and {behind} behind {up}")),
        (Some(up), None) => line.push_str(&format!(", tracking {up} (gone)")),
        (None, _) if b.head.is_some() => line.push_str(", with no upstream"),
        _ => {}
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain_v2_parses_the_branch_and_every_kind_of_entry() {
        let output = b"# branch.oid 0123456789abcdef\0# branch.head main\0# branch.upstream origin/main\0\
# branch.ab +2 -1\0\
1 M. N... 100644 100644 100644 aaa bbb src/a.rs\0\
1 .D N... 100644 100644 000000 aaa aaa gone.rs\0\
2 R. N... 100644 100644 100644 aaa bbb R100 new name.rs\0old.rs\0\
u UU N... 100644 100644 100644 100644 aaa bbb ccc both.rs\0\
? notes.txt\0";
        let (branch, entries) = parse(output);
        assert_eq!(branch_line(&branch), "Branch: main, 2 ahead and 1 behind origin/main");
        assert_eq!(entries.len(), 5);
        assert_eq!((entries[0].staged, entries[0].unstaged), ('M', '.'));
        assert_eq!(entries[1].unstaged, 'D');
        assert_eq!(entries[2].path, "new name.rs", "a path with a space");
        assert_eq!(entries[2].from.as_deref(), Some("old.rs"));
        assert!(entries[3].conflicted && entries[4].untracked);
    }

    #[test]
    fn a_branch_reads_as_a_person_would_say_it() {
        let detached = Branch { oid: Some("abc1234".into()), ..Branch::default() };
        assert_eq!(branch_line(&detached), "Detached HEAD at abc1234");
        let fresh = Branch { head: Some("main".into()), ..Branch::default() };
        assert_eq!(branch_line(&fresh), "Branch: main, with no commits yet, with no upstream");
        let even = Branch {
            head: Some("dev".into()),
            oid: Some("1".into()),
            upstream: Some("origin/dev".into()),
            ahead_behind: Some((0, 0)),
        };
        assert_eq!(branch_line(&even), "Branch: dev, up to date with origin/dev");
    }

    #[test]
    fn a_real_repository_lists_its_changes_from_the_project_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let run_git = |args: &[&str]| git(root, args).unwrap();
        run_git(&["init", "-q", "-b", "main"]);
        run_git(&["config", "user.email", "test@example.com"]);
        run_git(&["config", "user.name", "Test"]);
        run_git(&["config", "commit.gpgsign", "false"]);
        std::fs::create_dir_all(root.join("app/src")).unwrap();
        std::fs::write(root.join("app/src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(root.join("app/old.txt"), "old\n").unwrap();
        std::fs::write(root.join("outside.txt"), "not the project's\n").unwrap();
        run_git(&["add", "."]);
        run_git(&["commit", "-q", "-m", "first"]);
        std::fs::write(root.join("app/src/main.rs"), "fn main() { todo!() }\n").unwrap();
        std::fs::write(root.join("app/new.rs"), "\n").unwrap();
        std::fs::write(root.join("outside.txt"), "changed outside\n").unwrap();
        run_git(&["mv", "app/old.txt", "app/renamed.txt"]);

        let project = Project::open(root.join("app")).unwrap();
        let said = run(&project, vec!["src/lib.rs".into()]).unwrap();
        assert!(said.starts_with("Branch: main, with no upstream"), "{said}");
        assert!(said.contains("The project is the folder `app`"));
        assert!(said.contains("Staged (1):\n  renamed.txt (renamed) (from old.txt)"), "{said}");
        assert!(said.contains("Not staged (1):\n  src/main.rs (modified)"));
        assert!(said.contains("Untracked (1):\n  new.rs"));
        assert!(said.contains("Proposed with edit_file, not on disk yet (1):\n  src/lib.rs"));
        assert!(!said.contains("outside"), "only the project's files");

        let clean = tempfile::tempdir().unwrap();
        git(clean.path(), &["init", "-q"]).unwrap();
        let empty = run(&Project::open(clean.path()).unwrap(), Vec::new()).unwrap();
        assert!(empty.contains("Nothing differs from the last commit"), "{empty}");
    }
}
