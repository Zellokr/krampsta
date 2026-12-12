//! Messages in a conversation.

use crate::{MessageId, RunId, ToolCall, ToolCallId, ToolResult, WritingCall};

/// Who wrote a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MessageRole {
    User,
    Assistant,
    /// Instructions for the model; not shown as a bubble.
    System,
    /// Output a tool returned to the model.
    Tool,
    /// What the conversation before it said, summed up by the model to fit its context: from
    /// here on the model is sent this instead of the messages it covers (the user still sees them).
    Summary,
}

impl MessageRole {
    pub fn label(self) -> &'static str {
        match self {
            MessageRole::User => "You",
            MessageRole::Assistant => "Krampsta",
            MessageRole::System => "System",
            MessageRole::Tool => "Tool",
            MessageRole::Summary => "Summary",
        }
    }
}

/// One message. Assistant messages grow while their run streams text into them.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub id: MessageId,
    pub role: MessageRole,
    pub content: String,
    /// The images attached to it, in order (the user calls them #1, #2…): PNGs encoded as
    /// standard base64.
    pub images: Vec<std::sync::Arc<str>>,
    /// What the model wrote while thinking, before (or between) its reply. Shown folded;
    /// never sent back to the provider.
    pub reasoning: String,
    /// The run that produced it (assistant and tool messages).
    pub run: Option<RunId>,
    /// Tool calls the assistant made while writing this message, in order.
    pub tool_calls: Vec<ToolCall>,
    /// Where in `content` each of `tool_calls` came (the text's length in bytes when it started),
    /// so the conversation shows each card after the text written before it. Shorter than
    /// `tool_calls` in messages saved before it was kept: those show their cards first.
    pub tool_text_at: Vec<usize>,
    /// Results for those calls, matched by [`ToolResult::call_id`].
    pub tool_results: Vec<ToolResult>,
    /// Output of calls still running (a command's), shown until their result replaces it. Only
    /// its last [`LIVE_OUTPUT_MAX`] bytes are kept.
    pub live_output: Vec<(ToolCallId, String)>,
    /// The call the model is writing now, after the text so far. Gone once it has arrived whole.
    pub writing: Option<WritingCall>,
}

/// The most live output kept per call: its tail is what shows a command's progress.
pub const LIVE_OUTPUT_MAX: usize = 32 * 1024;

impl Message {
    pub fn new(id: MessageId, role: MessageRole, content: impl Into<String>) -> Self {
        Message {
            id,
            role,
            content: content.into(),
            images: Vec::new(),
            reasoning: String::new(),
            run: None,
            tool_calls: Vec::new(),
            tool_text_at: Vec::new(),
            tool_results: Vec::new(),
            live_output: Vec::new(),
            writing: None,
        }
    }

    /// Whether the text so far is whole: a call came (or is coming) right after it, so no more
    /// of its last word will.
    pub fn text_ended(&self) -> bool {
        self.writing.is_some() || self.tool_text_at.last() == Some(&self.content.len())
    }

    /// The output a running call has shown so far.
    pub fn live_output_for(&self, call: &ToolCall) -> Option<&str> {
        self.live_output.iter().find(|(id, _)| *id == call.id).map(|(_, text)| text.as_str())
    }

    /// Appends to a running call's output, dropping its oldest bytes past the cap.
    pub(crate) fn push_live_output(&mut self, call: &ToolCallId, text: &str) {
        let at = match self.live_output.iter().position(|(id, _)| id == call) {
            Some(at) => at,
            None => {
                self.live_output.push((call.clone(), String::new()));
                self.live_output.len() - 1
            }
        };
        let out = &mut self.live_output[at].1;
        out.push_str(text);
        if out.len() > LIVE_OUTPUT_MAX {
            // Cut at a line (or at least a character) boundary near the cap.
            let mut cut = out.len() - LIVE_OUTPUT_MAX;
            while !out.is_char_boundary(cut) {
                cut += 1;
            }
            let cut = out[cut..].find('\n').map_or(cut, |n| cut + n + 1);
            out.drain(..cut);
        }
    }

    pub fn user(id: MessageId, content: impl Into<String>) -> Self {
        Self::new(id, MessageRole::User, content)
    }

    pub fn assistant(id: MessageId, run: RunId) -> Self {
        Message { run: Some(run), ..Self::new(id, MessageRole::Assistant, "") }
    }

    /// The result recorded for a call, if it has finished.
    pub fn result_for(&self, call: &ToolCall) -> Option<&ToolResult> {
        self.tool_results.iter().find(|r| r.call_id == call.id)
    }

