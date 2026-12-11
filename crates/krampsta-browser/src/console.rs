//! `browser_console`: what the page said on its own, read from its DevTools events: console
//! messages (`Runtime.consoleAPICalled`), uncaught exceptions (`Runtime.exceptionThrown`), the
//! browser's own warnings and errors (`Log.entryAdded`) and failed requests (`Network`: an HTTP
//! error status, or a load that failed). Each entry gets a number; the model reads from one on,
//! by pages, so it can ask only for what came after its last read.
//!
//! Only the newest [`MAX_ENTRIES`] are kept, each cut at [`MAX_ENTRY`], and an answer stops at
//! [`MAX_OUTPUT`]. A new browser starts a new log; a new page adds a line that says where it went.

use std::collections::{HashMap, VecDeque};

use serde::Deserialize;
use serde_json::Value;

pub const TOOL: &str = "browser_console";
/// Entries kept: the oldest go first.
const MAX_ENTRIES: usize = 500;
/// The most of one entry's text kept, in bytes.
const MAX_ENTRY: usize = 2 * 1024;
/// The most text an answer gives, in bytes.
const MAX_OUTPUT: usize = 16 * 1024;
/// Requests in flight whose address is remembered, to name one that fails.
const MAX_REQUESTS: usize = 2000;

/// What kind of entry: how loud it is, and where it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Log,
    Info,
    Debug,
    Warning,
    Error,
    Exception,
    Request,
    /// The page went to another address.
    Navigated,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Log => "log",
            Kind::Info => "info",
            Kind::Debug => "debug",
            Kind::Warning => "warning",
            Kind::Error => "error",
            Kind::Exception => "exception",
            Kind::Request => "request failed",
            Kind::Navigated => "page",
        }
    }

    fn is_error(self) -> bool {
        matches!(self, Kind::Error | Kind::Exception | Kind::Request)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    number: u64,
    kind: Kind,
    text: String,
    /// Where in the page's code: `url:line`.
    place: Option<String>,
}

/// The page's log while the browser runs.
#[derive(Debug, Default)]
pub struct Console {
    entries: VecDeque<Entry>,
    /// The number the next entry gets, from 1.
    next: u64,
    /// Requests in flight: method and address, by request id.
    requests: HashMap<String, (String, String)>,
}

#[derive(Deserialize)]
pub struct Args {
    /// Only entries after this number (the last one a read gave).
    #[serde(default)]
    after: Option<u64>,
    /// Only errors, exceptions and failed requests.
    #[serde(default)]
    errors_only: bool,
}

impl Console {
    /// Takes in one of the page's events, if it is one the log keeps.
    pub fn hear(&mut self, method: &str, params: &Value) {
        match method {
            "Runtime.consoleAPICalled" => {
                let kind = match params["type"].as_str().unwrap_or_default() {
                    "error" | "assert" => Kind::Error,
                    "warning" => Kind::Warning,
                    "info" => Kind::Info,
                    "debug" => Kind::Debug,
                    _ => Kind::Log,
                };
                let words: Vec<String> =
                    params["args"].as_array().map(|args| args.iter().map(shown).collect()).unwrap_or_default();
                let frame = &params["stackTrace"]["callFrames"][0];
                self.add(kind, words.join(" "), place(&frame["url"], &frame["lineNumber"]));
            }
            "Runtime.exceptionThrown" => {
                let details = &params["exceptionDetails"];
                let text =
                    details["exception"]["description"].as_str().or(details["text"].as_str()).unwrap_or("an exception");
                self.add(Kind::Exception, text.to_owned(), place(&details["url"], &details["lineNumber"]));
            }
            "Log.entryAdded" => {
                let entry = &params["entry"];
                // Failed loads come from `Network`, with their method; violations and the like are noise.
                let kind = match entry["level"].as_str() {
                    Some("error") => Kind::Error,
                    Some("warning") => Kind::Warning,
                    _ => return,
                };
                if entry["source"] == "network" {
                    return;
                }
                let text = entry["text"].as_str().unwrap_or_default().to_owned();
                self.add(kind, text, place(&entry["url"], &entry["lineNumber"]));
            }
            "Network.requestWillBeSent" => {
                let (Some(id), Some(url)) = (params["requestId"].as_str(), params["request"]["url"].as_str()) else {
                    return;
                };
                if self.requests.len() >= MAX_REQUESTS {
                    self.requests.clear();
                }
                let method = params["request"]["method"].as_str().unwrap_or("GET").to_owned();
                self.requests.insert(id.to_owned(), (method, url.to_owned()));
            }
            "Network.responseReceived" => {
                let response = &params["response"];
                let status = response["status"].as_u64().unwrap_or(0);
                if status < 400 {
                    return;
                }
                let id = params["requestId"].as_str().unwrap_or_default();
                let method = self.requests.get(id).map_or("GET", |(m, _)| m.as_str()).to_owned();
                let url = response["url"].as_str().unwrap_or_default();
                let reason = response["statusText"].as_str().filter(|s| !s.is_empty());
                let status = reason.map_or_else(|| status.to_string(), |r| format!("{status} {r}"));
                self.add(Kind::Request, format!("{method} {url} → {status}"), None);
            }
            "Network.loadingFailed" => {
                let id = params["requestId"].as_str().unwrap_or_default();
                let request = self.requests.remove(id);
                // The page dropped it (it left, or a newer request replaced it): not a failure.
                if params["canceled"].as_bool() == Some(true) {
                    return;
                }
                let (method, url) = request.unwrap_or_else(|| ("GET".into(), "a request".into()));
                let error = params["errorText"].as_str().unwrap_or("failed");
                let blocked = params["blockedReason"].as_str().map(|b| format!(" (blocked: {b})")).unwrap_or_default();
                self.add(Kind::Request, format!("{method} {url} → {error}{blocked}"), None);
            }
            "Network.loadingFinished" => {
                if let Some(id) = params["requestId"].as_str() {
                    self.requests.remove(id);
                }
            }
            _ => {}
        }
    }

