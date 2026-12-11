//! `search`: lines matching a regex (or a literal string) across the project, as ripgrep finds
//! them: a parallel walk that honours `.gitignore`, SIMD-accelerated line matching, binary files
//! skipped at their first NUL byte, and a global cap on matching lines (or paths in paths-only mode).
//!
//! Each file is streamed once by one thread. Context is collected in the same pass, and only
//! files with hits are sorted.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use grep_regex::RegexMatcherBuilder;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch};
use ignore::WalkState;
use ignore::overrides::OverrideBuilder;
use krampsta_agent::CancellationToken;
use serde::Deserialize;

use crate::edit::Pending;
use crate::list::walker;
use crate::overlay::{Overlay, VirtualIgnores};
use crate::project::Project;
use crate::read::push_cut;

/// The most matching lines one call returns: a page. The rest are read with `page`.
pub const MAX_MATCHES: usize = 200;
/// The most matching lines one search collects, for all its pages: past it the search stops, and
/// which ones it found depends on the order the threads ran in.
pub const MAX_FOUND: usize = 5000;
/// A longer matching line is cut.
const MAX_LINE_CHARS: usize = 300;

#[derive(Deserialize)]
pub struct Args {
    pattern: String,
    /// The folder (or file) to search; the whole project by default.
    #[serde(default)]
    path: Option<String>,
    /// Match `pattern` as plain text, not a regex.
    #[serde(default)]
    literal: bool,
    /// Only files whose path matches this glob (`*.rs`, `src/**/*.ts`).
    #[serde(default)]
    glob: Option<String>,
    /// Case: `true` exact, `false` ignored; by default ignored unless the pattern has a capital.
    #[serde(default)]
    case_sensitive: Option<bool>,
    #[serde(default)]
    context: usize,
    #[serde(default)]
    paths_only: bool,
    /// Which page of [`MAX_MATCHES`] matches, from 1.
    #[serde(default)]
    page: Option<usize>,
    /// The snapshot an earlier page gave: a different one now means the files changed.
    #[serde(default)]
    snapshot: Option<String>,
}

const MAX_CONTEXT: usize = 10;

struct Hits {
    path: String,
    lines: Vec<(u64, bool, String)>,
}

struct Collect<'a> {
    count: &'a AtomicUsize,
    cancel: &'a CancellationToken,
    context: usize,
    paths_only: bool,
    last_match: Option<u64>,
    lines: Vec<(u64, bool, String)>,
}

impl Collect<'_> {
    fn push(&mut self, number: u64, matched: bool, bytes: &[u8]) {
        let mut text = String::new();
        if !self.paths_only {
            let line = String::from_utf8_lossy(bytes);
            push_cut(&mut text, line.trim_end_matches(['\n', '\r']), MAX_LINE_CHARS);
        }
        self.lines.push((number, matched, text));
    }

    fn within_tail(&self, number: u64) -> bool {
        self.last_match.is_some_and(|last| number - last <= self.context as u64)
    }
}

impl Sink for Collect<'_> {
    type Error = std::io::Error;

    fn matched(&mut self, _: &Searcher, mat: &SinkMatch<'_>) -> std::io::Result<bool> {
        if self.cancel.is_cancelled() {
            return Ok(false);
        }
        let number = mat.line_number().ok_or_else(|| std::io::Error::other("search line numbers are disabled"))?;
        if self.count.fetch_add(1, Ordering::Relaxed) >= MAX_FOUND {
            if self.within_tail(number) {
                self.push(number, false, mat.bytes());
                return Ok(true);
            }
            return Ok(false);
        }
        self.last_match = Some(number);
        self.push(number, true, mat.bytes());
        Ok(!self.paths_only)
    }

    fn context(&mut self, _: &Searcher, ctx: &SinkContext<'_>) -> std::io::Result<bool> {
        let number = ctx.line_number().ok_or_else(|| std::io::Error::other("search line numbers are disabled"))?;
        if self.cancel.is_cancelled() {
            return Ok(false);
        }
        if self.count.load(Ordering::Relaxed) >= MAX_FOUND && !self.within_tail(number) {
            return Ok(false);
        }
        self.push(number, false, ctx.bytes());
        Ok(true)
    }
}

