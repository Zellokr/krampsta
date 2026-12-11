//! `command_output`: the whole output of a command whose middle the model's copy left out, kept in
//! memory so the agent can read it by lines or search it without running the command again.
//!
//! Only the session that ran the command reads it back. Nothing goes to disk: what a command
//! prints can hold secrets. Each output is capped, and the oldest ones go first once all of them
//! together pass a cap; closing the project drops them.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use krampsta_core::SessionId;
use serde::Deserialize;

pub const TOOL: &str = "command_output";
/// The most of one command's output kept, in bytes: the start of it, if it printed more.
pub(crate) const KEEP_BYTES: usize = 4 * 1024 * 1024;
/// The most kept for all commands together: the oldest outputs go first.
const KEEP_TOTAL: usize = 16 * 1024 * 1024;
/// Lines a read gives without a limit, and the most it gives.
const PAGE_LINES: usize = 200;
const MAX_LINES: usize = 1000;
/// The most text a read or search answers with, in bytes.
const ANSWER_BYTES: usize = 32 * 1024;
/// The most matching lines a search lists.
const MAX_MATCHES: usize = 200;

#[derive(Deserialize)]
pub struct Args {
    pub id: u32,
    /// The first line to read, from 1.
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
    /// Lines that hold this text (any case), in place of a range.
    #[serde(default)]
    query: Option<String>,
}

struct Kept {
    id: u32,
    session: SessionId,
    command: String,
    text: Arc<str>,
    /// It printed more than [`KEEP_BYTES`]: only the start is here.
    cut: bool,
}

#[derive(Default)]
struct Inner {
    next: u32,
    kept: VecDeque<Kept>,
    bytes: usize,
}

/// The outputs kept, for every session of a project.
#[derive(Default)]
pub struct Outputs {
    inner: Mutex<Inner>,
}

impl Outputs {
    /// Keeps `text`, the whole output of `command` run by `session`; returns its id.
    pub fn keep(&self, session: SessionId, command: &str, text: String, cut: bool) -> u32 {
        let mut inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.next += 1;
        let id = inner.next;
        inner.bytes += text.len();
        inner.kept.push_back(Kept { id, session, command: command.to_owned(), text: text.into(), cut });
        while inner.bytes > KEEP_TOTAL && inner.kept.len() > 1 {
            if let Some(old) = inner.kept.pop_front() {
                inner.bytes -= old.text.len();
            }
        }
        id
    }

    /// Reads output `args.id` of `session`: a range of its lines, or the lines that hold a text.
    pub fn read(&self, session: SessionId, args: &Args) -> Result<String, String> {
        let (command, text, cut) = {
            let inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let kept = inner.kept.iter().find(|k| k.id == args.id && k.session == session).ok_or_else(|| {
                format!(
                    "no kept output {} in this session: only an output that was left out is kept, for a \
                     while, and only for the session that ran the command",
                    args.id
                )
            })?;
            (kept.command.clone(), kept.text.clone(), kept.cut)
        };
        let lines: Vec<&str> = text.lines().collect();
        let mut out = format!("Output {} of `{command}`, {} lines", args.id, lines.len());
        if cut {
            out.push_str(&format!(" (only its first {} MB were kept)", KEEP_BYTES / (1024 * 1024)));
        }
        out.push_str(":\n");
        answer(&lines, 1, args, &mut out);
        Ok(out)
    }

    /// A new id, from the same count as the kept outputs (a background command's).
    pub(crate) fn next_id(&self) -> u32 {
        let mut inner = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.next += 1;
        inner.next
    }
}

/// Answers `args` from `lines`, the first of which is line number `first` (a command still
/// running drops its oldest lines, but the others keep their numbers).
pub(crate) fn answer(lines: &[&str], first: usize, args: &Args, out: &mut String) {
    let offset = args.offset.unwrap_or(first).max(1);
    if offset < first {
        out.push_str(&format!("(lines before {first} are no longer kept: from line {first})\n"));
    }
    let offset = offset.max(first);
    match args.query.as_deref().filter(|q| !q.trim().is_empty()) {
        Some(query) => search(lines, first, query, offset, args.limit.unwrap_or(MAX_MATCHES), out),
        None => page(lines, first, offset, args.limit.unwrap_or(PAGE_LINES), out),
    }
}

