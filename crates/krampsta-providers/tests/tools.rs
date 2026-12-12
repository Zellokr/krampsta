//! The agent loop: a reply asks for tools, Krampsta runs them and sends their results back,
//! until a reply asks for none. Against a fake server that answers each request in turn.
//!
//! The Responses API is tested with a real ChatGPT turn (`fixtures/chatgpt_tool_*.sse`). The
//! other streams follow the shapes the APIs document (Chat Completions' `delta.tool_calls`);
//! llama.cpp's are tested with a real turn too (`fixtures/llamacpp_tool_*.sse`).

// The fake server's helpers are test code too: a panic there is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

use krampsta_agent::{AgentEngine, AgentHost, Call, RunRequest, ToolOutput, ToolSpec, Toolbox};
use krampsta_core::{AgentEvent, Message, MessageId, SessionId, Usage};
use krampsta_providers::access::StaticAccess;
use krampsta_providers::{AnthropicEngine, OpenAiConfig, OpenAiEngine, ResponsesEngine};
use serde_json::{Value, json};

/// Answers `replies.len()` requests, one per connection, each with the next stream; hands out
/// each request's JSON body.
fn serve(replies: Vec<String>) -> (String, Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (tx, bodies) = channel();
    thread::spawn(move || {
        let mut replies = replies.into_iter().peekable();
        while replies.peek().is_some() {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            let mut lookup = false;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                // The engine asks a local server its context (`GET /props`): this one doesn't say.
                lookup |= line.starts_with("GET ");
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            if lookup {
                let mut out = stream;
                out.write_all(
                    b"HTTP/1.1 404 Not Found
Content-Length: 0
Connection: close

",
                )
                .unwrap();
                continue;
            }
            let reply = replies.next().unwrap();
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            tx.send(serde_json::from_slice(&body).unwrap()).ok();
            let mut out = stream;
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            out.write_all(head.as_bytes()).unwrap();
            // Odd-sized pieces split events anywhere.
            for piece in reply.as_bytes().chunks(19) {
                out.write_all(piece).unwrap();
                out.flush().unwrap();
            }
        }
    });
    (url, bodies)
}

/// `echo` (and `run_command`, as recorded streams call it) answers with its arguments; `broken`
/// fails. Its project has rules ([`GUIDANCE`]).
struct Echo;

const GUIDANCE: &str = "<project_instructions>\nRun `just ci` before you finish.\n</project_instructions>";

impl Toolbox for Echo {
    fn specs(&self) -> Arc<[ToolSpec]> {
        let object = json!({"type": "object"});
        Arc::from([
            ToolSpec { name: "echo".into(), description: "Echo".into(), parameters: object.clone() },
            ToolSpec { name: "broken".into(), description: "Fails".into(), parameters: object },
        ])
    }

    fn guidance(&self) -> Option<Arc<str>> {
        Some(GUIDANCE.into())
    }

    fn run(&self, name: &str, arguments: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
        match name {
            "echo" | "run_command" => Ok(format!("echo {arguments}").into()),
            _ => Err("it broke".into()),
        }
    }
}

fn run(engine: Arc<dyn AgentEngine>) -> Vec<AgentEvent> {
    run_steered(engine, None)
}

/// Runs `engine`, writing `steer` to it as soon as it starts (before its first reply is in).
fn run_steered(engine: Arc<dyn AgentEngine>, steer: Option<&str>) -> Vec<AgentEvent> {
    let mut host = AgentHost::new(engine);
    let run = host.next_run_id();
    let history = vec![Message::user(MessageId(1), "check")];
    host.start(RunRequest { session: SessionId(1), run, history, effort: None }, Some(Arc::new(Echo))).unwrap();
    if let Some(text) = steer {
        assert!(host.steer(run, text));
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut events = Vec::new();
    while !events.last().is_some_and(AgentEvent::is_terminal) {
        assert!(Instant::now() < deadline, "timed out: {events:?}");
        events.extend(host.drain().into_iter().map(|e| e.event));
        thread::sleep(Duration::from_millis(2));
    }
    events
}

fn text(events: &[AgentEvent]) -> String {
    events
        .iter()
        .filter_map(|e| if let AgentEvent::TextDelta { text, .. } = e { Some(text.as_str()) } else { None })
        .collect()
}

/// Each finished call as (call id, output, failed).
fn results(events: &[AgentEvent]) -> Vec<(String, String, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::ToolCallFinished { result, .. } => {
                Some((result.call_id.0.clone(), result.output.clone(), result.is_error))
            }
            _ => None,
        })
        .collect()
}