    /// The text and the calls in the order they came, as far as the first `shown` bytes of text
    /// (a reply still coming out at a steady pace): a call whose earlier text isn't shown yet
    /// waits with it. Calls made together (one step) form one part. A message that doesn't know
    /// where its calls came (saved before it was kept) shows its calls first, then its text.
    pub fn parts(&self, shown: usize) -> Vec<Part<'_>> {
        let mut shown = shown.min(self.content.len());
        while !self.content.is_char_boundary(shown) {
            shown -= 1;
        }
        let text = |from: usize, to: usize| Some(&self.content[from..to]).filter(|t| !t.trim().is_empty());
        let mut parts = Vec::new();
        if !self.knows_where_calls_came() {
            if !self.tool_calls.is_empty() {
                parts.push(Part::Calls(&self.tool_calls));
            }
            parts.extend(text(0, shown).map(Part::Text));
            return parts;
        }
        let mut from = 0;
        let mut first = 0;
        while first < self.tool_calls.len() {
            let at = self.tool_text_at[first];
            if at > shown {
                break;
            }
            let end = first + self.tool_text_at[first..].iter().take_while(|&&a| a == at).count();
            parts.extend(text(from, at).map(Part::Text));
            parts.push(Part::Calls(&self.tool_calls[first..end]));
            from = at;
            first = end;
        }
        parts.extend(text(from, shown).map(Part::Text));
        parts
    }

    /// Whether every call has a place in the text that can be cut at.
    fn knows_where_calls_came(&self) -> bool {
        self.tool_text_at.len() == self.tool_calls.len()
            && self.tool_text_at.windows(2).all(|w| w[0] <= w[1])
            && self.tool_text_at.iter().all(|&at| self.content.is_char_boundary(at))
    }
}

/// A stretch of an assistant message, in the order the conversation shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    Text(&'a str),
    /// Calls made one after another with no text between them.
    Calls(&'a [ToolCall]),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(id: &str) -> ToolCall {
        ToolCall { id: ToolCallId(id.into()), name: "run_command".into(), arguments: "{}".into() }
    }

    /// "Building.", two calls in one step, "Now the tests.", a call, "All green.".
    fn reply() -> Message {
        let mut m = Message::assistant(MessageId(1), RunId(1));
        m.content = "Building.Now the tests.All green.".into();
        m.tool_calls = vec![call("a"), call("b"), call("c")];
        m.tool_text_at = vec![9, 9, 23];
        m
    }

    #[test]
    fn calls_show_after_the_text_written_before_them() {
        let m = reply();
        let calls = &m.tool_calls;
        assert_eq!(
            m.parts(m.content.len()),
            [
                Part::Text("Building."),
                Part::Calls(&calls[..2]),
                Part::Text("Now the tests."),
                Part::Calls(&calls[2..]),
                Part::Text("All green."),
            ]
        );
    }

    #[test]
    fn a_call_waits_for_the_text_before_it_to_come_out() {
        let m = reply();
        assert_eq!(m.parts(4), [Part::Text("Buil")]);
        assert_eq!(m.parts(9), [Part::Text("Building."), Part::Calls(&m.tool_calls[..2])]);
    }

    #[test]
    fn calls_before_any_text_come_first_and_blank_text_is_left_out() {
        let mut m = Message::assistant(MessageId(1), RunId(1));
        m.content = "\n\nDone.".into();
        m.tool_calls = vec![call("a")];
        m.tool_text_at = vec![0];
        assert_eq!(m.parts(m.content.len()), [Part::Calls(&m.tool_calls), Part::Text("\n\nDone.")]);
        m.tool_text_at = vec![2];
        assert_eq!(m.parts(m.content.len()), [Part::Calls(&m.tool_calls), Part::Text("Done.")]);
    }

    #[test]
    fn a_message_saved_without_places_shows_its_calls_first() {
        let mut m = reply();
        m.tool_text_at.clear();
        assert_eq!(m.parts(m.content.len()), [Part::Calls(&m.tool_calls), Part::Text(m.content.as_str())]);
        // A place that can't be cut at (out of range, inside a character, out of order) counts
        // as not knowing.
        for bad in [vec![9, 9, 99], vec![9, 23, 9]] {
            m.tool_text_at = bad;
            assert_eq!(m.parts(m.content.len())[0], Part::Calls(&m.tool_calls));
        }
        m.content = "é".into();
        m.tool_calls.truncate(1);
        m.tool_text_at = vec![1];
        assert_eq!(m.parts(2), [Part::Calls(&m.tool_calls), Part::Text("é")]);
    }
}
