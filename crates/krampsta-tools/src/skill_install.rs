//! Adding a skill from a folder of a GitHub repository: fetched whole (text files only, within
//! limits) for the person to read, then written in the project's skills folder, never over one
//! that exists. Nothing in it runs: a skill is text the agent follows, and its commands still ask.
//!
//! The URL is a repository (`github.com/owner/repo`, whose root holds `SKILL.md`), a folder in it
//! (`…/tree/branch/skills/name`) or its `SKILL.md` (`…/blob/branch/skills/name/SKILL.md`). The
//! files come from GitHub's API (the tree) and `raw.githubusercontent.com` (each file).

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::time::Duration;

use krampsta_agent::{CancellationToken, FetchedSkill, SkillFile};
use serde::Deserialize;

use crate::guidance::{SKILL_DIRS, front_matter};
use crate::project::Project;

/// Most files a skill may hold (installed or not).
pub const MAX_FILES: usize = 64;
/// The largest file installed; a larger one is left out.
pub const MAX_FILE: u64 = 256 * 1024;
/// Most bytes installed in all.
pub const MAX_TOTAL: usize = 1024 * 1024;
/// The longest a skill's name may be.
const MAX_NAME: usize = 64;
const TIMEOUT: Duration = Duration::from_secs(20);

/// Where GitHub answers: its API and its raw files (tests point both at a local server).
#[derive(Clone, Debug)]
pub struct GitHub {
    pub api: String,
    pub raw: String,
}

impl Default for GitHub {
    fn default() -> Self {
        GitHub { api: "https://api.github.com".into(), raw: "https://raw.githubusercontent.com".into() }
    }
}

/// What a URL names: a repository, the branch or tag if it says one, and a folder in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub owner: String,
    pub repo: String,
    /// The rest of the path after `tree/` or `blob/`: the branch and then the folder, which can't
    /// be told apart when the branch has a `/` (tried shortest first).
    pub rest: Vec<String>,
}

/// The repository and folder `url` names.
pub fn parse(url: &str) -> Result<Place, String> {
    let bad = || {
        format!(
            "`{}` isn't a GitHub repository or folder: give one such as \
             https://github.com/owner/repo/tree/main/skills/name",
            url.trim()
        )
    };
    let parsed = reqwest::Url::parse(url.trim()).map_err(|_| bad())?;
    if parsed.scheme() != "https" || !matches!(parsed.host_str(), Some("github.com" | "www.github.com")) {
        return Err(bad());
    }
    let parts: Vec<&str> = parsed.path().split('/').filter(|p| !p.is_empty()).collect();
    let (owner, repo) = match parts.as_slice() {
        [owner, repo, ..] => (owner.to_string(), repo.trim_end_matches(".git").to_owned()),
        _ => return Err(bad()),
    };
    let mut rest: Vec<String> = match parts.get(2) {
        None => Vec::new(),
        Some(&("tree" | "blob")) if parts.len() > 3 => parts[3..].iter().map(|p| (*p).to_owned()).collect(),
        Some(_) => return Err(bad()),
    };
    // A link to the guide names its folder.
    if rest.last().is_some_and(|p| p == "SKILL.md") {
        rest.pop();
    }
    Ok(Place { owner, repo, rest })
}

#[derive(Deserialize)]
struct Repo {
    default_branch: String,
}