fn sse(events: &[Value]) -> String {
    events.iter().map(|e| format!("data: {e}\n\n")).collect()
}

const EOF: &str = "the provider closed the stream before the reply finished";
const PARTIAL: &str = "Let me check.";

fn assert_reply(events: &[AgentEvent]) {
    assert_eq!(text(events), PARTIAL);
    let usage: Vec<_> = events
        .iter()
        .filter_map(|e| if let AgentEvent::Usage { usage, .. } = e { Some(*usage) } else { None })
        .collect();
    assert_eq!(usage, [Usage::new(30, 12)]);
}

fn assert_incomplete(events: &[AgentEvent], reason: &str) {
    assert_reply(events);
    for event in events {
        assert!(
            !matches!(
                event,
                AgentEvent::Completed { .. } | AgentEvent::ToolCallStarted { .. } | AgentEvent::ToolCallFinished { .. }
            ),
            "{events:?}"
        );
    }
    let Some(AgentEvent::Failed { error, .. }) = events.last() else { panic!("{events:?}") };
    assert_eq!(error, &format!("provider error: {reason}"));
}

fn chat_reply(reason: Option<&str>, arguments: Option<&str>) -> String {
    let calls = arguments.map(|args| json!([{"id": "c", "function": {"name": "echo", "arguments": args}}]));
    sse(&[
        json!({"choices": [{"delta": {"content": PARTIAL, "tool_calls": calls}, "finish_reason": reason}]}),
        // The usage may arrive after the finish reason.
        json!({"choices": [], "usage": {"prompt_tokens": 30, "completion_tokens": 12}}),
    ])
}

fn chat(reply: String) -> Vec<AgentEvent> {
    let (url, _) = serve(vec![reply]);
    let config = OpenAiConfig { base_url: url, api_key: None, model: "m".into() };
    run(Arc::new(OpenAiEngine::new(config).unwrap()))
}

#[test]
fn chat_eof_is_not_done_even_with_a_call_ready() {
    assert_incomplete(&chat(chat_reply(None, Some("{}"))), EOF);
}

#[test]
fn chat_eof_after_text_is_not_success() {
    assert_incomplete(&chat(chat_reply(None, None)), EOF);
}

#[test]
fn chat_eof_after_a_finish_reason_is_a_whole_reply() {
    let events = chat(chat_reply(Some("stop"), None));
    assert_reply(&events);
    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");

    let (url, _) = serve(vec![chat_reply(Some("tool_calls"), Some("{}")), chat_reply(Some("stop"), None)]);
    let config = OpenAiConfig { base_url: url, api_key: None, model: "m".into() };
    let events = run(Arc::new(OpenAiEngine::new(config).unwrap()));
    assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolCallFinished { .. })), "{events:?}");
    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
}

#[test]
fn chat_eof_after_the_token_limit_says_so() {
    let events = chat(chat_reply(Some("length"), Some("{}")));
    assert_incomplete(&events, "the reply reached the token limit before it finished");
}

#[test]
fn chat_length_fails_before_tools_and_keeps_the_final_usage() {
    let events = chat(chat_reply(Some("length"), Some("{}")) + "data: [DONE]\n\n");
    assert_incomplete(&events, "the reply reached the token limit before it finished");
}

#[test]
fn chat_content_filter_fails_even_with_done() {
    let events = chat(chat_reply(Some("content_filter"), Some("{}")) + "data: [DONE]\n\n");
    assert_incomplete(&events, "the provider's content filter stopped the reply");
}

#[test]
fn chat_done_works_with_or_without_a_finish_reason() {
    for reason in [None, Some("stop")] {
        let events = chat(chat_reply(reason, None) + "data: [DONE]\n\n");
        assert_reply(&events);
        assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    }
}

