//! A run that grows past the model's context is summed up and goes on: before a request that
//! would come near the window llama.cpp reports (`GET /props`), or after the server refuses one
//! as too long. Against a fake server that answers each request in turn.

// The fake server's helpers are test code too: a panic there is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use krampsta_agent::{AgentEngine, AgentError, Call, RunContext, RunRequest, ToolOutput, ToolSpec, Toolbox, compact};
use krampsta_core::{AgentEvent, Message, MessageId, RunId, SessionId};
use krampsta_providers::{OpenAiConfig, OpenAiEngine};
use serde_json::{Value, json};

/// A reply to one chat request: its status and body.
type Reply = (u16, String);

/// Answers `GET /props` with `n_ctx` (404 without), and each chat request with the next reply;
/// hands out each chat request's JSON body.
fn serve(n_ctx: Option<u64>, replies: Vec<Reply>) -> (String, Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (tx, bodies) = channel();
    thread::spawn(move || {
        let mut replies = replies.into_iter().peekable();
        while replies.peek().is_some() {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut length, mut props) = (0, false);
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                props |= line.starts_with("GET /props ");
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if line == "\r\n" || line.is_empty() {
                    break;
                }
            }
            let mut out = stream;
            if props {
                let (status, body) = match n_ctx {
                    Some(n) => ("200 OK", json!({"default_generation_settings": {"n_ctx": n}}).to_string()),
                    None => ("404 Not Found", String::new()),
                };
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                out.write_all((head + &body).as_bytes()).unwrap();
                continue;
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            tx.send(serde_json::from_slice(&body).unwrap()).ok();
            let (status, reply) = replies.next().unwrap();
            let kind = if status == 200 { "text/event-stream" } else { "application/json" };
            let head = format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nConnection: close\r\n\r\n");
            out.write_all((head + &reply).as_bytes()).unwrap();
        }
    });
    (url, bodies)
}

/// One `look` tool that answers "looked".
struct Look;

impl Toolbox for Look {
    fn specs(&self) -> Arc<[ToolSpec]> {
        Arc::from([ToolSpec { name: "look".into(), description: "Look".into(), parameters: json!({"type": "object"}) }])
    }
    fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
        Ok(String::from("looked").into())
    }
}

const PROMPT: MessageId = MessageId(7);

/// Runs "check" with tools against `url`: the run's result and its events.
fn run(url: String) -> (Result<(), AgentError>, Vec<AgentEvent>) {
    let config = OpenAiConfig { base_url: url, api_key: None, model: "m".into() };
    let engine: Arc<dyn AgentEngine> = Arc::new(OpenAiEngine::new(config).unwrap());
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let (ctx, events) = RunContext::detached(Some(Arc::new(Look)));
    let history = vec![Message::user(PROMPT, "check")];
    let request = RunRequest { session: SessionId(1), run: RunId(1), history, effort: None };
    let result = runtime.block_on(engine.run(request, ctx));
    (result, events.try_iter().map(|e| e.event).collect())
}

fn ok(events: &[Value]) -> Reply {
    (200, events.iter().map(|e| format!("data: {e}\n\n")).collect::<String>() + "data: [DONE]\n\n")
}

/// A step that calls `look` (as call `id`) and counts `prompt` tokens read.
fn look(id: &str, prompt: u64) -> Reply {
    ok(&[
        json!({"choices": [{"index": 0, "delta": {"tool_calls": [
            {"index": 0, "id": id, "type": "function", "function": {"name": "look", "arguments": "{}"}}
        ]}}]}),
        json!({"choices": [], "usage": {"prompt_tokens": prompt, "completion_tokens": 20}}),
    ])
}

fn says(text: &str) -> Reply {
    ok(&[json!({"choices": [{"index": 0, "delta": {"content": text}}]})])
}

fn summaries(events: &[AgentEvent]) -> Vec<(String, MessageId)> {
    events
        .iter()
        .filter_map(|e| match e {
            AgentEvent::Compacted { summary, before, .. } => Some((summary.clone(), *before)),
            _ => None,
        })
        .collect()
}

fn next(bodies: &Receiver<Value>) -> Value {
    bodies.recv_timeout(Duration::from_secs(5)).unwrap()
}

fn is_summary_request(body: &Value) -> bool {
    body["messages"][0]["content"] == compact::SUMMARY_PROMPT && body["tools"].is_null()
}

