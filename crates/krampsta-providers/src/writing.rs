//! A call while the model writes it: its arguments stream in pieces, and what has arrived is
//! reported as it grows, so a long one (a whole file to write) doesn't look like a stall.

use krampsta_agent::RunContext;
use krampsta_core::WritingCall;
use serde_json::{Deserializer, Value};

/// How much of the arguments is kept to look for what the call is about. What comes later (a
/// file's text) isn't worth reading for a header.
const HEAD_MAX: usize = 2048;
/// How much more must arrive before it is reported again.
const REPORT_EVERY: usize = 256;
/// The arguments that name what a call is about, as the tool cards choose them.
const TELLING: [&str; 6] = ["command", "pattern", "query", "url", "path", "file"];

/// One call being written.
pub struct Writing {
    call: WritingCall,
    head: String,
    reported: usize,
}

impl Writing {
    /// The model started a call to `name`.
    pub fn start(ctx: &RunContext, name: &str) -> Self {
        let call = WritingCall { name: name.to_owned(), ..WritingCall::default() };
        ctx.tool_writing(call.clone());
        Writing { call, head: String::new(), reported: 0 }
    }

    /// More of its arguments arrived.
    pub fn push(&mut self, ctx: &RunContext, piece: &str) {
        if self.add(piece) {
            ctx.tool_writing(self.call.clone());
        }
    }

    /// Counts `piece`; whether there is something new worth telling.
    fn add(&mut self, piece: &str) -> bool {
        self.call.bytes += piece.len();
        let mut found = false;
        if self.call.about.is_none() && self.head.len() < HEAD_MAX {
            self.head.push_str(piece);
            // An argument can only have ended where a string does.
            if piece.contains('"') {
                self.call.about = about(&self.head);
                found = self.call.about.is_some();
            }
        }
        let report = found || self.call.bytes - self.reported >= REPORT_EVERY;
        if report {
            self.reported = self.call.bytes;
        }
        report
    }
}

/// The first line of the first telling argument in `arguments`, an object still arriving: only
/// what has arrived whole counts.
fn about(arguments: &str) -> Option<String> {
    let mut rest = arguments.trim_start().strip_prefix('{')?;
    loop {
        let (key, after) = value(rest)?;
        let (value, after) = value(after.trim_start().strip_prefix(':')?)?;
        if let (Value::String(key), Value::String(text)) = (&key, &value)
            && TELLING.contains(&key.as_str())
        {
            let line = text.lines().next().unwrap_or_default().trim();
            return (!line.is_empty()).then(|| line.to_owned());
        }
        rest = after.trim_start().strip_prefix(',')?;
    }
}

/// The JSON value `text` starts with, if it is all there, and what follows it.
fn value(text: &str) -> Option<(Value, &str)> {
    let mut values = Deserializer::from_str(text).into_iter::<Value>();
    let value = values.next()?.ok()?;
    Some((value, text.get(values.byte_offset()..)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_call_is_about_is_known_once_that_argument_is_whole() {
        assert_eq!(about(""), None);
        assert_eq!(about(r#"{"path"#), None);
        assert_eq!(about(r#"{"path":"src/li"#), None, "it may not be the whole path yet");
        assert_eq!(about(r#"{"path":"src/lib.rs""#).as_deref(), Some("src/lib.rs"));
        assert_eq!(
            about(r#"{ "limit": 20, "deep": {"path": "no"}, "path": "a b.rs", "new"#).as_deref(),
            Some("a b.rs")
        );
        assert_eq!(about(r#"{"command":"echo \"a\"\nls"}"#).as_deref(), Some("echo \"a\""), "its first line");
        assert_eq!(about(r#"{"steps":[{"step":"x"}]}"#), None, "nothing telling");
        assert_eq!(about("not json"), None);
    }

    #[test]
    fn a_long_call_is_told_as_it_grows_but_not_at_every_piece() {
        let mut w = Writing { call: WritingCall::default(), head: String::new(), reported: 0 };
        assert!(!w.add(r#"{"path":"#));
        assert!(w.add(r#""page.html","new_string":""#), "what it is about: told at once");
        let told = (0..1000).filter(|_| w.add("0123456789")).count();
        assert!((30..=40).contains(&told), "10,000 bytes, once every 256: {told}");
        assert!(w.head.len() <= HEAD_MAX + 64, "the file's text isn't kept twice");
        assert_eq!(w.call.about.as_deref(), Some("page.html"));
    }
}