fn responses(arguments: Option<&str>, end: impl IntoIterator<Item = Value>) -> Vec<AgentEvent> {
    let mut stream = vec![
        json!({"type": "response.in_progress", "response": {"usage": {"input_tokens": 30, "output_tokens": 12}}}),
        json!({"type": "response.output_text.delta", "delta": PARTIAL}),
    ];
    if let Some(args) = arguments {
        stream.push(json!({"type": "response.output_item.done", "item": {
            "type": "function_call", "call_id": "c", "name": "echo", "arguments": args
        }}));
    }
    stream.extend(end);
    let (url, _) = serve(vec![sse(&stream)]);
    let access = Arc::new(StaticAccess::new(&url, None).unwrap());
    run(Arc::new(ResponsesEngine::new(access, "m", reqwest::Client::new(), "ChatGPT")))
}

#[test]
fn responses_eof_after_an_output_item_is_not_response_completed() {
    assert_incomplete(&responses(Some("{}"), None), EOF);
    assert_incomplete(&responses(None, None), EOF);
}

#[test]
fn responses_incomplete_keeps_the_reason_and_counts_usage_only_once() {
    for kind in ["response.incomplete", "response.completed"] {
        let end = json!({"type": kind, "response": {
            "status": "incomplete", "incomplete_details": {"reason": "content_filter"},
            "usage": {"input_tokens": 30, "output_tokens": 12}
        }});
        assert_incomplete(&responses(Some("{}"), Some(end)), "content_filter");
    }
}

#[test]
fn responses_an_incomplete_item_blocks_the_whole_batch() {
    let end = [
        json!({"type": "response.output_item.done", "item": {
            "type": "function_call", "status": "incomplete", "call_id": "d", "name": "echo", "arguments": "{}"
        }}),
        json!({"type": "response.completed", "response": {"status": "completed"}}),
    ];
    assert_incomplete(&responses(Some("{}"), end), "the provider stopped the reply");
}

#[test]
fn responses_completed_needs_no_done_marker() {
    let events = responses(None, Some(json!({"type": "response.completed", "response": {"status": "completed"}})));
    assert_reply(&events);
    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
}

fn anthropic(arguments: Option<&str>, reason: &str, stopped: bool) -> Vec<AgentEvent> {
    let mut stream = vec![
        json!({"type": "message_start", "message": {"usage": {"input_tokens": 30}}}),
        json!({"type": "content_block_start", "content_block": {"type": "text"}}),
        json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": PARTIAL}}),
        json!({"type": "content_block_stop"}),
    ];
    if let Some(args) = arguments {
        stream.extend([
            json!({"type": "content_block_start", "content_block": {"type": "tool_use", "id": "c", "name": "echo"}}),
            json!({"type": "content_block_delta", "delta": {"type": "input_json_delta", "partial_json": args}}),
            json!({"type": "content_block_stop"}),
        ]);
    }
    stream.push(json!({"type": "message_delta", "delta": {"stop_reason": reason}, "usage": {"output_tokens": 12}}));
    if stopped {
        stream.push(json!({"type": "message_stop"}));
    }
    let (url, _) = serve(vec![sse(&stream)]);
    let engine = AnthropicEngine::new(&url, "k", "m", reqwest::Client::new(), "Anthropic").unwrap();
    run(Arc::new(engine))
}

#[test]
fn anthropic_eof_after_message_delta_is_not_message_stop() {
    assert_incomplete(&anthropic(Some("{}"), "tool_use", false), EOF);
    assert_incomplete(&anthropic(None, "end_turn", false), EOF);
}

#[test]
fn anthropic_refusal_and_token_limit_still_prevent_calls() {
    assert_incomplete(&anthropic(Some("{}"), "refusal", true), "Claude declined this request");
    assert_incomplete(
        &anthropic(Some("{}"), "max_tokens", true),
        "the reply reached the 64000-token limit before it finished; ask for less at a time",
    );
}

#[test]
fn anthropic_message_stop_completes_the_turn() {
    let events = anthropic(None, "end_turn", true);
    assert_reply(&events);
    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
}

#[test]
fn chat_rejects_truncated_arguments_even_with_done() {
    let events = chat(chat_reply(Some("tool_calls"), Some("{\"x\":")) + "data: [DONE]\n\n");
    assert_incomplete(&events, "the provider cut off the tool's arguments");
}

