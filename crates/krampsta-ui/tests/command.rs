#![allow(clippy::unwrap_used, clippy::expect_used)]

//! `!command` in the composer: the user runs a command themselves, with no model and no
//! question asked, and its output stays in the conversation for the agent.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use krampsta_agent::{Access, Approval, MockCatalog, OpenedProject};
use krampsta_core::{AgentStatus, MessageRole, SessionId};
use krampsta_ui::{KrampstaApp, app};
use rune::{Env, Runtime};

/// Runs no process: records each command, prints a line of output, and either asks for
/// permission (as an unknown command does) or denies it.
struct Shell {
    ran: Arc<Mutex<Vec<String>>>,
    deny: bool,
}

impl krampsta_agent::Toolbox for Shell {
    fn specs(&self) -> Arc<[krampsta_agent::ToolSpec]> {
        Arc::from(Vec::new())
    }
    fn check(&self, _: &str, _: &str) -> Access {
        if self.deny { Access::Deny("the rules forbid it".into()) } else { Access::Ask { what: "a command".into() } }
    }
    fn run(
        &self,
        name: &str,
        arguments: &str,
        call: &krampsta_agent::Call<'_>,
    ) -> Result<krampsta_agent::ToolOutput, String> {
        assert_eq!(name, "run_command");
        let args: serde_json::Value = serde_json::from_str(arguments).unwrap();
        self.ran.lock().unwrap().push(args["command"].as_str().unwrap().to_owned());
        assert_eq!(*call.approval, Approval::Once, "typing it was the user's approval");
        (call.output)("hello\n");
        Ok("hello\nexit code 0".to_owned().into())
    }
}

const ROOT: &str = "/code/api";

fn app_with(deny: bool) -> (KrampstaApp, Arc<Mutex<Vec<String>>>) {
    let ran = Arc::new(Mutex::new(Vec::new()));
    let tools = Arc::new(Shell { ran: ran.clone(), deny });
    let app = KrampstaApp::new(Arc::new(MockCatalog::default()))
        .with_project(OpenedProject { root: PathBuf::from(ROOT), tools });
    (app, ran)
}

fn run(app: &mut KrampstaApp, text: &str) -> SessionId {
    assert!(app.show_workspace(Path::new(ROOT)));
    let id = app.new_session();
    app.set_draft(text);
    app.send().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while app.session(id).unwrap().status.is_running() {
        assert!(Instant::now() < deadline, "the command never finished (did it ask for permission?)");
        app.pump();
        std::thread::sleep(Duration::from_millis(2));
    }
    id
}

#[test]
fn a_bang_runs_the_command_without_the_model_or_a_question() {
    let (mut app, ran) = app_with(false);
    let id = run(&mut app, "!cargo test -p api");
    assert_eq!(*ran.lock().unwrap(), ["cargo test -p api"]);
    let session = app.session(id).unwrap();
    assert_eq!(session.status, AgentStatus::Completed);
    let [asked, reply] = &session.messages[..] else { panic!("one message each: {:?}", session.messages) };
    assert_eq!((asked.role, asked.content.as_str()), (MessageRole::User, "!cargo test -p api"));
    // Its output is kept as a call in the conversation, which goes back to the model next turn.
    assert_eq!(reply.role, MessageRole::Assistant);
    assert!(reply.content.is_empty(), "no model wrote anything: {:?}", reply.content);
    assert_eq!(reply.tool_calls[0].name, "run_command");
    assert!(reply.tool_results[0].output.contains("hello"));

    // It shows as the user's command, not as Krampsta's reply.
    let mut rt = Runtime::new(app, app::view, (1200.0, 800.0), Env::new(true, 1.0));
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
    let labels: Vec<String> = rt.elements().into_iter().filter_map(|e| e.label).collect();
    assert!(labels.iter().any(|l| l == "Your command"), "{labels:?}");
    // "Krampsta" only as the sidebar's name, not over a reply.
    assert_eq!(labels.iter().filter(|l| *l == "Krampsta").count(), 1, "{labels:?}");
}

#[test]
fn a_rule_that_denies_the_command_still_wins() {
    let (mut app, ran) = app_with(true);
    let id = run(&mut app, "!rm -rf build");
    assert!(ran.lock().unwrap().is_empty(), "it never ran");
    let reply = &app.session(id).unwrap().messages[1];
    assert!(reply.tool_results[0].is_error);
    assert!(reply.tool_results[0].output.contains("Not allowed"), "{}", reply.tool_results[0].output);
}

#[test]
fn text_with_a_bang_inside_still_goes_to_the_agent() {
    let (mut app, ran) = app_with(false);
    let id = run(&mut app, "why does cargo say !Send?");
    assert!(ran.lock().unwrap().is_empty());
    assert!(!app.session(id).unwrap().messages[1].content.is_empty(), "the agent answered");
}