#[derive(Deserialize)]
struct Tree {
    tree: Vec<Entry>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
struct Entry {
    path: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    size: u64,
}

/// Fetches the skill `url` names, to go in `project` (which it reads only to say where).
pub fn fetch(
    url: &str,
    project: &Project,
    github: &GitHub,
    cancel: &CancellationToken,
) -> Result<FetchedSkill, String> {
    let place = parse(url)?;
    let client = client()?;
    let (branch, folder, tree) = find_tree(&client, github, &place)?;
    if tree.truncated {
        return Err("the repository is too large to list; give the URL of a smaller one".into());
    }
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    let entries: Vec<&Entry> = tree.tree.iter().filter(|e| e.kind == "blob" && e.path.starts_with(&prefix)).collect();
    if !entries.iter().any(|e| e.path == format!("{prefix}SKILL.md")) {
        return Err(no_guide(&folder, &tree));
    }
    if entries.len() > MAX_FILES {
        return Err(format!("the skill holds {} files; at most {MAX_FILES} can be added", entries.len()));
    }
    let mut files = Vec::new();
    let mut skipped = Vec::new();
    let mut total = 0;
    for entry in entries {
        if cancel.is_cancelled() {
            return Err("Stopped.".into());
        }
        let inside = entry.path[prefix.len()..].to_owned();
        if entry.size > MAX_FILE {
            skipped.push((inside, format!("larger than {} KB", MAX_FILE / 1024)));
            continue;
        }
        let address = format!("{}/{}/{}/{branch}/{}", github.raw, place.owner, place.repo, entry.path);
        let bytes = get(&client, &address, MAX_FILE)?;
        let Some(text) = String::from_utf8(bytes).ok().filter(|t| !t.contains('\0')) else {
            skipped.push((inside, "not text".into()));
            continue;
        };
        total += text.len();
        if total > MAX_TOTAL {
            return Err(format!("the skill is larger than {} KB; it can't be added", MAX_TOTAL / 1024));
        }
        files.push(SkillFile { path: inside, text });
    }
    skipped.sort();
    // The guide first, then the rest by path.
    files.sort_by(|a, b| (a.path != "SKILL.md").cmp(&(b.path != "SKILL.md")).then_with(|| a.path.cmp(&b.path)));
    let guide = files.first().filter(|f| f.path == "SKILL.md").ok_or("its SKILL.md isn't text")?;
    let (name, description) = front_matter(&guide.text);
    let folder_name = folder.rsplit('/').next().filter(|f| !f.is_empty()).unwrap_or(&place.repo);
    let name = name.filter(|n| is_name(n)).unwrap_or_else(|| folder_name.to_ascii_lowercase());
    if !is_name(&name) {
        return Err(format!("`{name}` can't name a skill: lowercase letters, digits and hyphens only"));
    }
    let description = description.filter(|d| !d.is_empty()).ok_or(
        "its SKILL.md says nothing of what it is for (no `description`), so the agent couldn't tell when to use it",
    )?;
    let dir = format!("{}/{name}", skills_dir(project));
    if project.root().join(&dir).exists() {
        return Err(format!("the project already has `{dir}`; remove it first to add this one"));
    }
    let source = format!("https://github.com/{}/{}/tree/{branch}/{folder}", place.owner, place.repo);
    Ok(FetchedSkill { name, description, source: source.trim_end_matches('/').to_owned(), dir, files, skipped })
}

/// Writes `skill` in `project`: its folder new (never over one), every file in it. A failure
/// takes the folder away again, so it is all or nothing.
pub fn install(project: &Project, skill: &FetchedSkill) -> Result<(), String> {
    if !is_name(&skill.name) || skill.dir.rsplit('/').next() != Some(skill.name.as_str()) {
        return Err(format!("`{}` can't name a skill", skill.name));
    }
    let folder = project.resolve_for_write(&skill.dir)?;
    if let Some(parent) = folder.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not make {}: {e}", parent.display()))?;
    }
    std::fs::create_dir(&folder).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!("the project already has `{}`", skill.dir),
        _ => format!("could not make `{}`: {e}", skill.dir),
    })?;
    let written = skill.files.iter().try_for_each(|file| write(&folder, file));
    if let Err(e) = written {
        // The folder is the one just made: nothing of the person's is in it.
        if let Err(gone) = std::fs::remove_dir_all(&folder) {
            return Err(format!("{e}; and `{}` could not be taken away again: {gone}", skill.dir));
        }
        return Err(e);
    }
    Ok(())
}

fn write(folder: &Path, file: &SkillFile) -> Result<(), String> {
    let parts: Vec<&str> = file.path.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains(['\\', ':'])) {
        return Err(format!("`{}` can't be a path inside the skill", file.path));
    }
    let path = parts.iter().fold(folder.to_path_buf(), |path, part| path.join(part));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("could not make the folder of `{}`: {e}", file.path))?;
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .and_then(|mut f| f.write_all(file.text.as_bytes()))
        .map_err(|e| format!("could not write `{}`: {e}", file.path))
}