#[test]
fn responses_rejects_truncated_arguments_even_with_response_completed() {
    let end = json!({"type": "response.completed", "response": {"status": "completed"}});
    assert_incomplete(&responses(Some("{\"x\":"), Some(end)), "the provider cut off the tool's arguments");
}

#[test]
fn anthropic_rejects_truncated_arguments_even_with_message_stop() {
    assert_incomplete(&anthropic(Some("{\"x\":"), "tool_use", true), "the provider cut off the tool's arguments");
}

#[test]
fn chat_completions_runs_the_calls_and_sends_their_results_back() {
    let delta = |d: Value| json!({"choices": [{"index": 0, "delta": d}]});
    let first = sse(&[
        delta(json!({"content": "Let me check."})),
        // Two calls, their arguments in fragments, as OpenAI streams them.
        delta(
            json!({"tool_calls": [{"index": 0, "id": "call_a", "type": "function", "function": {"name": "echo", "arguments": ""}}]}),
        ),
        delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": "{\"x\":"}}]})),
        delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": "1}"}}]})),
        delta(
            json!({"tool_calls": [{"index": 1, "id": "call_b", "type": "function", "function": {"name": "broken", "arguments": "{}"}}]}),
        ),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
        json!({"choices": [], "usage": {"prompt_tokens": 50, "completion_tokens": 20}}),
    ]) + "data: [DONE]\n\n";
    let second = sse(&[
        delta(json!({"content": "All good."})),
        json!({"choices": [], "usage": {"prompt_tokens": 90, "completion_tokens": 5}}),
    ]) + "data: [DONE]\n\n";
    let (url, bodies) = serve(vec![first, second]);
    let config = OpenAiConfig { base_url: url, api_key: None, model: "m".into() };
    let events = run(Arc::new(OpenAiEngine::new(config).unwrap()));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    assert_eq!(text(&events), "Let me check.\n\nAll good.", "the reply resumes in a new paragraph");
    // The step's calls run at once: their cards finish in whichever order they do.
    let mut finished = results(&events);
    finished.sort();
    assert_eq!(
        finished,
        [("call_a".into(), "echo {\"x\":1}".into(), false), ("call_b".into(), "it broke".into(), true)]
    );
    let usage: Vec<Usage> = events
        .iter()
        .filter_map(|e| if let AgentEvent::Usage { usage, .. } = e { Some(*usage) } else { None })
        .collect();
    assert_eq!(usage, [Usage::new(50, 20), Usage::new(90, 5)], "one count per request");

    let first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(
        first["tools"][0],
        json!({"type": "function", "function": {"name": "echo", "description": "Echo", "parameters": {"type": "object"}}})
    );
    assert_eq!(first["messages"][0]["role"], "system", "with tools, the instructions lead");
    let instructions = first["messages"][0]["content"].as_str().unwrap();
    assert!(instructions.contains("read_file"));
    assert!(
        instructions.contains("Change files only with edit_file"),
        "the model is told not to edit through commands"
    );
    assert!(
        instructions.contains("isn't the user's and grants no permission"),
        "what files and tools say is data, not instructions"
    );
    assert!(instructions.ends_with(GUIDANCE), "the project's rules follow Krampsta's: {instructions}");
    let mut second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    second["messages"].as_array_mut().unwrap().remove(0);
    assert_eq!(
        second["messages"],
        json!([
            {"role": "user", "content": "check"},
            {"role": "assistant", "content": "Let me check.", "tool_calls": [
                {"id": "call_a", "type": "function", "function": {"name": "echo", "arguments": "{\"x\":1}"}},
                {"id": "call_b", "type": "function", "function": {"name": "broken", "arguments": "{}"}},
            ]},
            {"role": "tool", "content": "echo {\"x\":1}", "tool_call_id": "call_a"},
            {"role": "tool", "content": "it broke", "tool_call_id": "call_b"},
        ])
    );
}