pub fn run(project: &Project, pending: &Pending, args: Args, cancel: &CancellationToken) -> Result<String, String> {
    if args.pattern.is_empty() {
        return Err("the pattern is empty".into());
    }
    if args.context > MAX_CONTEXT {
        return Err(format!("context must be between 0 and {MAX_CONTEXT}"));
    }
    let context = if args.paths_only { 0 } else { args.context };
    let overlay = Overlay::new(project, pending, cancel)?;
    let base = overlay.resolve(project, args.path.as_deref().unwrap_or("."))?;
    let matcher = RegexMatcherBuilder::new()
        .fixed_strings(args.literal)
        .case_smart(args.case_sensitive.is_none())
        .case_insensitive(args.case_sensitive == Some(false))
        .line_terminator(Some(b'\n'))
        .build(&args.pattern)
        .map_err(|e| format!("the pattern is not a valid regex ({e}); pass literal: true to search plain text"))?;

    let mut overrides = OverrideBuilder::new(&base);
    if let Some(glob) = args.glob.as_deref().filter(|g| !g.trim().is_empty()) {
        overrides.add(glob).map_err(|e| format!("the glob `{glob}` is not valid: {e}"))?;
    }
    let overrides = overrides.build().map_err(|e| format!("the glob is not valid: {e}"))?;
    let found = Mutex::new(Vec::<Hits>::new());
    let count = AtomicUsize::new(0);
    let stopped = || cancel.is_cancelled() || count.load(Ordering::Relaxed) >= MAX_FOUND;
    let scan = |searcher: &mut Searcher, path: &Path| {
        // Never inside a file of secrets: what it holds would reach the model (`secrets.rs`).
        if crate::secrets::is_secret(path) {
            return;
        }
        let mut sink = Collect {
            count: &count,
            cancel,
            context,
            paths_only: args.paths_only,
            last_match: None,
            lines: Vec::new(),
        };
        let result = match overlay.get(path) {
            Some(content) => searcher.search_reader(&matcher, content.as_bytes(), &mut sink),
            None => searcher.search_path(&matcher, path, &mut sink),
        };
        // An unreadable file is skipped, as ripgrep does by default.
        if result.is_ok() && sink.last_match.is_some() {
            let hits = Hits { path: project.show(path), lines: sink.lines };
            found.lock().unwrap_or_else(PoisonError::into_inner).push(hits);
        }
    };

    let mut walk = walker(&base);
    walk.overrides(overrides.clone());
    let mut scanned = HashSet::new();
    let mut ignores = None;
    let mut virtual_searcher = make_searcher(context);
    for (file, _) in overlay.under(&base) {
        if stopped() {
            break;
        }
        if file.exists() {
            continue;
        }
        if file != base {
            let matched = overrides.matched(file, false);
            if matched.is_ignore()
                || ignores.get_or_insert_with(|| VirtualIgnores::new(project.root())).skips(
                    file,
                    &base,
                    false,
                    matched.is_whitelist(),
                )
            {
                continue;
            }
        }
        scan(&mut virtual_searcher, file);
        scanned.insert(file);
    }
    if base.exists() && !stopped() {
        walk.build_parallel().run(|| {
            let mut searcher = make_searcher(context);
            let scanned = &scanned;
            Box::new(move |entry| {
                if stopped() {
                    return WalkState::Quit;
                }
                if let Ok(entry) = entry
                    && entry.file_type().is_some_and(|t| t.is_file())
                    && !scanned.contains(entry.path())
                {
                    scan(&mut searcher, entry.path());
                }
                WalkState::Continue
            })
        });
    }
    if cancel.is_cancelled() {
        return Err("stopped".into());
    }

    let mut found = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    if found.is_empty() {
        return Ok(format!("No matches for `{}`.", args.pattern));
    }
    found.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    let complete = count.load(Ordering::Relaxed) < MAX_FOUND;
    page(&found, &args, context, complete)
}

/// What the files' matches were when a search ran: the same search over the same files gives
/// the same snapshot, so a different one on a later page means they changed.
fn snapshot(found: &[Hits]) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    for hits in found {
        hits.path.hash(&mut hasher);
        hits.lines.hash(&mut hasher);
    }
    format!("{:016x}", hasher.finish())
}

