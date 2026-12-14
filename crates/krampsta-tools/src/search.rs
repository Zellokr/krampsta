//! `search`: lines matching a regex (or a literal string) across the project, as ripgrep finds
//! them: a parallel walk that honours `.gitignore`, SIMD-accelerated line matching, binary files
//! skipped at their first NUL byte, and a global cap on matching lines (or paths in paths-only mode).
//!
//! Each file is streamed once by one thread. Context is collected in the same pass, and only
//! files with hits are sorted.
//!
//! A search with more than one page is kept for its session ([`Searches`]): its other pages are
//! read with the cursor the first one gives, without walking the project again.

use std::collections::{HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use grep_regex::RegexMatcherBuilder;
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink, SinkContext, SinkMatch};
use ignore::WalkState;
use ignore::overrides::OverrideBuilder;
use krampsta_agent::CancellationToken;
use krampsta_core::SessionId;
use serde::Deserialize;

use crate::edit::Pending;
use crate::list::walker;
use crate::overlay::{Overlay, VirtualIgnores};
use crate::project::Project;
use crate::read::push_cut;

mod external;
pub use external::External;

/// The most matching lines one call returns: a page. The rest are read with `page`.
pub const MAX_MATCHES: usize = 200;
/// The most matching lines one search collects, for all its pages: past it the search stops, and
/// which ones it found depends on the order the threads ran in.
pub const MAX_FOUND: usize = 5000;
/// A longer matching line is cut.
const MAX_LINE_CHARS: usize = 300;

#[derive(Deserialize)]
pub struct Args {
    /// Needed for a new search; a page read with `cursor` doesn't take one.
    #[serde(default)]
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
    /// The cursor an earlier page gave: another page of that search, without running it again.
    #[serde(default)]
    cursor: Option<u32>,
}

const MAX_CONTEXT: usize = 10;

struct Hits {
    path: String,
    lines: Vec<(u64, bool, String)>,
    /// The file as it was when searched ([`stamp`]), to tell later whether it changed.
    file: PathBuf,
    stamp: u64,
}

/// What a search found, sorted by path, and how: what its pages are cut from.
pub struct Found {
    hits: Vec<Hits>,
    context: usize,
    paths_only: bool,
    /// It didn't stop at [`MAX_FOUND`].
    complete: bool,
}

impl Found {
    fn matches(&self) -> usize {
        self.hits.iter().map(|h| h.lines.iter().filter(|(_, matched, _)| *matched).count()).sum()
    }

    fn bytes(&self) -> usize {
        self.hits.iter().map(|h| h.path.len() + h.lines.iter().map(|(_, _, t)| t.len() + 16).sum::<usize>()).sum()
    }
}

/// The searches kept for their cursors: the newest, in memory, by session.
#[derive(Default)]
pub struct Searches(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    next: u32,
    searches: VecDeque<(u32, SessionId, Arc<Found>)>,
}

/// The most searches kept, and the most text all of them hold: past either, the oldest go.
const KEPT_SEARCHES: usize = 16;
const KEPT_BYTES: usize = 32 * 1024 * 1024;

impl Searches {
    fn keep(&self, session: SessionId, found: Found) -> (u32, Arc<Found>) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.next += 1;
        let cursor = kept.next;
        let found = Arc::new(found);
        kept.searches.push_back((cursor, session, found.clone()));
        let mut bytes: usize = kept.searches.iter().map(|(_, _, f)| f.bytes()).sum();
        while kept.searches.len() > KEPT_SEARCHES || (kept.searches.len() > 1 && bytes > KEPT_BYTES) {
            if let Some((_, _, gone)) = kept.searches.pop_front() {
                bytes -= gone.bytes();
            }
        }
        (cursor, found)
    }

    fn get(&self, session: SessionId, cursor: u32) -> Option<Arc<Found>> {
        let kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.searches.iter().find(|(c, s, _)| *c == cursor && *s == session).map(|(_, _, f)| f.clone())
    }
}