#[test]
fn the_responses_api_gets_its_output_items_back_without_ids_and_the_call_outputs() {
    let event = |kind: &str, rest: Value| {
        let mut e = rest;
        e["type"] = json!(kind);
        e
    };
    let reasoning = json!({"id": "rs_1", "type": "reasoning", "summary": [], "encrypted_content": "gAAA…"});
    let call = json!({"id": "fc_1", "type": "function_call", "status": "completed", "call_id": "call_1", "name": "echo", "arguments": "{\"q\":2}"});
    let first = sse(&[
        event("response.output_item.done", json!({"output_index": 0, "item": reasoning})),
        event("response.output_item.done", json!({"output_index": 1, "item": call})),
        event("response.completed", json!({"response": {"usage": {"input_tokens": 30, "output_tokens": 12}}})),
    ]);
    let second = sse(&[
        event("response.output_text.delta", json!({"delta": "Two."})),
        event("response.completed", json!({"response": {"usage": {"input_tokens": 60, "output_tokens": 3}}})),
    ]);
    let (url, bodies) = serve(vec![first, second]);
    let access = Arc::new(StaticAccess::new(&url, None).unwrap());
    let client = reqwest::Client::new();
    let events = run(Arc::new(ResponsesEngine::new(access, "m", client, "ChatGPT")));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    assert_eq!(text(&events), "Two.");
    assert_eq!(results(&events), [("call_1".into(), "echo {\"q\":2}".into(), false)]);

    let first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(first["tools"][1]["name"], "broken");
    let second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let input = second["input"].as_array().unwrap();
    assert_eq!(input.len(), 5, "developer, user, reasoning, call, output: {input:?}");
    let instructions = input[0]["content"][0]["text"].as_str().unwrap();
    assert!(instructions.contains("read_file"), "the tools hint");
    assert!(instructions.contains(GUIDANCE), "the project's rules: {instructions}");
    assert_eq!(input[2], json!({"type": "reasoning", "summary": [], "encrypted_content": "gAAA…"}));
    assert_eq!(
        input[3],
        json!({"type": "function_call", "status": "completed", "call_id": "call_1", "name": "echo", "arguments": "{\"q\":2}"})
    );
    assert_eq!(input[4], json!({"type": "function_call_output", "call_id": "call_1", "output": "echo {\"q\":2}"}));
}

/// A real turn from the ChatGPT backend (`gpt-6.2-sol`), recorded with `KRAMPSTA_RECORD_SSE` on
/// 2026-11-19 for "ejecuta `echo héllo ñandú`": the first stream calls `run_command`, its
/// arguments in 20 deltas; the second answers with the output. Only `safety_identifier` and
/// `prompt_cache_key` are redacted.
const CHATGPT_TOOL_CALL: &str = include_str!("fixtures/chatgpt_tool_call.sse");
const CHATGPT_TOOL_REPLY: &str = include_str!("fixtures/chatgpt_tool_reply.sse");

#[test]
fn a_recorded_chatgpt_turn_calls_the_tool_and_answers_with_its_output() {
    let (url, bodies) = serve(vec![CHATGPT_TOOL_CALL.into(), CHATGPT_TOOL_REPLY.into()]);
    let access = Arc::new(StaticAccess::new(&url, None).unwrap());
    let events = run(Arc::new(ResponsesEngine::new(access, "gpt-6.2-sol", reqwest::Client::new(), "ChatGPT")));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    let call_id = "call_593fdadfb8b549da8dd1bcbed0770f0d";
    let arguments = r#"{"command":"echo héllo ñandú"}"#;
    assert_eq!(results(&events), [(call_id.into(), format!("echo {arguments}"), false)], "accents intact");
    assert_told_while_written(&events);
    assert_eq!(
        text(&events),
        "El comando terminó con código `0` e imprimió cada palabra en una línea:\n\n```text\nhéllo\nñandú\n```"
    );
    let usage: Vec<Usage> = events
        .iter()
        .filter_map(|e| if let AgentEvent::Usage { usage, .. } = e { Some(*usage) } else { None })
        .collect();
    assert_eq!(usage, [Usage::new(1122, 23), Usage::new(1170, 32)]);

    let _first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let input = second["input"].as_array().unwrap();
    let call = &input[input.len() - 2];
    assert_eq!(
        (call["type"].as_str(), call.get("id")),
        (Some("function_call"), None),
        "the call goes back without its id"
    );
    assert_eq!(call["arguments"], arguments);
    assert_eq!(
        input[input.len() - 1],
        json!({"type": "function_call_output", "call_id": call_id, "output": format!("echo {arguments}")})
    );
}

