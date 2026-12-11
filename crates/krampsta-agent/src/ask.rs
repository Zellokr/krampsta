//! `ask_user`: the model asks the person a question, with options to pick from, and waits for
//! the answer. The run context runs it ([`crate::RunContext`]), not a [`crate::Toolbox`]: it
//! needs the person, not the project, and asks no permission. Its card draws the question from
//! the call's arguments ([`Question::parse`]) and the answer from its result.

use serde_json::{Value, json};

use crate::ToolSpec;

/// The tool's name.
pub const TOOL: &str = "ask_user";
/// The most options a question offers.
pub const MAX_OPTIONS: usize = 6;
/// The longest a question may be, in characters.
pub const MAX_QUESTION_CHARS: usize = 600;
/// The longest an option may be, in characters.
pub const MAX_OPTION_CHARS: usize = 120;
/// The longest answer the model gets back, in characters; the rest is cut.
pub const MAX_ANSWER_CHARS: usize = 4000;
/// How the result starts when the person answered, before the answer itself.
const ANSWERED: &str = "The user answered: ";

/// What the model asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub question: String,
    /// What the person may pick; they may also write their own answer.
    pub options: Vec<String>,
}

/// What the person did with a question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// An option, or their own words.
    Answer(String),
    /// They closed it without answering.
    Skipped,
}

impl Question {
    /// The question in a call's arguments, or why they aren't one (for the model to fix).
    pub fn parse(arguments: &str) -> Result<Question, String> {
        let value: Value = serde_json::from_str(arguments).map_err(|e| format!("the arguments aren't JSON ({e})"))?;
        let question = value["question"]
            .as_str()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .ok_or("`question` must be the question's text")?;
        if question.chars().count() > MAX_QUESTION_CHARS {
            return Err(format!("a question is at most {MAX_QUESTION_CHARS} characters"));
        }
        let options = match &value["options"] {
            Value::Null => Vec::new(),
            Value::Array(options) => options
                .iter()
                .map(|o| {
                    let o = o.as_str().map(str::trim).filter(|o| !o.is_empty()).ok_or("each option is a text")?;
                    if o.chars().count() > MAX_OPTION_CHARS {
                        return Err(format!("an option is at most {MAX_OPTION_CHARS} characters"));
                    }
                    Ok(o.to_owned())
                })
                .collect::<Result<Vec<_>, String>>()?,
            _ => return Err("`options` must be a list of texts".into()),
        };
        if options.len() > MAX_OPTIONS {
            return Err(format!("a question offers at most {MAX_OPTIONS} options"));
        }
        Ok(Question { question: question.to_owned(), options })
    }
}

impl Reply {
    /// What the model gets back.
    pub fn result(&self) -> String {
        match self {
            Reply::Answer(answer) => {
                let answer: String = answer.trim().chars().take(MAX_ANSWER_CHARS).collect();
                format!("{ANSWERED}{answer}")
            }
            Reply::Skipped => "The user closed the question without answering. Go on with your best judgement, \
                and say what you assumed."
                .into(),
        }
    }

    /// The answer in a call's result, as [`Reply::result`] wrote it (for its card).
    pub fn answer_in(result: &str) -> Option<&str> {
        result.strip_prefix(ANSWERED)
    }
}