    /// The page went to `url`.
    pub fn navigated(&mut self, url: &str) {
        self.add(Kind::Navigated, format!("now at {url}"), None);
    }

    fn add(&mut self, kind: Kind, mut text: String, place: Option<String>) {
        if text.len() > MAX_ENTRY {
            let mut cut = MAX_ENTRY;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push('…');
        }
        self.next = self.next.max(1);
        self.entries.push_back(Entry { number: self.next, kind, text, place });
        self.next += 1;
        if self.entries.len() > MAX_ENTRIES {
            self.entries.pop_front();
        }
    }

    /// The entries `args` asks for, oldest first, as the model reads them.
    pub fn read(&self, args: &Args) -> String {
        let after = args.after.unwrap_or(0);
        let wanted =
            |e: &&Entry| e.number > after && (!args.errors_only || e.kind.is_error() || e.kind == Kind::Navigated);
        let total = self.entries.iter().filter(wanted).count();
        if total == 0 {
            let what = if args.errors_only { "no errors" } else { "nothing" };
            let since = if after > 0 { format!(" after entry {after}") } else { String::new() };
            return format!("The page logged {what}{since}.");
        }
        let mut out = String::new();
        if let Some(first) = self.entries.front().filter(|f| f.number > after + 1) {
            out.push_str(&format!("(entries before {} are no longer kept)\n", first.number));
        }
        let (mut shown, mut last) = (0, after);
        for entry in self.entries.iter().filter(wanted) {
            let place = entry.place.as_deref().map(|p| format!(" ({p})")).unwrap_or_default();
            let line = format!("[{}] {}: {}{place}\n", entry.number, entry.kind.label(), entry.text);
            if shown > 0 && out.len() + line.len() > MAX_OUTPUT {
                break;
            }
            out.push_str(&line);
            (shown, last) = (shown + 1, entry.number);
        }
        if shown < total {
            out.push_str(&format!("({} more: read on with after {last})\n", total - shown));
        } else {
            out.push_str(&format!("(that is all; after {last} reads only what comes next)\n"));
        }
        out
    }
}

/// A console argument as text: a string as it is, anything else as the console shows it.
fn shown(arg: &Value) -> String {
    match &arg["value"] {
        Value::String(s) => s.clone(),
        Value::Null => arg["unserializableValue"]
            .as_str()
            .or(arg["description"].as_str())
            .or(arg["type"].as_str())
            .unwrap_or_default()
            .to_owned(),
        value => value.to_string(),
    }
}