fn page(lines: &[&str], first: usize, offset: usize, limit: usize, out: &mut String) {
    let start = offset - first;
    if start >= lines.len() {
        out.push_str(&format!("(it has no line {offset})"));
        return;
    }
    let end = (start + limit.clamp(1, MAX_LINES)).min(lines.len());
    let budget = out.len() + ANSWER_BYTES;
    for (i, line) in lines.iter().enumerate().take(end).skip(start) {
        let number = i + first;
        if out.len() + line.len() > budget {
            out.push_str(&format!("(stopped at line {number}: read on with offset {number})\n"));
            return;
        }
        out.push_str(&format!("{number:>6}: {line}\n"));
    }
    if end < lines.len() {
        let next = end + first;
        out.push_str(&format!("(more from line {next}: read on with offset {next})\n"));
    }
}

/// The lines holding `query` (any case) from line `offset`, at most `limit` of them, and where the
/// next ones start: the same query with that offset reads on, with no line twice or skipped.
fn search(lines: &[&str], first: usize, query: &str, offset: usize, limit: usize, out: &mut String) {
    let wanted = query.to_lowercase();
    let holds = |line: &str| line.to_lowercase().contains(&wanted);
    let start = offset - first;
    if start >= lines.len() {
        out.push_str(&format!("(it has no line {offset})"));
        return;
    }
    let total = lines.iter().filter(|line| holds(line)).count();
    // From the offset on: what is left to read, whichever batch this is.
    let from_here = lines.iter().skip(start).filter(|line| holds(line)).count();
    let limit = limit.clamp(1, MAX_MATCHES);
    let budget = out.len() + ANSWER_BYTES;
    let (mut shown, mut next) = (0, None);
    for (i, line) in lines.iter().enumerate().skip(start).filter(|(_, line)| holds(line)) {
        if shown == limit || (shown > 0 && out.len() + line.len() > budget) {
            next = Some(i + first);
            break;
        }
        // A line longer than the whole answer still shows (its start), so reading on moves forward.
        let room = budget.saturating_sub(out.len()).max(80);
        let mut cut = String::new();
        crate::read::push_cut(&mut cut, line, room);
        out.push_str(&format!("{:>6}: {cut}\n", i + first));
        shown += 1;
    }
    let before = if start > 0 { format!(" from line {offset}") } else { String::new() };
    let here = if start > 0 { format!(", {from_here} from line {offset}") } else { String::new() };
    match (total, shown, next) {
        (0, _, _) => out.push_str(&format!("(no line holds `{query}`)")),
        (_, 0, _) => out.push_str(&format!("(no line holds `{query}`{before}; {total} before it)")),
        (_, _, Some(next)) => out.push_str(&format!(
            "({total} lines hold it in all{here}; {shown} shown, {} left. Read on with this query and offset {next})\n",
            from_here - shown
        )),
        (_, _, None) if shown < total => {
            out.push_str(&format!("({total} lines hold it in all{here}; {shown} shown, none after these)\n"))
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(id: u32, offset: Option<usize>, limit: Option<usize>, query: Option<&str>) -> Args {
        Args { id, offset, limit, query: query.map(Into::into) }
    }

    /// The line numbers a search listed, and the offset it says to read on from.
    fn listed(answer: &str) -> (Vec<usize>, Option<usize>) {
        let numbers = answer.lines().filter_map(|l| l.split_once(": ")?.0.trim().parse().ok()).collect();
        let next = answer.split("offset ").nth(1).and_then(|s| s.trim_end_matches([')', '\n']).parse().ok());
        (numbers, next)
    }

    #[test]
    fn a_search_gives_at_most_its_limit_and_reads_on_from_where_it_says() {
        let outputs = Outputs::default();
        // Every seventh line is kept: 19 of 138.
        let text: String =
            (1..=138).map(|n| format!("{} line {n}\n", if n % 7 == 0 { "kept" } else { "other" })).collect();
        let id = outputs.keep(SessionId(1), "cargo test", text, false);
        let search =
            |offset: Option<usize>| outputs.read(SessionId(1), &args(id, offset, Some(6), Some("kept"))).unwrap();

        let first = search(None);
        assert!(
            first.contains("(19 lines hold it in all; 6 shown, 13 left. Read on with this query and offset 49)"),
            "{first}"
        );
        // From line 49: 49, 56, … 133 hold it (13); six shown, seven left.
        let middle = search(Some(49));
        assert!(
            middle.contains(
                "(19 lines hold it in all, 13 from line 49; 6 shown, 7 left. Read on with this query and offset 91)"
            ),
            "{middle}"
        );
        let (mut seen, mut next) = listed(&first);
        assert_eq!(seen, [7, 14, 21, 28, 35, 42], "six, as asked");
        while let Some(offset) = next {
            let answer = search(Some(offset));
            let (more, after) = listed(&answer);
            assert!(more.len() <= 6, "{answer}");
            seen.extend(more);
            next = after;
            if next.is_none() {
                assert!(
                    answer.contains("   133: kept line 133")
                        && answer.ends_with("(19 lines hold it in all, 1 from line 133; 1 shown, none after these)\n"),
                    "{answer}"
                );
            }
        }
        assert_eq!(seen, (1..=19).map(|n| n * 7).collect::<Vec<_>>(), "every one once, in order");

        let past = outputs.read(SessionId(1), &args(id, Some(139), None, Some("kept"))).unwrap();
        assert!(past.ends_with("(it has no line 139)"), "{past}");
        let none_after = outputs.read(SessionId(1), &args(id, Some(136), None, Some("kept"))).unwrap();
        assert!(none_after.ends_with("(no line holds `kept` from line 136; 19 before it)"), "{none_after}");
    }

    #[test]
    fn a_kept_output_reads_by_lines_and_searches_only_from_its_own_session() {
        let outputs = Outputs::default();
        let text: String = (1..=500).map(|n| format!("test case_{n} ... ok\n")).collect();
        let id = outputs.keep(SessionId(1), "cargo test", text, false);

        let first = outputs.read(SessionId(1), &args(id, None, None, None)).unwrap();
        assert!(first.starts_with("Output 1 of `cargo test`, 500 lines:"), "{first}");
        assert!(first.contains("     1: test case_1 ... ok") && first.contains("   200: test case_200"));
        assert!(first.contains("read on with offset 201"));

        let page = outputs.read(SessionId(1), &args(id, Some(498), Some(10), None)).unwrap();
        assert!(page.contains("   500: test case_500") && !page.contains("read on"), "{page}");

        let found = outputs.read(SessionId(1), &args(id, None, None, Some("CASE_42 "))).unwrap();
        assert!(found.contains("    42: test case_42 ... ok") && found.lines().count() == 2, "{found}");

        let other = outputs.read(SessionId(2), &args(id, None, None, None)).unwrap_err();
        assert!(other.contains("only for the session that ran the command"), "{other}");
    }

    #[test]
    fn the_oldest_outputs_go_when_all_of_them_pass_the_cap() {
        let outputs = Outputs::default();
        let big = "x".repeat(KEEP_BYTES);
        let ids: Vec<u32> = (0..5).map(|_| outputs.keep(SessionId(1), "noisy", big.clone(), true)).collect();
        assert!(outputs.read(SessionId(1), &args(ids[0], None, None, None)).is_err(), "the first went");
        let last = outputs.read(SessionId(1), &args(ids[4], None, Some(1), None)).unwrap();
        assert!(last.contains("only its first 4 MB were kept"));
    }
}

#[cfg(test)]
mod through_the_workspace {
    use krampsta_agent::{Approval, Call, CancellationToken, Toolbox};
    use krampsta_core::SessionId;

    use crate::Workspace;

    #[test]
    fn a_long_output_names_its_id_and_its_middle_reads_back_in_its_session_only() {
        let (dir, config) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let tools = Workspace::open_with(dir.path(), Some(config.path().to_owned())).unwrap();
        let cancel = CancellationToken::new();
        let call = |session| Call { session, cancel: &cancel, approval: &Approval::Once, output: &|_| {} };
        let print = if cfg!(windows) { "1..20000 | ForEach-Object { \"line $_\" }" } else { "seq -f 'line %g' 20000" };
        let args = serde_json::json!({ "command": print }).to_string();
        let text = tools.run("run_command", &args, &call(SessionId(1))).unwrap().text;
        assert!(
            text.contains("bytes of output left out: `command_output` with id 1 reads or searches them"),
            "{}",
            &text[..200]
        );
        assert!(!text.contains("line 10000\n"), "the middle isn't in the model's copy");

        let found =
            tools.run("command_output", r#"{"id": 1, "query": "line 10000"}"#, &call(SessionId(1))).unwrap().text;
        assert!(found.contains(": line 10000"), "{found}");
        let page =
            tools.run("command_output", r#"{"id": 1, "offset": 12000, "limit": 2}"#, &call(SessionId(1))).unwrap().text;
        assert!(page.contains(" 12000: line 12000") && page.contains(" 12001: line 12001"), "{page}");
        assert!(tools.run("command_output", r#"{"id": 1}"#, &call(SessionId(2))).is_err(), "another session's");
    }
}