/// The page `args.page` asks for of `found` (sorted by path): [`MAX_MATCHES`] matches, each with
/// its context, a file's path heading its lines on every page they reach; then where the rest are.
fn page(found: &[Hits], args: &Args, context: usize, complete: bool) -> Result<String, String> {
    use std::fmt::Write as _;
    let total: usize = found.iter().map(|h| h.lines.iter().filter(|(_, matched, _)| *matched).count()).sum();
    let pages = total.div_ceil(MAX_MATCHES).max(1);
    let number = args.page.unwrap_or(1);
    if number == 0 || number > pages {
        let s = if pages == 1 { "" } else { "s" };
        return Err(format!("there is no page {number}: this search has {pages} page{s}"));
    }
    let now = snapshot(found);
    let mut out = String::new();
    if let Some(then) = args.snapshot.as_deref().map(str::trim).filter(|t| !t.is_empty() && *t != now) {
        let _ = writeln!(
            out,
            "(The files changed since the page that gave snapshot {then}: matches may have moved between \
             pages. This page is from the files as they are now, snapshot {now}.)\n"
        );
    }
    let (first, last) = ((number - 1) * MAX_MATCHES, (number * MAX_MATCHES).min(total));
    let mut seen = 0;
    for hits in found {
        // This file's matches on the page, by line number.
        let mut on_page = Vec::new();
        for (line, matched, _) in &hits.lines {
            if *matched {
                if (first..last).contains(&seen) {
                    on_page.push(*line);
                }
                seen += 1;
            }
        }
        if on_page.is_empty() {
            continue;
        }
        out.push_str(&hits.path);
        out.push('\n');
        if args.paths_only {
            continue;
        }
        let near = |line: u64| on_page.iter().any(|m| m.abs_diff(line) <= context as u64);
        let mut previous = None;
        for (line, matched, text) in hits.lines.iter().filter(|(line, _, _)| near(*line)) {
            if context > 0 && previous.is_some_and(|n: u64| n + 1 < *line) {
                out.push_str("--\n");
            }
            let marker = if *matched { ':' } else { '-' };
            let _ = writeln!(out, "{line:>6}{marker} {text}");
            previous = Some(*line);
        }
    }
    let unit = if args.paths_only { "matching paths" } else { "matching lines" };
    if pages > 1 {
        let _ = write!(out, "\n(Page {number} of {pages}: {unit} {}–{last} of {total}", first + 1);
        if number < pages {
            let _ = write!(out, "; read on with page: {} and snapshot: \"{now}\"", number + 1);
        } else {
            let _ = write!(out, "; snapshot: \"{now}\"");
        }
        out.push_str(".)");
    }
    if !complete {
        let _ = write!(
            out,
            "\n(Stopped at {MAX_FOUND} {unit}: there are more, and which ones were found can change from \
             one search to the next; narrow the pattern, path or glob.)"
        );
    }
    Ok(out)
}