/// A file as it is now: a pending edit's text, or its size and time on disk.
fn stamp(overlay: &Overlay, file: &Path) -> u64 {
    let mut hasher = DefaultHasher::new();
    match overlay.get(file) {
        Some(text) => (0u8, text).hash(&mut hasher),
        None => match std::fs::metadata(file) {
            Ok(m) => (1u8, m.len(), m.modified().ok()).hash(&mut hasher),
            Err(_) => 2u8.hash(&mut hasher),
        },
    }
    hasher.finish()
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

pub fn run(
    project: &Project,
    pending: &Pending,
    searches: &Searches,
    session: SessionId,
    args: Args,
    external: Option<&External>,
    cancel: &CancellationToken,
) -> Result<String, String> {
    if let Some(cursor) = args.cursor {
        let found = searches.get(session, cursor).ok_or_else(|| {
            format!("no search with cursor {cursor} is kept for this session (only the latest are): search again")
        })?;
        let overlay = Overlay::new(project, pending, cancel)?;
        let changed = found.hits.iter().filter(|h| stamp(&overlay, &h.file) != h.stamp).count();
        return page(&found, args.page, Some(cursor), changed);
    }
    if args.pattern.is_empty() {
        return Err("pass a pattern to search for, or the cursor an earlier page gave to read another page".into());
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
    let glob = args.glob.as_deref().filter(|g| !g.trim().is_empty());
    // The program sees only the disk: with a pending edit under `base`, the search stays built in.
    let (found, complete) = match external.filter(|_| base.exists() && overlay.under(&base).next().is_none()) {
        Some(external) => {
            let query = external::Query {
                pattern: &args.pattern,
                base: &base,
                literal: args.literal,
                glob,
                case_sensitive: args.case_sensitive,
                context,
                paths_only: args.paths_only,
            };
            external::search(external, project, &overlay, &query, cancel)?
        }
        None => walk(project, &overlay, &base, &matcher, overrides, context, args.paths_only, cancel)?,
    };
    if cancel.is_cancelled() {
        return Err("stopped".into());
    }
    let mut found = found;
    if found.is_empty() {
        return Ok(format!("No matches for `{}`.", args.pattern));
    }
    found.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    let found = Found { hits: found, context, paths_only: args.paths_only, complete };
    if found.matches() <= MAX_MATCHES {
        return page(&found, args.page, None, 0);
    }
    // More than a page: kept, so the others are read without walking again.
    let (cursor, found) = searches.keep(session, found);
    page(&found, args.page, Some(cursor), 0)
}

/// The built-in search: the files under `base` with matches (not yet sorted), and whether it ran
/// to its end rather than stopping at [`MAX_FOUND`].
#[expect(clippy::too_many_arguments, reason = "one search's settings, passed once")]
fn walk(
    project: &Project,
    overlay: &Overlay,
    base: &Path,
    matcher: &grep_regex::RegexMatcher,
    overrides: ignore::overrides::Override,
    context: usize,
    paths_only: bool,
    cancel: &CancellationToken,
) -> Result<(Vec<Hits>, bool), String> {
    let found = Mutex::new(Vec::<Hits>::new());
    let count = AtomicUsize::new(0);
    let stopped = || cancel.is_cancelled() || count.load(Ordering::Relaxed) >= MAX_FOUND;
    let scan = |searcher: &mut Searcher, path: &Path| {
        // Never inside a file of secrets: what it holds would reach the model (`secrets.rs`).
        if crate::secrets::is_secret(path) {
            return;
        }
        let mut sink = Collect { count: &count, cancel, context, paths_only, last_match: None, lines: Vec::new() };
        let result = match overlay.get(path) {
            Some(content) => searcher.search_reader(matcher, content.as_bytes(), &mut sink),
            None => searcher.search_path(matcher, path, &mut sink),
        };
        // An unreadable file is skipped, as ripgrep does by default.
        if result.is_ok() && sink.last_match.is_some() {
            // Stamped once searched: a change after it shows on a later page.
            let stamp = stamp(overlay, path);
            let hits = Hits { path: project.show(path), lines: sink.lines, file: path.to_owned(), stamp };
            found.lock().unwrap_or_else(PoisonError::into_inner).push(hits);
        }
    };

    let mut walk = walker(base);
    walk.overrides(overrides.clone());
    let mut scanned = HashSet::new();
    let mut ignores = None;
    let mut virtual_searcher = make_searcher(context);
    for (file, _) in overlay.under(base) {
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
                    base,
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
    let complete = count.load(Ordering::Relaxed) < MAX_FOUND;
    Ok((found.into_inner().unwrap_or_else(PoisonError::into_inner), complete))
}

/// Page `number` of `found`: [`MAX_MATCHES`] matches, each with its context, a file's path heading
/// its lines on every page they reach; then where the rest are, and how many files changed since.
fn page(found: &Found, number: Option<usize>, cursor: Option<u32>, changed: usize) -> Result<String, String> {
    use std::fmt::Write as _;
    let total = found.matches();
    let pages = total.div_ceil(MAX_MATCHES).max(1);
    let number = number.unwrap_or(1);
    if number == 0 || number > pages {
        let s = if pages == 1 { "" } else { "s" };
        return Err(format!("there is no page {number}: this search has {pages} page{s}"));
    }
    let (context, mut out) = (found.context, String::new());
    if changed > 0 {
        let _ = writeln!(
            out,
            "({changed} of the {} files with matches changed since this search ran: its pages show them as \
             they were then, and miss files that match only now. Search again to see them as they are.)\n",
            found.hits.len()
        );
    }
    let (first, last) = ((number - 1) * MAX_MATCHES, (number * MAX_MATCHES).min(total));
    let mut seen = 0;
    for hits in &found.hits {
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
        if found.paths_only {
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
    let unit = if found.paths_only { "matching paths" } else { "matching lines" };
    if pages > 1 {
        let _ = write!(out, "\n(Page {number} of {pages}: {unit} {}–{last} of {total}", first + 1);
        if number < pages {
            let _ = write!(out, "; read on with page: {}", number + 1);
            if let Some(cursor) = cursor {
                let _ = write!(out, " and cursor: {cursor}");
            }
        }
        out.push_str(".)");
    }
    if !found.complete {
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
        search_in(p, &Searches::default(), SessionId(1), pattern, f)
    }

    /// A search that keeps what it finds in `searches`, for `session`.
    fn search_in(
        p: &Project,
        searches: &Searches,
        session: SessionId,
        pattern: &str,
        f: impl FnOnce(&mut Args),
    ) -> Result<String, String> {
        let mut args = Args {
            pattern: pattern.into(),
            path: None,
            literal: false,
            glob: None,
            case_sensitive: None,
            context: 0,
            paths_only: false,
            page: None,
            cursor: None,
        };
        f(&mut args);
        run(p, &Pending::default(), searches, session, args, None, &CancellationToken::new())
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
        assert!(out.contains(&format!("of {MAX_FOUND}; read on with page: 2 and cursor: 1.)")), "{out}");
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

    /// The cursor a page says to read on with.
    fn cursor_of(out: &str) -> u32 {
        out.split("cursor: ").nth(1).and_then(|s| s.split('.').next()).unwrap().parse().unwrap()
    }

    #[test]
    fn pages_read_with_the_cursor_cover_every_match_once_without_searching_again() {
        let dir = tempfile::tempdir().unwrap();
        // Many files, for the threads to race over: the pages mustn't depend on it.
        for f in 0..30 {
            std::fs::write(dir.path().join(format!("f{f:02}.txt")), "hit\nmiss\n".repeat(17)).unwrap();
        }
        let p = Project::open(dir.path()).unwrap();
        let searches = Searches::default();
        let first = search_in(&p, &searches, SessionId(1), "hit", |_| {}).unwrap();
        assert!(
            first.ends_with("(Page 1 of 3: matching lines 1–200 of 510; read on with page: 2 and cursor: 1.)"),
            "{first}"
        );
        assert_eq!(first, search(&p, "hit", |_| {}).unwrap(), "the same search, the same page");
        let cursor = cursor_of(&first);
        // Gone from disk: a page read with the cursor comes from what the search found, not a new walk.
        for f in 0..30 {
            std::fs::remove_file(dir.path().join(format!("f{f:02}.txt"))).unwrap();
        }
        let mut all = matches(&first);
        let mut pages = Vec::new();
        for n in 2..=3 {
            let out = search_in(&p, &searches, SessionId(1), "", |a| {
                a.page = Some(n);
                a.cursor = Some(cursor);
            })
            .unwrap();
            all.extend(matches(&out));
            pages.push(out);
        }
        assert_eq!(all.len(), 510);
        let unique: HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), 510, "no match twice");
        assert!(all.windows(2).all(|w| w[0] <= w[1]), "in path order across pages");
        // f11.txt's 17 matches start on page 1 (11 × 17 = 187) and go on to page 2, under its path.
        let second = &pages[0];
        assert!(second.starts_with("(30 of the 30 files with matches changed since this search ran"), "{second}");
        assert!(second.contains("\n\nf11.txt\n"), "{second}");
        assert!(second.ends_with("matching lines 201–400 of 510; read on with page: 3 and cursor: 1.)"), "{second}");
        assert!(pages[1].ends_with("(Page 3 of 3: matching lines 401–510 of 510.)"), "{}", pages[1]);

        let past = search_in(&p, &searches, SessionId(1), "", |a| {
            a.page = Some(4);
            a.cursor = Some(cursor);
        });
        assert!(past.unwrap_err().contains("3 pages"));
        let other = search_in(&p, &searches, SessionId(2), "", |a| a.cursor = Some(cursor)).unwrap_err();
        assert!(other.starts_with("no search with cursor 1 is kept for this session"), "{other}");
    }

    #[test]
    fn a_page_read_with_the_cursor_needs_no_pattern() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hit\n".repeat(MAX_MATCHES + 1)).unwrap();
        let p = Project::open(dir.path()).unwrap();
        let searches = Searches::default();
        let first = search_in(&p, &searches, SessionId(1), "hit", |_| {}).unwrap();
        let read = |json: &str| {
            let args: Args = serde_json::from_str(json).unwrap();
            run(&p, &Pending::default(), &searches, SessionId(1), args, None, &CancellationToken::new())
        };
        let second = read(&format!(r#"{{"cursor": {}, "page": 2}}"#, cursor_of(&first))).unwrap();
        assert!(second.ends_with("(Page 2 of 2: matching lines 201–201 of 201.)"), "{second}");
        let neither = read("{}").unwrap_err();
        assert!(neither.starts_with("pass a pattern to search for, or the cursor"), "{neither}");
    }

    #[test]
    fn a_page_says_when_a_file_changed_and_keeps_context_across_its_edges() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "before\nhit\nafter\n".repeat(MAX_MATCHES + 1)).unwrap();
        std::fs::write(dir.path().join("b.txt"), "hit\n").unwrap();
        let p = Project::open(dir.path()).unwrap();
        let searches = Searches::default();
        let first = search_in(&p, &searches, SessionId(1), "hit", |a| a.context = 1).unwrap();
        let page_two = |a: &mut Args| {
            a.page = Some(2);
            a.cursor = Some(cursor_of(&first));
        };
        let same = search_in(&p, &searches, SessionId(1), "", page_two).unwrap();
        assert!(!same.contains("changed since"), "{same}");
        // The page's first match (the 201st) keeps the line before it.
        assert!(
            same.starts_with(&format!("a.txt\n{:>6}- before\n{:>6}: hit\n", 3 * MAX_MATCHES + 1, 3 * MAX_MATCHES + 2)),
            "{same}"
        );
        assert!(same.contains("b.txt\n     1: hit"));
        assert!(same.ends_with("(Page 2 of 2: matching lines 201–202 of 202.)"), "{same}");

        std::fs::write(dir.path().join("b.txt"), "hit\nhit again\n").unwrap();
        let changed = search_in(&p, &searches, SessionId(1), "", page_two).unwrap();
        assert!(changed.starts_with("(1 of the 2 files with matches changed since this search ran"), "{changed}");
        assert!(changed.contains("b.txt\n     1: hit\n") && !changed.contains("hit again"), "as it was: {changed}");
    }

    #[test]
    fn only_the_newest_searches_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "hit\n".repeat(MAX_MATCHES + 1)).unwrap();
        let p = Project::open(dir.path()).unwrap();
        let searches = Searches::default();
        let mut cursors = Vec::new();
        for _ in 0..=KEPT_SEARCHES {
            cursors.push(cursor_of(&search_in(&p, &searches, SessionId(1), "hit", |_| {}).unwrap()));
        }
        let read = |cursor| search_in(&p, &searches, SessionId(1), "", |a| a.cursor = Some(cursor));
        assert!(read(cursors[0]).unwrap_err().contains("search again"), "the oldest went");
        assert!(read(cursors[KEPT_SEARCHES]).is_ok());
        // A search with a single page isn't kept: it has no cursor.
        let one = search_in(&p, &searches, SessionId(1), "hit", |a| a.glob = Some("*.none".into())).unwrap();
        assert!(!one.contains("cursor"), "{one}");
    }
}
