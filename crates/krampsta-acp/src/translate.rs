//! An ACP agent's `session/update`s as Krampsta's run events: its reply and its thoughts as they
//! stream, each tool call as a card (started, then finished with what it returned), and its plan
//! as an `update_plan` card. Pure: the engine hands what comes out to the run's context.

use std::collections::HashSet;

use agent_client_protocol::v1::schema::{
    ContentBlock, Plan, PlanEntryStatus, SessionUpdate, ToolCall as AcpToolCall, ToolCallContent, ToolCallStatus,
    ToolCallUpdate,
};
use krampsta_agent::plan;
use krampsta_core::{ToolCall, ToolCallId, ToolResult};
use serde_json::{Value, json};

/// What a run shows for an update.
#[derive(Debug, PartialEq, Eq)]
pub enum Out {
    Text(String),
    Reasoning(String),
    Started(ToolCall),
    Finished(ToolResult),
}

/// Keeps what a run's updates need: the cards started (an update may come for one never
/// announced), whether text follows a tool (it then starts a paragraph), and the plans shown.
#[derive(Default)]
pub struct Translator {
    started: HashSet<String>,
    finished: HashSet<String>,
    after_tool: bool,
    plans: usize,
}

impl Translator {
    pub fn update(&mut self, update: SessionUpdate) -> Vec<Out> {
        match update {
            SessionUpdate::AgentMessageChunk(chunk) => {
                let text = block_text(&chunk.content);
                if text.is_empty() {
                    return Vec::new();
                }
                let text = if std::mem::take(&mut self.after_tool) { format!("\n\n{text}") } else { text };
                vec![Out::Text(text)]
            }
            SessionUpdate::AgentThoughtChunk(chunk) => {
                let text = block_text(&chunk.content);
                if text.is_empty() { Vec::new() } else { vec![Out::Reasoning(text)] }
            }
            SessionUpdate::ToolCall(call) => self.tool_call(call),
            SessionUpdate::ToolCallUpdate(update) => self.tool_update(update),
            SessionUpdate::Plan(plan) => self.plan(&plan),
            _ => Vec::new(),
        }
    }

    /// A "Stopped." result for each card that started and never finished (the run ended).
    pub fn unfinished(&mut self) -> Vec<ToolResult> {
        let open: Vec<String> = self.started.difference(&self.finished).cloned().collect();
        self.finished.extend(open.iter().cloned());
        open.into_iter()
            .map(|id| ToolResult { call_id: ToolCallId(id), output: "Stopped.".into(), is_error: true, image: None })
            .collect()
    }

    fn tool_call(&mut self, call: AcpToolCall) -> Vec<Out> {
        let id = call.tool_call_id.0.to_string();
        let mut out = Vec::new();
        if self.started.insert(id.clone()) {
            self.after_tool = true;
            let name = if call.title.trim().is_empty() { kind_name(&call.kind) } else { call.title.clone() };
            out.push(Out::Started(ToolCall { id: ToolCallId(id.clone()), name, arguments: arguments(call.raw_input) }));
        }
        out.extend(self.finish_if_done(&id, call.status, &call.content, call.raw_output.as_ref()));
        out
    }

    fn tool_update(&mut self, update: ToolCallUpdate) -> Vec<Out> {
        let id = update.tool_call_id.0.to_string();
        let fields = update.fields;
        let mut out = Vec::new();
        if self.started.insert(id.clone()) {
            self.after_tool = true;
            let name =
                fields.title.clone().unwrap_or_else(|| fields.kind.as_ref().map_or_else(|| "tool".into(), kind_name));
            out.push(Out::Started(ToolCall {
                id: ToolCallId(id.clone()),
                name,
                arguments: arguments(fields.raw_input.clone()),
            }));
        }
        if let Some(status) = fields.status {
            let content = fields.content.unwrap_or_default();
            out.extend(self.finish_if_done(&id, status, &content, fields.raw_output.as_ref()));
        }
        out
    }

    /// The card's result once the call completed or failed: its content as text, else its raw
    /// output.
    fn finish_if_done(
        &mut self,
        id: &str,
        status: ToolCallStatus,
        content: &[ToolCallContent],
        raw_output: Option<&Value>,
    ) -> Vec<Out> {
        let is_error = match status {
            ToolCallStatus::Completed => false,
            ToolCallStatus::Failed => true,
            _ => return Vec::new(),
        };
        if !self.finished.insert(id.to_owned()) {
            return Vec::new();
        }
        let mut output: Vec<String> = content.iter().map(content_text).filter(|t| !t.is_empty()).collect();
        if output.is_empty()
            && let Some(raw) = raw_output
        {
            output.push(raw.as_str().map_or_else(|| raw.to_string(), str::to_owned));
        }
        let output =
            if output.is_empty() { if is_error { "Failed." } else { "Done." }.into() } else { output.join("\n\n") };
        vec![Out::Finished(ToolResult { call_id: ToolCallId(id.to_owned()), output, is_error, image: None })]
    }