/// `url:line` (the line from 1), when the event names where.
fn place(url: &Value, line: &Value) -> Option<String> {
    let url = url.as_str().filter(|u| !u.is_empty())?;
    Some(match line.as_u64() {
        Some(line) => format!("{url}:{}", line + 1),
        None => url.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use serde_json::json;

    use super::*;

    fn args(after: Option<u64>, errors_only: bool) -> Args {
        Args { after, errors_only }
    }

    fn heard() -> Console {
        let mut console = Console::default();
        console.navigated("http://localhost:3000/");
        console.hear(
            "Runtime.consoleAPICalled",
            &json!({"type": "log", "args": [{"type": "string", "value": "count"}, {"type": "number", "value": 3}],
                    "stackTrace": {"callFrames": [{"url": "http://localhost:3000/app.js", "lineNumber": 9}]}}),
        );
        console.hear(
            "Runtime.exceptionThrown",
            &json!({"exceptionDetails": {"text": "Uncaught", "url": "http://localhost:3000/app.js", "lineNumber": 41,
                    "exception": {"description": "TypeError: x is undefined"}}}),
        );
        console.hear(
            "Network.requestWillBeSent",
            &json!({"requestId": "7", "request": {"method": "POST", "url": "http://localhost:3000/api"}}),
        );
        console.hear(
            "Network.responseReceived",
            &json!({"requestId": "7", "response": {"url": "http://localhost:3000/api", "status": 500, "statusText": "Internal Server Error"}}),
        );
        console
            .hear("Network.requestWillBeSent", &json!({"requestId": "8", "request": {"url": "http://localhost:9/x"}}));
        console.hear("Network.loadingFailed", &json!({"requestId": "8", "errorText": "net::ERR_CONNECTION_REFUSED"}));
        console
            .hear("Network.requestWillBeSent", &json!({"requestId": "9", "request": {"url": "http://localhost/gone"}}));
        console.hear(
            "Network.loadingFailed",
            &json!({"requestId": "9", "errorText": "net::ERR_ABORTED", "canceled": true}),
        );
        console.hear(
            "Log.entryAdded",
            &json!({"entry": {"source": "network", "level": "error", "text": "Failed to load resource"}}),
        );
        console.hear(
            "Log.entryAdded",
            &json!({"entry": {"source": "violation", "level": "verbose", "text": "slow handler"}}),
        );
        console.hear(
            "Log.entryAdded",
            &json!({"entry": {"source": "security", "level": "error", "text": "Mixed content"}}),
        );
        console
    }

    #[test]
    fn messages_exceptions_and_failed_requests_read_as_numbered_lines() {
        let read = heard().read(&args(None, false));
        assert_eq!(
            read,
            "[1] page: now at http://localhost:3000/\n\
             [2] log: count 3 (http://localhost:3000/app.js:10)\n\
             [3] exception: TypeError: x is undefined (http://localhost:3000/app.js:42)\n\
             [4] request failed: POST http://localhost:3000/api → 500 Internal Server Error\n\
             [5] request failed: GET http://localhost:9/x → net::ERR_CONNECTION_REFUSED\n\
             [6] error: Mixed content\n\
             (that is all; after 6 reads only what comes next)\n",
            "a cancelled load, network duplicates and verbose noise are left out"
        );
        let errors = heard().read(&args(Some(3), true));
        assert!(errors.starts_with("[4] request failed") && !errors.contains("[2]"), "{errors}");
        assert_eq!(heard().read(&args(Some(6), false)), "The page logged nothing after entry 6.");
        assert_eq!(Console::default().read(&args(None, true)), "The page logged no errors.");
    }

    #[test]
    fn the_log_and_each_answer_are_capped() {
        let mut console = Console::default();
        for n in 0..MAX_ENTRIES + 20 {
            let text = format!("{n} {}", "x".repeat(MAX_ENTRY));
            console.hear(
                "Runtime.consoleAPICalled",
                &json!({"type": "error", "args": [{"type": "string", "value": text}]}),
            );
        }
        assert_eq!(console.entries.len(), MAX_ENTRIES);
        assert!(console.entries[0].text.len() <= MAX_ENTRY + '…'.len_utf8());
        let read = console.read(&args(Some(3), false));
        assert!(read.starts_with("(entries before 21 are no longer kept)\n[21] error: 20 "), "{}", &read[..80]);
        assert!(read.len() <= MAX_OUTPUT + 200, "{}", read.len());
        let last = read.lines().last().unwrap();
        assert!(last.starts_with('(') && last.contains("more: read on with after"), "{last}");
    }
}