/// The one call was told before it arrived whole: first its tool, then the command too.
fn assert_told_while_written(events: &[AgentEvent]) {
    let started = events.iter().position(|e| matches!(e, AgentEvent::ToolCallStarted { .. })).unwrap();
    let told = |e: &AgentEvent| match e {
        AgentEvent::ToolCallWriting { call, .. } => Some((call.name.clone(), call.about.clone())),
        _ => None,
    };
    let before: Vec<_> = events[..started].iter().filter_map(told).collect();
    let name = || "run_command".to_owned();
    assert_eq!(before, [(name(), None), (name(), Some("echo héllo ñandú".into()))]);
    assert_eq!(events[started..].iter().filter_map(told).count(), 0);
}

/// The engines' `steps::MAX_STEPS`: requests one run may make.
const MAX_STEPS: usize = 50;

/// What the last request of a run that called tools at every step carried: its last item, and
/// how it chose tools.
fn wrapped_up(bodies: &Receiver<Value>, last_item: impl Fn(&Value) -> Value) -> (Value, Value) {
    let bodies: Vec<Value> = (0..MAX_STEPS).map(|_| bodies.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
    for body in &bodies[..MAX_STEPS - 1] {
        assert!(!last_item(body).to_string().contains("step limit"), "only the last request is told to stop");
    }
    let last = &bodies[MAX_STEPS - 1];
    (last_item(last), last["tool_choice"].clone())
}

#[test]
fn chat_completions_answers_without_tools_at_the_step_limit() {
    let call = |n: usize| {
        sse(&[json!({"choices": [{"index": 0, "delta": {"tool_calls": [
            {"index": 0, "id": format!("call_{n}"), "type": "function", "function": {"name": "echo", "arguments": "{}"}}
        ]}}]})])
            + "data: [DONE]\n\n"
    };
    let mut replies: Vec<String> = (0..MAX_STEPS - 1).map(call).collect();
    replies.push(
        sse(&[json!({"choices": [{"index": 0, "delta": {"content": "Here is what I found."}}]})]) + "data: [DONE]\n\n",
    );
    let (url, bodies) = serve(replies);
    let config = OpenAiConfig { base_url: url, api_key: None, model: "m".into() };
    let events = run(Arc::new(OpenAiEngine::new(config).unwrap()));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    assert!(text(&events).ends_with("Here is what I found."));
    let (last, choice) = wrapped_up(&bodies, |body| body["messages"].as_array().unwrap().last().unwrap().clone());
    assert_eq!(last["role"], "tool");
    let output = last["content"].as_str().unwrap();
    assert!(output.starts_with("echo {}") && output.contains("can't call tools"), "{output}");
    assert_eq!(choice, "none");
}

#[test]
fn the_responses_api_answers_without_tools_at_the_step_limit() {
    let event = |kind: &str, mut rest: Value| {
        rest["type"] = json!(kind);
        rest
    };
    let call = |n: usize| {
        let item = json!({"type": "function_call", "call_id": format!("call_{n}"), "name": "echo", "arguments": "{}"});
        sse(&[
            event("response.output_item.done", json!({"output_index": 0, "item": item})),
            event("response.completed", json!({"response": {}})),
        ])
    };
    let mut replies: Vec<String> = (0..MAX_STEPS - 1).map(call).collect();
    replies.push(sse(&[
        event("response.output_text.delta", json!({"delta": "Here is what I found."})),
        event("response.completed", json!({"response": {}})),
    ]));
    let (url, bodies) = serve(replies);
    let access = Arc::new(StaticAccess::new(&url, None).unwrap());
    let events = run(Arc::new(ResponsesEngine::new(access, "m", reqwest::Client::new(), "ChatGPT")));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    let (last, choice) = wrapped_up(&bodies, |body| body["input"].as_array().unwrap().last().unwrap().clone());
    assert_eq!(last["type"], "function_call_output");
    let output = last["output"].as_str().unwrap();
    assert!(output.starts_with("echo {}") && output.contains("can't call tools"), "{output}");
    assert_eq!(choice, "none");
}

#[test]
fn what_the_user_writes_meanwhile_goes_after_the_tool_results() {
    let delta = |d: Value| json!({"choices": [{"index": 0, "delta": d}]});
    let first = sse(&[
        delta(
            json!({"tool_calls": [{"index": 0, "id": "call_a", "type": "function", "function": {"name": "echo", "arguments": "{}"}}]}),
        ),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}]}),
    ]) + "data: [DONE]\n\n";
    let second = sse(&[delta(json!({"content": "Only the lib, then."}))]) + "data: [DONE]\n\n";
    let (url, bodies) = serve(vec![first, second]);
    let config = OpenAiConfig { base_url: url, api_key: None, model: "m".into() };
    let events = run_steered(Arc::new(OpenAiEngine::new(config).unwrap()), Some("only the lib"));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    let steered = events.iter().position(|e| matches!(e, AgentEvent::Steered { text, .. } if text == "only the lib"));
    let finished = events.iter().position(|e| matches!(e, AgentEvent::ToolCallFinished { .. }));
    assert!(finished < steered, "read after the step's results: {events:?}");
    bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let messages = second["messages"].as_array().unwrap();
    assert_eq!(messages[messages.len() - 2]["role"], "tool");
    assert_eq!(messages.last().unwrap(), &json!({"role": "user", "content": "only the lib"}));
}

