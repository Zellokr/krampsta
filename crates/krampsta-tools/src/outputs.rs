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
        match args.query.as_deref().filter(|q| !q.trim().is_empty()) {
            Some(query) => search(&lines, query, &mut out),
            None => page(&lines, args.offset.unwrap_or(1), args.limit.unwrap_or(PAGE_LINES), &mut out),
        }
        Ok(out)
    }
}

fn page(lines: &[&str], offset: usize, limit: usize, out: &mut String) {
    let start = offset.max(1) - 1;
    if start >= lines.len() {
        out.push_str(&format!("(it has no line {offset})"));
        return;
    }
    let end = (start + limit.clamp(1, MAX_LINES)).min(lines.len());
    let budget = out.len() + ANSWER_BYTES;
    for (i, line) in lines.iter().enumerate().take(end).skip(start) {
        if out.len() + line.len() > budget {
            out.push_str(&format!("(stopped at line {}: read on with offset {})\n", i + 1, i + 1));
            return;
        }
        out.push_str(&format!("{:>6}: {line}\n", i + 1));
    }
    if end < lines.len() {
        out.push_str(&format!("(more from line {}: read on with offset {})\n", end + 1, end + 1));
    }
}

fn search(lines: &[&str], query: &str, out: &mut String) {
    let wanted = query.to_lowercase();
    let budget = out.len() + ANSWER_BYTES;
    let mut found = 0;
    for (i, line) in lines.iter().enumerate() {
        if !line.to_lowercase().contains(&wanted) {
            continue;
        }
        found += 1;
        if found <= MAX_MATCHES && out.len() + line.len() <= budget {
            out.push_str(&format!("{:>6}: {line}\n", i + 1));
        }
    }
    let shown = out.lines().count().saturating_sub(1);
    match found {
        0 => out.push_str(&format!("(no line holds `{query}`)")),
        n if n > shown => {
            out.push_str(&format!("({n} lines hold it, {shown} shown: narrow the query or read by lines)\n"))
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