fn make_searcher(context: usize) -> Searcher {
    SearcherBuilder::new()
        .binary_detection(BinaryDetection::quit(0))
        .line_number(true)
        .before_context(context)
        .after_context(context)
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join("src/a.rs"), "fn main() {\n    run(1 + 2);\n}\n").unwrap();
        std::fs::write(root.join("src/b.ts"), "export function Run() {}\n").unwrap();
        std::fs::write(root.join("target/gen.rs"), "fn run() {}\n").unwrap();
        std::fs::write(root.join("blob.bin"), b"run\0\0\0").unwrap();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        let p = Project::open(root).unwrap();
        (dir, p)
    }

    fn search(p: &Project, pattern: &str, f: impl FnOnce(&mut Args)) -> Result<String, String> {
        let mut args = Args {
            pattern: pattern.into(),
            path: None,
            literal: false,
            glob: None,
            case_sensitive: None,
            context: 0,
            paths_only: false,
            page: None,
            snapshot: None,
        };
        f(&mut args);
        run(p, &Pending::default(), args, &CancellationToken::new())
    }

    #[test]
    fn matches_group_by_file_in_path_order_skipping_ignored_and_binary_files() {
        let (_d, p) = project();
        assert_eq!(
            search(&p, r"\brun\b", |_| {}).unwrap(),
            "src/a.rs\n     2:     run(1 + 2);\nsrc/b.ts\n     1: export function Run() {}\n"
        );
        assert_eq!(search(&p, "Run", |_| {}).unwrap(), "src/b.ts\n     1: export function Run() {}\n", "smart case");
        let exact = search(&p, "run", |a| a.case_sensitive = Some(true)).unwrap();
        assert!(exact.starts_with("src/a.rs") && !exact.contains("b.ts"), "{exact}");
    }

    #[test]
    fn literal_text_globs_and_bad_patterns() {
        let (_d, p) = project();
        assert_eq!(search(&p, "1 + 2", |a| a.literal = true).unwrap(), "src/a.rs\n     2:     run(1 + 2);\n");
        assert_eq!(search(&p, "function", |a| a.glob = Some("*.rs".into())).unwrap(), "No matches for `function`.");
        assert!(search(&p, "run(", |_| {}).unwrap_err().contains("literal: true"));
        assert!(search(&p, "", |_| {}).is_err());
    }

    #[test]
    fn overlapping_context_is_printed_once_and_disjoint_groups_are_separated() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "before\nhit\nbetween\nhit\nafter\nskipped\nbefore\nhit\nafter\n")
            .unwrap();
        let p = Project::open(dir.path()).unwrap();
        let out = search(&p, "hit", |a| a.context = 1).unwrap();
        assert_eq!(
            out,
            concat!(
                "a.txt\n     1- before\n     2: hit\n     3- between\n     4: hit\n     5- after\n",
                "--\n     7- before\n     8: hit\n     9- after\n",
            )
        );
    }

    #[test]
    fn the_cap_stops_the_search() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("many.txt"), "hit\n".repeat(MAX_FOUND * 2)).unwrap();
        let p = Project::open(dir.path()).unwrap();
        let out = search(&p, "hit", |_| {}).unwrap();
        assert_eq!(out.lines().filter(|l| l.ends_with(": hit")).count(), MAX_MATCHES);
        assert!(out.contains(&format!("of {MAX_FOUND}; read on with page: 2")), "{out}");
        assert!(out.ends_with("narrow the pattern, path or glob.)"));
    }

    /// A page's matches, as (path, line).
    fn matches(out: &str) -> Vec<(String, u64)> {
        let mut path = "";
        let mut found = Vec::new();
        for line in out.lines() {
            if let Some((number, _)) = line.strip_prefix(' ').and_then(|l| l.trim_start().split_once(": ")) {
                found.push((path.to_owned(), number.trim().parse().unwrap()));
            } else if !line.starts_with(' ') && !line.starts_with('(') && !line.is_empty() && line != "--" {
                path = line;
            }
        }
        found
    }

    fn snapshot_of(out: &str) -> String {
        out.split("snapshot: \"").nth(1).and_then(|s| s.split('"').next()).unwrap().to_owned()
    }

    #[test]
    fn pages_are_stable_cover_every_match_once_and_repeat_the_path() {
        let dir = tempfile::tempdir().unwrap();
        // Many files, for the threads to race over: the pages mustn't depend on it.
        for f in 0..30 {
            std::fs::write(dir.path().join(format!("f{f:02}.txt")), "hit\nmiss\n".repeat(17)).unwrap();
        }
        let p = Project::open(dir.path()).unwrap();
        let first = search(&p, "hit", |_| {}).unwrap();
        assert!(first.contains("(Page 1 of 3: matching lines 1–200 of 510; read on with page: 2"), "{first}");
        assert_eq!(first, search(&p, "hit", |_| {}).unwrap(), "the same search, the same page");
        let token = snapshot_of(&first);
        let mut all = matches(&first);
        for n in 2..=3 {
            let out = search(&p, "hit", |a| {
                a.page = Some(n);
                a.snapshot = Some(token.clone());
            })
            .unwrap();
            assert!(!out.contains("files changed"), "{out}");
            all.extend(matches(&out));
        }
        assert_eq!(all.len(), 510);
        let unique: HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), 510, "no match twice");
        assert!(all.windows(2).all(|w| w[0] <= w[1]), "in path order across pages");
        // f11.txt's 17 matches start on page 1 (11 × 17 = 187) and go on to page 2, under its path.
        let second = search(&p, "hit", |a| a.page = Some(2)).unwrap();
        assert!(second.starts_with("f11.txt\n"), "{second}");
        assert!(search(&p, "hit", |a| a.page = Some(4)).unwrap_err().contains("3 pages"));
    }

    #[test]
    fn a_page_says_when_the_files_changed_and_keeps_context_across_its_edges() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "before\nhit\nafter\n".repeat(MAX_MATCHES + 1)).unwrap();
        let p = Project::open(dir.path()).unwrap();
        let first = search(&p, "hit", |a| a.context = 1).unwrap();
        let token = snapshot_of(&first);
        std::fs::write(dir.path().join("b.txt"), "hit\n").unwrap();
        let second = search(&p, "hit", |a| {
            a.context = 1;
            a.page = Some(2);
            a.snapshot = Some(token.clone());
        })
        .unwrap();
        assert!(
            second.starts_with(&format!("(The files changed since the page that gave snapshot {token}")),
            "{second}"
        );
        // The page's first match (the 201st) keeps the line before it.
        assert!(
            second.contains(&format!("a.txt\n{:>6}- before\n{:>6}: hit\n", 3 * MAX_MATCHES + 1, 3 * MAX_MATCHES + 2)),
            "{second}"
        );
        assert!(second.contains("b.txt\n     1: hit"));
        assert!(second.contains("(Page 2 of 2: matching lines 201–202 of 202; snapshot: "));
    }
}