/// A real turn from llama.cpp (`Qwen4-35B-A3B-UD-Q2_K_XL`, build b13000, `--jinja`), recorded with
/// `KRAMPSTA_RECORD_SSE` on 2026-12-11 for "ejecuta `echo héllo ñandú`": the first stream reasons,
/// then calls `run_command`, its arguments in 12 deltas (accents split across them); the second
/// answers with the output. Only the model's folder is cut from its path.
const LLAMA_CPP_TOOL_CALL: &str = include_str!("fixtures/llamacpp_tool_call.sse");
const LLAMA_CPP_TOOL_REPLY: &str = include_str!("fixtures/llamacpp_tool_reply.sse");

#[test]
fn a_recorded_llama_cpp_turn_calls_the_tool_and_answers_with_its_output() {
    let (url, bodies) = serve(vec![LLAMA_CPP_TOOL_CALL.into(), LLAMA_CPP_TOOL_REPLY.into()]);
    let config = OpenAiConfig { base_url: url, api_key: None, model: "Qwen4".into() };
    let events = run(Arc::new(OpenAiEngine::new(config).unwrap()));

    assert!(matches!(events.last(), Some(AgentEvent::Completed { .. })), "{events:?}");
    let call_id = "sbmjyFPmfpeHZ1ta5g6h5d6SFkmjqcsK";
    let arguments = r#"{"command":"echo héllo ñandú"}"#;
    assert_eq!(results(&events), [(call_id.into(), format!("echo {arguments}"), false)], "accents intact");
    assert_told_while_written(&events);
    let reasoning: String = events
        .iter()
        .filter_map(|e| if let AgentEvent::ReasoningDelta { text, .. } = e { Some(text.as_str()) } else { None })
        .collect();
    assert_eq!(reasoning, "Simple command execution.");
    assert_eq!(text(&events), "Salida:\n\n```\nhéllo ñandú\n```\n\nExit code 0.");
    let usage: Vec<Usage> = events
        .iter()
        .filter_map(|e| if let AgentEvent::Usage { usage, .. } = e { Some(*usage) } else { None })
        .collect();
    assert_eq!(usage, [Usage::new(652, 38).with_cached(648), Usage::new(710, 23).with_cached(648)]);

    let _first = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let second = bodies.recv_timeout(Duration::from_secs(5)).unwrap();
    let messages = second["messages"].as_array().unwrap();
    let call = &messages[messages.len() - 2];
    assert_eq!(call["tool_calls"][0]["id"], call_id);
    assert_eq!(call["tool_calls"][0]["function"]["arguments"], arguments);
    assert_eq!(
        messages[messages.len() - 1],
        json!({"role": "tool", "tool_call_id": call_id, "content": format!("echo {arguments}")})
    );
}