pub fn spec() -> ToolSpec {
    ToolSpec {
        name: TOOL.into(),
        description: "Ask the user a question and wait for the answer. Use it when you can't go on well \
            without their decision: a choice between approaches, a missing detail, a confirmation before \
            something hard to undo. Give the options you see (the user may also write their own answer). \
            Don't use it for what you can find out yourself, and ask one question at a time."
            .into(),
        parameters: json!({
            "type": "object",
            "properties": {
                "question": {"type": "string", "description": "The question, short and self-contained."},
                "options": {
                    "type": "array", "maxItems": MAX_OPTIONS,
                    "items": {"type": "string"},
                    "description": "Optional: the answers to pick from, a few words each, the one you recommend first."
                }
            },
            "required": ["question"]
        }),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use krampsta_core::{AgentEvent, RunId, SessionId, ToolCall, ToolCallId};

    use super::*;
    use crate::{
        Access, AgentEngine, AgentError, AgentHost, BoxFuture, Call, RunContext, RunRequest, ToolOutput, Toolbox,
    };

    /// Asks the person with its arguments, and writes back what came of it.
    struct AsksUser(String);

    impl AgentEngine for AsksUser {
        fn name(&self) -> &str {
            "asks-user"
        }
        fn run(self: Arc<Self>, _: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
            Box::pin(async move {
                let call = ToolCall { id: ToolCallId("q".into()), name: TOOL.into(), arguments: self.0.clone() };
                let result = ctx.run_tool(call).await?;
                ctx.text(format!("{}:{}", result.is_error, result.output));
                Ok(())
            })
        }
    }

    /// Denies everything: a question still reaches the person, as it never asks the toolbox.
    struct DeniesAll;

    impl Toolbox for DeniesAll {
        fn specs(&self) -> Arc<[ToolSpec]> {
            Arc::from([])
        }
        fn check(&self, _: &str, _: &str) -> Access {
            Access::Deny("no".into())
        }
        fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
            Err("never runs".into())
        }
    }

    fn start(arguments: serde_json::Value) -> (AgentHost, RunId) {
        let mut host = AgentHost::new(Arc::new(AsksUser(arguments.to_string())));
        let run = host.next_run_id();
        let request = RunRequest { session: SessionId(1), run, history: vec![], effort: None };
        host.start(request, Some(Arc::new(DeniesAll))).unwrap();
        (host, run)
    }

    fn until(host: &mut AgentHost, events: &mut Vec<AgentEvent>, done: impl Fn(&[AgentEvent]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(events) {
            assert!(Instant::now() < deadline, "timed out: {events:?}");
            events.extend(host.drain().into_iter().map(|e| e.event));
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn asked(events: &[AgentEvent]) -> bool {
        events.iter().any(|e| matches!(e, AgentEvent::QuestionAsked { .. }))
    }

    fn ended(events: &[AgentEvent]) -> bool {
        events.last().is_some_and(AgentEvent::is_terminal)
    }

    fn written(events: &[AgentEvent]) -> String {
        events
            .iter()
            .filter_map(|e| if let AgentEvent::TextDelta { text, .. } = e { Some(text.as_str()) } else { None })
            .collect()
    }

    #[test]
    fn a_question_waits_for_the_reply_and_the_model_gets_it() {
        for (reply, expected) in [
            (Reply::Answer("Go".into()), "false:The user answered: Go".to_owned()),
            (Reply::Skipped, format!("false:{}", Reply::Skipped.result())),
        ] {
            let (mut host, run) = start(json!({"question": "Which one?", "options": ["Rust", "Go"]}));
            let mut events = Vec::new();
            until(&mut host, &mut events, asked);
            let shown = events.iter().find_map(|e| match e {
                AgentEvent::QuestionAsked { question, options, .. } => Some((question.clone(), options.clone())),
                _ => None,
            });
            assert_eq!(shown, Some(("Which one?".into(), vec!["Rust".into(), "Go".into()])));
            assert!(written(&events).is_empty(), "nothing goes on before the reply");
            assert!(host.reply(run, &ToolCallId("q".into()), reply.clone()));
            assert!(!host.reply(run, &ToolCallId("q".into()), reply), "replied once");
            until(&mut host, &mut events, ended);
            assert_eq!(written(&events), expected);
        }
    }

    #[test]
    fn a_bad_question_goes_back_to_the_model_and_a_stopped_run_stops_waiting() {
        let (mut host, _) = start(json!({"options": ["a"]}));
        let mut events = Vec::new();
        until(&mut host, &mut events, ended);
        assert!(!asked(&events), "nothing to show");
        assert!(written(&events).starts_with("true:`question`"), "{}", written(&events));

        let (mut host, run) = start(json!({"question": "Sure?"}));
        let mut events = Vec::new();
        until(&mut host, &mut events, asked);
        host.cancel(run);
        until(&mut host, &mut events, ended);
        assert!(matches!(events.last(), Some(AgentEvent::Cancelled { .. })));
        assert!(!host.reply(run, &ToolCallId("q".into()), Reply::Skipped), "nothing waits any more");
    }

    #[test]
    fn the_model_is_offered_the_tool_only_with_tools() {
        let (with, _) = RunContext::detached(Some(Arc::new(DeniesAll)));
        assert!(with.tool_specs().iter().any(|s| s.name == TOOL));
        let (without, _) = RunContext::detached(None);
        assert!(without.tool_specs().is_empty());
    }

    #[test]
    fn a_question_takes_its_options_trimmed() {
        let q = Question::parse(&json!({"question": " Which one? ", "options": [" Rust ", "Go"]}).to_string()).unwrap();
        assert_eq!(q, Question { question: "Which one?".into(), options: vec!["Rust".into(), "Go".into()] });
        let open = Question::parse(&json!({"question": "Why?"}).to_string()).unwrap();
        assert!(open.options.is_empty(), "options are optional");
    }

    #[test]
    fn a_bad_question_says_what_to_fix() {
        assert!(Question::parse("nope").unwrap_err().contains("aren't JSON"));
        assert!(Question::parse(r#"{"question": " "}"#).unwrap_err().contains("`question`"));
        assert!(Question::parse(r#"{"question": "a", "options": "b"}"#).unwrap_err().contains("list of texts"));
        assert!(Question::parse(r#"{"question": "a", "options": [""]}"#).unwrap_err().contains("each option"));
        let many = json!({"question": "a", "options": ["1", "2", "3", "4", "5", "6", "7"]}).to_string();
        assert!(Question::parse(&many).unwrap_err().contains("at most 6 options"));
        let long = json!({"question": "x".repeat(MAX_QUESTION_CHARS + 1)}).to_string();
        assert!(Question::parse(&long).unwrap_err().contains("at most"));
    }

    #[test]
    fn the_answer_goes_back_bounded_and_reads_from_the_result() {
        let result = Reply::Answer(" Rust \n".into()).result();
        assert_eq!(Reply::answer_in(&result), Some("Rust"));
        let long = Reply::Answer("y".repeat(MAX_ANSWER_CHARS + 10)).result();
        assert_eq!(Reply::answer_in(&long).map(|a| a.chars().count()), Some(MAX_ANSWER_CHARS));
        assert_eq!(Reply::answer_in(&Reply::Skipped.result()), None);
    }
}