    /// The agent's plan as an `update_plan` card, drawn as the checklist Krampsta's own plans are.
    fn plan(&mut self, plan: &Plan) -> Vec<Out> {
        if plan.entries.is_empty() {
            return Vec::new();
        }
        self.plans += 1;
        let steps: Vec<Value> = plan
            .entries
            .iter()
            .take(plan::MAX_STEPS)
            .map(|e| {
                let status = match e.status {
                    PlanEntryStatus::Completed => "completed",
                    PlanEntryStatus::InProgress => "in_progress",
                    _ => "pending",
                };
                let step: String = e.content.chars().take(plan::MAX_STEP_CHARS).collect();
                json!({"step": step, "status": status})
            })
            .collect();
        let id = ToolCallId(format!("acp-plan-{}", self.plans));
        let arguments = json!({ "steps": steps }).to_string();
        let output = plan::run(&arguments).unwrap_or_else(|e| e);
        vec![
            Out::Started(ToolCall { id: id.clone(), name: plan::TOOL.into(), arguments }),
            Out::Finished(ToolResult { call_id: id, output, is_error: false, image: None }),
        ]
    }
}

/// A call's raw input as the card's arguments: JSON, `{}` when it has none.
fn arguments(raw: Option<Value>) -> String {
    raw.map_or_else(|| "{}".to_owned(), |v| v.to_string())
}

fn kind_name(kind: &agent_client_protocol::v1::schema::ToolKind) -> String {
    format!("{kind:?}").to_lowercase()
}

/// The text of a content block; a picture or a link says what it is.
pub fn block_text(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Text(t) => t.text.clone(),
        ContentBlock::Image(_) => "[image]".into(),
        ContentBlock::ResourceLink(link) => link.uri.clone(),
        _ => String::new(),
    }
}

fn content_text(content: &ToolCallContent) -> String {
    match content {
        ToolCallContent::Content(c) => block_text(&c.content),
        ToolCallContent::Diff(d) => format!("Changed {}", d.path.display()),
        ToolCallContent::Terminal(_) => "[terminal output]".into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema::{
        Content, ContentChunk, PlanEntry, PlanEntryPriority, TextContent, ToolCallId as AcpId, ToolCallUpdateFields,
    };

    use super::*;

    fn text(t: &str) -> ContentBlock {
        ContentBlock::Text(TextContent::new(t))
    }

    #[test]
    fn text_streams_and_starts_a_paragraph_after_a_tool() {
        let mut t = Translator::default();
        assert_eq!(
            t.update(SessionUpdate::AgentThoughtChunk(ContentChunk::new(text("hmm")))),
            [Out::Reasoning("hmm".into())]
        );
        assert_eq!(
            t.update(SessionUpdate::AgentMessageChunk(ContentChunk::new(text("Let me look.")))),
            [Out::Text("Let me look.".into())]
        );
        let call = AcpToolCall::new(AcpId::new("t1"), "Read a.txt").raw_input(json!({"path": "a.txt"}));
        let out = t.update(SessionUpdate::ToolCall(call));
        assert_eq!(
            out,
            [Out::Started(ToolCall {
                id: ToolCallId("t1".into()),
                name: "Read a.txt".into(),
                arguments: r#"{"path":"a.txt"}"#.into()
            })]
        );
        let done = ToolCallUpdateFields::new()
            .status(ToolCallStatus::Completed)
            .content(vec![ToolCallContent::Content(Content::new(text("hi")))]);
        let out = t.update(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(AcpId::new("t1"), done)));
        assert_eq!(
            out,
            [Out::Finished(ToolResult {
                call_id: ToolCallId("t1".into()),
                output: "hi".into(),
                is_error: false,
                image: None
            })]
        );
        assert_eq!(
            t.update(SessionUpdate::AgentMessageChunk(ContentChunk::new(text("It says hi.")))),
            [Out::Text("\n\nIt says hi.".into())]
        );
    }

    #[test]
    fn an_update_for_an_unannounced_call_starts_its_card_and_a_failure_is_an_error() {
        let mut t = Translator::default();
        let fields = ToolCallUpdateFields::new().title("Run tests").status(ToolCallStatus::Failed);
        let out = t.update(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(AcpId::new("x"), fields)));
        assert!(matches!(&out[0], Out::Started(c) if c.name == "Run tests" && c.arguments == "{}"));
        assert!(matches!(&out[1], Out::Finished(r) if r.is_error && r.output == "Failed."));
        let again = ToolCallUpdateFields::new().status(ToolCallStatus::Completed);
        assert_eq!(
            t.update(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(AcpId::new("x"), again))),
            [],
            "finished once"
        );
    }

    #[test]
    fn a_plan_becomes_an_update_plan_card() {
        let mut t = Translator::default();
        let entries = vec![
            PlanEntry::new("Read the parser", PlanEntryPriority::Medium, PlanEntryStatus::Completed),
            PlanEntry::new("Cache the table", PlanEntryPriority::High, PlanEntryStatus::InProgress),
        ];
        let out = t.update(SessionUpdate::Plan(Plan::new(entries)));
        let Out::Started(call) = &out[0] else { panic!("{out:?}") };
        assert_eq!(call.name, plan::TOOL);
        let parsed = plan::Plan::parse(&call.arguments).unwrap();
        assert_eq!((parsed.completed(), parsed.current().map(|s| s.text.as_str())), (1, Some("Cache the table")));
        assert!(matches!(&out[1], Out::Finished(r) if r.output.contains("1 of 2 steps done")));
    }
}