/// Where the project keeps its skills: the folder it already uses, else `.agents/skills`.
fn skills_dir(project: &Project) -> &'static str {
    SKILL_DIRS.iter().find(|d| project.root().join(d).is_dir()).copied().unwrap_or(SKILL_DIRS[0])
}

/// A skill's name: lowercase letters, digits and hyphens, as its folder.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('-')
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The branch, the folder and the repository's tree: a path after `tree/` is tried as branch and
/// folder at each `/` until the branch exists; without one, the repository's default branch.
fn find_tree(
    client: &reqwest::blocking::Client,
    github: &GitHub,
    place: &Place,
) -> Result<(String, String, Tree), String> {
    let repo = format!("{}/repos/{}/{}", github.api, place.owner, place.repo);
    if place.rest.is_empty() {
        let bytes = get(client, &repo, 64 * 1024)?;
        let info: Repo = serde_json::from_slice(&bytes).map_err(|e| format!("GitHub's answer can't be read: {e}"))?;
        let tree = tree(client, &repo, &info.default_branch)?.ok_or("the repository's branch has no files")?;
        return Ok((info.default_branch, String::new(), tree));
    }
    for split in 1..=place.rest.len() {
        let branch = place.rest[..split].join("/");
        if let Some(tree) = tree(client, &repo, &branch)? {
            return Ok((branch, place.rest[split..].join("/"), tree));
        }
    }
    Err(format!("GitHub has no branch `{}` in {}/{}", place.rest[0], place.owner, place.repo))
}

/// The tree of `branch`, or `None` when it doesn't exist.
fn tree(client: &reqwest::blocking::Client, repo: &str, branch: &str) -> Result<Option<Tree>, String> {
    let address = format!("{repo}/git/trees/{branch}?recursive=1");
    let response = client.get(&address).send().map_err(|e| readable(&address, &e))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let bytes = body(response, &address, 8 * 1024 * 1024)?;
    serde_json::from_slice(&bytes).map(Some).map_err(|e| format!("GitHub's answer can't be read: {e}"))
}