#[test]
fn a_run_near_the_window_llama_cpp_reports_is_summed_up_before_it_overflows() {
    let replies = vec![look("call_1", 300), look("call_2", 900), says("RUN SO FAR"), says("Done.")];
    let (url, bodies) = serve(Some(1000), replies);
    let (result, events) = run(url);
    assert_eq!(result, Ok(()));

    let (first, second, summary, last) = (next(&bodies), next(&bodies), next(&bodies), next(&bodies));
    assert!(!is_summary_request(&first) && !is_summary_request(&second));
    assert!(is_summary_request(&summary), "900 of 1000 tokens: summed up before the third request");
    let transcript = summary["messages"][1]["content"].as_str().unwrap();
    // The request first, whole whatever is cut; then the steps, between markers.
    assert!(transcript.starts_with("<conversation>\nThe request this run is for:\ncheck\n\n"), "{transcript}");
    assert!(transcript.contains("Tool call: look {}") && transcript.contains("</conversation>"), "{transcript}");
    assert_eq!(summaries(&events), [("RUN SO FAR".to_owned(), PROMPT)], "the chat shows it before the prompt");

    // Instructions, the request with what was done for it after it, and the last step as it was:
    // with the summary before the request, a model started the request over.
    let messages = last["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool"]);
    let prompt = messages[1]["content"].as_str().unwrap();
    assert!(prompt.starts_with("check\n\n[Krampsta: the context filled up partway"), "{prompt}");
    assert!(prompt.ends_with("]\n\nRUN SO FAR"), "{prompt}");
    assert_eq!(messages[2]["tool_calls"][0]["id"], "call_2");
    assert!(!last.to_string().contains("call_1"), "the first step is in the summary only");
}

#[test]
fn a_second_summary_replaces_the_first_after_the_request() {
    let replies = vec![
        look("call_1", 300),
        look("call_2", 900),
        says("FIRST"),
        look("call_3", 300),
        look("call_4", 900),
        says("SECOND"),
        says("Done."),
    ];
    let (url, bodies) = serve(Some(1000), replies);
    let (result, events) = run(url);
    assert_eq!(result, Ok(()));
    let bodies: Vec<Value> = (0..7).map(|_| next(&bodies)).collect();
    let second = &bodies[5];
    assert!(is_summary_request(second));
    let transcript = second["messages"][1]["content"].as_str().unwrap();
    assert!(transcript.contains("The request this run is for:\ncheck\n\n"), "{transcript}");
    assert!(transcript.contains("Earlier summary: FIRST"), "the first summary goes into the second: {transcript}");
    assert!(!transcript.contains("[Krampsta: the context filled up"), "{transcript}");
    let prompt = bodies[6]["messages"][1]["content"].as_str().unwrap();
    assert!(prompt.starts_with("check\n\n[Krampsta:") && prompt.ends_with("SECOND"), "{prompt}");
    assert_eq!(prompt.matches("[Krampsta:").count(), 1, "one note, the newest summary: {prompt}");
    assert_eq!(summaries(&events).len(), 2);
}

const TOO_LONG: &str = r#"{"error":{"code":400,"message":"request (80024 tokens) exceeds the available context size (65536 tokens), try increasing it","type":"exceed_context_size_error","n_prompt_tokens":80024,"n_ctx":65536}}"#;

#[test]
fn a_request_the_server_refuses_as_too_long_is_summed_up_and_sent_again() {
    let replies = vec![look("call_1", 0), (400, TOO_LONG.into()), says("RUN SO FAR"), says("Done.")];
    let (url, bodies) = serve(None, replies);
    let (result, events) = run(url);
    assert_eq!(result, Ok(()));

    let (_, refused, summary, again) = (next(&bodies), next(&bodies), next(&bodies), next(&bodies));
    assert!(!is_summary_request(&refused));
    assert!(is_summary_request(&summary));
    assert_eq!(summaries(&events).len(), 1);
    // All the run did was that step: it goes in the summary too.
    let roles: Vec<&str> = again["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user"], "the summary goes in the request's message");
}

#[test]
fn without_anything_to_sum_up_the_refusal_stands() {
    let (url, _bodies) = serve(None, vec![(400, TOO_LONG.into())]);
    let (result, events) = run(url);
    assert!(matches!(result, Err(AgentError::ContextFull { limit: Some(65536), .. })), "{result:?}");
    assert!(summaries(&events).is_empty());
}

#[test]
fn a_summary_that_fails_mid_run_is_told_without_saying_turns_were_lost() {
    // The summary request is refused; the next one goes out whole and the run ends.
    let refused = (500, r#"{"error":{"message":"the summary model is busy"}}"#.to_owned());
    let replies = vec![look("call_1", 300), look("call_2", 900), refused, says("Done.")];
    let (url, bodies) = serve(Some(1000), replies);
    let (result, events) = run(url);
    assert_eq!(result, Ok(()));

    let (_, _, summary, last) = (next(&bodies), next(&bodies), next(&bodies), next(&bodies));
    assert!(is_summary_request(&summary));
    assert!(last.to_string().contains("call_1"), "nothing was left out of the next request");
    let told: Vec<bool> = events
        .iter()
        .filter_map(|e| if let AgentEvent::NotSummarized { trimmed, .. } = e { Some(*trimmed) } else { None })
        .collect();
    assert_eq!(told, [false], "told once, as a summary that failed, not as turns lost");
    assert!(summaries(&events).is_empty());
}
