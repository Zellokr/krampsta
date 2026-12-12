//! What the agent did, read from the conversation it left: the same messages a session keeps, so
//! the same figures can be had of any saved session.

use std::collections::{BTreeMap, HashSet};

use krampsta_core::{Message, MessageRole, ToolCall};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Metrics {
    /// Calls by tool.
    pub tools: BTreeMap<String, usize>,
    /// Calls that ended in an error (a command that exits with another code than 0 included).
    pub tool_errors: usize,
    /// Stretches of files read: a call may read several.
    pub reads: usize,
    /// Those read before just the same, with no edit of the file in between: nothing new to see.
    pub repeated_reads: usize,
    /// Times the conversation was summed up to fit.
    pub compactions: usize,
}

impl Metrics {
    pub fn of(messages: &[Message]) -> Metrics {
        let mut m = Metrics::default();
        let mut seen: HashSet<Stretch> = HashSet::new();
        for message in messages {
            m.compactions += usize::from(message.role == MessageRole::Summary);
            for call in &message.tool_calls {
                *m.tools.entry(call.name.clone()).or_default() += 1;
                // A call the run ended in the middle of has no result: neither right nor wrong.
                let Some(result) = message.result_for(call) else { continue };
                if result.is_error {
                    m.tool_errors += 1;
                    continue;
                }
                match call.name.as_str() {
                    "read_file" => {
                        for stretch in stretches(call) {
                            m.reads += 1;
                            m.repeated_reads += usize::from(!seen.insert(stretch));
                        }
                    }
                    "edit_file" => {
                        let arguments = arguments(call);
                        if let Some(path) = arguments["path"].as_str() {
                            seen.retain(|s| s.path != path);
                        }
                    }
                    _ => {}
                }
            }
        }
        m
    }

    pub fn calls(&self) -> usize {
        self.tools.values().sum()
    }
}

/// A stretch of a file, as the model asked for it.
#[derive(PartialEq, Eq, Hash)]
struct Stretch {
    path: String,
    offset: Option<u64>,
    limit: Option<u64>,
}

/// The call's arguments; `null` when they aren't JSON (such a call ends in an error).
fn arguments(call: &ToolCall) -> Value {
    serde_json::from_str(&call.arguments).unwrap_or_default()
}

/// What a `read_file` call reads: one path, or several `ranges`.
fn stretches(call: &ToolCall) -> Vec<Stretch> {
    let arguments = arguments(call);
    let stretch = |v: &Value| {
        Some(Stretch { path: v["path"].as_str()?.to_owned(), offset: v["offset"].as_u64(), limit: v["limit"].as_u64() })
    };
    match arguments["ranges"].as_array() {
        Some(ranges) => ranges.iter().filter_map(stretch).collect(),
        None => stretch(&arguments).into_iter().collect(),
    }
}

#[cfg(test)]
mod tests {
    use krampsta_core::{MessageId, ToolCallId, ToolResult};

    use super::*;

    fn reply(calls: &[(&str, &str, bool)]) -> Message {
        let mut m = Message::new(MessageId(1), MessageRole::Assistant, "");
        for (i, (name, arguments, is_error)) in calls.iter().enumerate() {
            let id = ToolCallId(i.to_string());
            m.tool_calls.push(ToolCall { id: id.clone(), name: (*name).into(), arguments: (*arguments).into() });
            m.tool_results.push(ToolResult { call_id: id, output: String::new(), is_error: *is_error, image: None });
        }
        m
    }

    #[test]
    fn a_read_is_repeated_only_if_no_edit_came_between() {
        let m = Metrics::of(&[reply(&[
            ("read_file", r#"{"path":"a.rs"}"#, false),
            ("read_file", r#"{"ranges":[{"path":"a.rs"},{"path":"b.rs"},{"path":"a.rs","offset":40}]}"#, false),
            ("edit_file", r#"{"path":"a.rs","old_string":"x","new_string":"y"}"#, false),
            ("read_file", r#"{"path":"a.rs"}"#, false),
            ("read_file", r#"{"path":"b.rs"}"#, false),
            ("read_file", r#"{"path":"none.rs"}"#, true),
        ])]);
        assert_eq!((m.reads, m.repeated_reads, m.tool_errors), (6, 2, 1), "a.rs before the edit, b.rs after");
        assert_eq!(m.calls(), 6);
        assert_eq!(m.tools["read_file"], 5);
    }

    #[test]
    fn summaries_and_unfinished_calls_are_counted_as_what_they_are() {
        let mut cut = reply(&[("run_command", "{}", false)]);
        cut.tool_results.clear();
        let m = Metrics::of(&[Message::new(MessageId(0), MessageRole::Summary, "Before."), cut]);
        assert_eq!((m.compactions, m.calls(), m.tool_errors), (1, 1, 0));
    }
}