/// Says that `folder` holds no guide, and where the repository's skills are, if it has any.
fn no_guide(folder: &str, tree: &Tree) -> String {
    let at = if folder.is_empty() { "the repository's root".to_owned() } else { format!("`{folder}`") };
    let prefix = if folder.is_empty() { String::new() } else { format!("{folder}/") };
    let found: Vec<&str> = tree
        .tree
        .iter()
        .filter(|e| e.kind == "blob" && e.path.starts_with(&prefix) && e.path.ends_with("/SKILL.md"))
        .filter_map(|e| e.path.strip_suffix("/SKILL.md"))
        .take(6)
        .collect();
    match found.as_slice() {
        [] => format!("{at} holds no SKILL.md, so it isn't a skill"),
        some => format!("{at} holds no SKILL.md; give the URL of one of its skills: {}", some.join(", ")),
    }
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(concat!("krampsta/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("the HTTP client could not start: {e}"))
}

/// A successful answer's body, at most `max` bytes.
fn get(client: &reqwest::blocking::Client, address: &str, max: u64) -> Result<Vec<u8>, String> {
    let response = client.get(address).send().map_err(|e| readable(address, &e))?;
    body(response, address, max)
}

fn body(response: reqwest::blocking::Response, address: &str, max: u64) -> Result<Vec<u8>, String> {
    let status = response.status();
    if status == reqwest::StatusCode::FORBIDDEN || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return Err(
            "GitHub refused to answer for now (its limit for requests without an account); try again later".into()
        );
    }
    if !status.is_success() {
        return Err(format!("{address} answered HTTP {status}"));
    }
    let mut bytes = Vec::new();
    response.take(max + 1).read_to_end(&mut bytes).map_err(|e| format!("{address} stopped arriving: {e}"))?;
    if bytes.len() as u64 > max {
        return Err(format!("{address} is larger than expected"));
    }
    Ok(bytes)
}

fn readable(address: &str, e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("{address} took longer than {} s to answer", TIMEOUT.as_secs())
    } else if e.is_connect() {
        format!("{address} could not be reached")
    } else {
        format!("{address} could not be fetched: {e}")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::net::TcpListener;

    use super::*;

    /// A GitHub that answers `routes` (path and query → body) and 404 to the rest.
    fn github(routes: Vec<(String, Vec<u8>)>) -> GitHub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let routes: HashMap<String, Vec<u8>> = routes.into_iter().collect();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut request = [0; 4096];
                let n = stream.read(&mut request).unwrap_or(0);
                let line = String::from_utf8_lossy(&request[..n]).lines().next().unwrap_or_default().to_owned();
                let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                let (status, body) = match routes.get(&path) {
                    Some(body) => ("200 OK", body.clone()),
                    None => ("404 Not Found", b"{}".to_vec()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body);
            }
        });
        GitHub { api: format!("{base}/api"), raw: format!("{base}/raw") }
    }

    const GUIDE: &str =
        "---\nname: demo\ndescription: Checks the demo before a release.\n---\n\n# Demo\n\nRun `scripts/check.sh`.\n";

    /// A repository with a skill at `skills/demo` on `branch`: its guide, a script, an image and
    /// a file too large, and another skill beside it.
    fn repo(branch: &str) -> Vec<(String, Vec<u8>)> {
        let tree = serde_json::json!({ "tree": [
            { "path": "README.md", "type": "blob", "size": 10 },
            { "path": "skills", "type": "tree" },
            { "path": "skills/demo/SKILL.md", "type": "blob", "size": GUIDE.len() },
            { "path": "skills/demo/scripts/check.sh", "type": "blob", "size": 12 },
            { "path": "skills/demo/logo.png", "type": "blob", "size": 4 },
            { "path": "skills/demo/huge.txt", "type": "blob", "size": MAX_FILE + 1 },
            { "path": "skills/other/SKILL.md", "type": "blob", "size": 10 },
        ], "truncated": false });
        let raw = |p: &str| format!("/raw/o/r/{branch}/skills/demo/{p}");
        vec![
            (format!("/api/repos/o/r/git/trees/{branch}?recursive=1"), tree.to_string().into_bytes()),
            ("/api/repos/o/r".into(), br#"{"default_branch":"main"}"#.to_vec()),
            (raw("SKILL.md"), GUIDE.as_bytes().to_vec()),
            (raw("scripts/check.sh"), b"cargo test\n".to_vec()),
            (raw("logo.png"), vec![0x89, b'P', 0, b'G']),
        ]
    }

    fn project() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let project = Project::open(dir.path()).unwrap();
        (dir, project)
    }

    fn fetch_from(url: &str, project: &Project, github: &GitHub) -> Result<FetchedSkill, String> {
        fetch(url, project, github, &CancellationToken::new())
    }

    #[test]
    fn urls_name_a_repository_a_folder_or_its_guide() {
        let place = parse("https://github.com/o/r/tree/main/skills/demo").unwrap();
        assert_eq!((place.owner.as_str(), place.repo.as_str()), ("o", "r"));
        assert_eq!(place.rest, ["main", "skills", "demo"]);
        assert_eq!(
            parse("https://github.com/o/r/blob/main/skills/demo/SKILL.md").unwrap().rest,
            ["main", "skills", "demo"]
        );
        assert!(parse("https://github.com/o/r.git").unwrap().rest.is_empty());
        for bad in [
            "http://github.com/o/r",
            "https://gitlab.com/o/r",
            "https://github.com/o",
            "github.com/o/r",
            "https://github.com/o/r/issues",
        ] {
            assert!(parse(bad).unwrap_err().contains("isn't a GitHub repository"), "{bad}");
        }
    }

    #[test]
    fn a_folder_comes_whole_its_guide_first_binaries_and_large_files_left_out() {
        let (_dir, project) = project();
        let skill =
            fetch_from("https://github.com/o/r/tree/main/skills/demo", &project, &github(repo("main"))).unwrap();
        assert_eq!(skill.name, "demo");
        assert_eq!(skill.description, "Checks the demo before a release.");
        assert_eq!(skill.dir, ".agents/skills/demo");
        assert_eq!(skill.source, "https://github.com/o/r/tree/main/skills/demo");
        let paths: Vec<&str> = skill.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["SKILL.md", "scripts/check.sh"]);
        assert_eq!(
            skill.skipped,
            [("huge.txt".to_owned(), "larger than 256 KB".to_owned()), ("logo.png".to_owned(), "not text".to_owned())]
        );
    }

    #[test]
    fn a_branch_with_a_slash_is_found() {
        let (_dir, project) = project();
        let url = "https://github.com/o/r/tree/feature/x/skills/demo";
        let skill = fetch_from(url, &project, &github(repo("feature/x"))).unwrap();
        assert_eq!(skill.source, "https://github.com/o/r/tree/feature/x/skills/demo");
    }

    #[test]
    fn a_folder_without_a_guide_says_where_the_skills_are() {
        let (_dir, project) = project();
        let error = fetch_from("https://github.com/o/r", &project, &github(repo("main"))).unwrap_err();
        assert!(
            error.contains("holds no SKILL.md; give the URL of one of its skills: skills/demo, skills/other"),
            "{error}"
        );
        let error = fetch_from("https://github.com/o/r/tree/nope/x", &project, &github(repo("main"))).unwrap_err();
        assert!(error.contains("no branch `nope`"), "{error}");
    }

    #[test]
    fn installing_writes_every_file_once_and_never_over_a_skill() {
        let (dir, project) = project();
        let gh = github(repo("main"));
        let skill = fetch_from("https://github.com/o/r/tree/main/skills/demo", &project, &gh).unwrap();
        install(&project, &skill).unwrap();
        let folder = dir.path().join(".agents/skills/demo");
        assert_eq!(std::fs::read_to_string(folder.join("SKILL.md")).unwrap(), GUIDE);
        assert_eq!(std::fs::read_to_string(folder.join("scripts/check.sh")).unwrap(), "cargo test\n");
        assert!(!folder.join("logo.png").exists());
        assert!(install(&project, &skill).unwrap_err().contains("already has `.agents/skills/demo`"));
        let again = fetch_from("https://github.com/o/r/tree/main/skills/demo", &project, &gh).unwrap_err();
        assert!(again.contains("already has `.agents/skills/demo`"), "{again}");
    }

    #[test]
    fn a_project_with_claude_skills_gets_it_there() {
        let (dir, project) = project();
        std::fs::create_dir_all(dir.path().join(".claude/skills")).unwrap();
        let skill =
            fetch_from("https://github.com/o/r/tree/main/skills/demo", &project, &github(repo("main"))).unwrap();
        assert_eq!(skill.dir, ".claude/skills/demo");
    }

    /// Against the real GitHub: `cargo test -p krampsta-tools real_github -- --ignored`.
    #[test]
    #[ignore = "reaches github.com"]
    fn real_github() {
        let (_dir, project) = project();
        let url = "https://github.com/anthropics/skills/tree/main/skills/pdf";
        let skill = fetch_from(url, &project, &GitHub::default()).unwrap();
        assert_eq!(skill.name, "pdf");
        assert_eq!(skill.files[0].path, "SKILL.md");
        eprintln!("{} files, {} B, skipped {:?}", skill.files.len(), skill.size(), skill.skipped);
    }

    #[test]
    fn a_path_out_of_the_skill_writes_nothing() {
        let (dir, project) = project();
        let skill = FetchedSkill {
            name: "demo".into(),
            description: "d".into(),
            source: String::new(),
            dir: ".agents/skills/demo".into(),
            files: vec![
                SkillFile { path: "SKILL.md".into(), text: GUIDE.into() },
                SkillFile { path: "../../escape.txt".into(), text: "x".into() },
            ],
            skipped: Vec::new(),
        };
        assert!(install(&project, &skill).unwrap_err().contains("can't be a path inside the skill"));
        assert!(!dir.path().join(".agents/skills/demo").exists(), "the half-written folder goes");
        assert!(!dir.path().join("escape.txt").exists());
        let renamed = FetchedSkill { dir: ".agents/skills/../../x".into(), ..skill };
        assert!(install(&project, &renamed).unwrap_err().contains("can't name a skill"));
    }
}
