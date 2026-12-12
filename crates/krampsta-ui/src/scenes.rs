//! Headless scenes for the newer states (`--scene NAME`); the table and the rest are in
//! `app.rs`. Each assigns the state it shows.

use krampsta_core::{AgentEvent, FileWrite, MessageRole, ToolCall, ToolCallId, ToolResult, WritingCall};

use crate::app::{SCENE_RUN, apply, scene_completed, staged};
use crate::menus::{Confirm, MenuTarget};
use crate::state::KrampstaApp;

/// The agent working through its plan: one step done, one under way, two to go.
pub fn plan(s: &mut KrampstaApp) {
    let run = staged(s, "Make the parser faster on the big fixture");
    let id = ToolCallId("scene-plan".into());
    let arguments = serde_json::json!({"steps": [
        {"step": "Profile the parser on fixtures/big.rs", "status": "completed"},
        {"step": "Cache the token table in Lexer::new", "status": "in_progress"},
        {"step": "Add a benchmark for the lexer", "status": "pending"},
        {"step": "Run the tests", "status": "pending"},
    ]})
    .to_string();
    let output = krampsta_agent::plan::run(&arguments).unwrap_or_default();
    let call = ToolCall { id: id.clone(), name: krampsta_agent::plan::TOOL.into(), arguments };
    let result = ToolResult { call_id: id, output, is_error: false, image: None };
    let text = "Most of the time goes to `Lexer::next`, which rebuilds the token table for every file.";
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call },
            AgentEvent::ToolCallFinished { run, result },
            AgentEvent::TextDelta { run, text: text.into() },
        ],
    );
    s.catch_up();
}

/// The agent writing a whole file: the card of a call whose arguments are still arriving.
pub fn tool_writing(s: &mut KrampstaApp) {
    let run = staged(s, "Make a short intro page with an eclipse");
    let text = "I'll make it a single HTML file, with the animation and the sound inside.";
    let call = WritingCall { name: "edit_file".into(), about: Some("intro/eclipse.html".into()), bytes: 6103 };
    apply(s, &[AgentEvent::TextDelta { run, text: text.into() }, AgentEvent::ToolCallWriting { run, call }]);
    s.catch_up();
}

/// Two messages written while the agent works, waiting above the composer for the run to end.
/// Writing to the agent while it works: one message it read between its steps, in the
/// conversation; one sent that waits for its next step; one queued for after.
pub fn steer(s: &mut KrampstaApp) {
    let run = staged(s, "Find where the configuration is loaded");
    apply(
        s,
        &[
            AgentEvent::TextDelta { run, text: "Looking through the workspace for `Config::load`.".into() },
            AgentEvent::Steered { run, text: "Only under crates/, vendor/ is someone else's".into() },
            AgentEvent::TextDelta { run, text: "Only `crates/`, then. It is loaded in".into() },
        ],
    );
    s.catch_up();
    let id = s.selected;
    s.view_mut(id).steering = vec!["And say where the defaults come from".into()];
    s.view_mut(id).queued = vec!["Then add a test for a missing config file".into()];
    s.focus_composer(id);
}

pub fn queued(s: &mut KrampstaApp) {
    let run = staged(s, "Find where the configuration is loaded");
    apply(s, &[AgentEvent::TextDelta { run, text: "Looking through the workspace for".into() }]);
    s.catch_up();
    let id = s.selected;
    s.view_mut(id).queued = vec![
        "Then add a test for a missing config file".into(),
        "And mention the new default in the README, under Configuration, with an example of the file \
         a user would write"
            .into(),
    ];
    s.set_draft("Also check");
    s.focus_composer(id);
}

/// A first Escape while the agent works: the composer says the second one stops it.
pub fn stop_armed(s: &mut KrampstaApp) {
    let run = staged(s, "Find where the configuration is loaded");
    apply(s, &[AgentEvent::TextDelta { run, text: "Looking through the workspace for".into() }]);
    s.catch_up();
    let id = s.selected;
    s.focus_composer(id);
    // Armed for as long as the still is: no clock reaches it.
    s.view_mut(id).stop_armed = Some(f64::INFINITY);
}

/// A finished reply that wrote between its commands: each card shows after the text before it.
pub fn interleaved(s: &mut KrampstaApp) {
    let run = staged(s, "Why does the build fail?");
    let command = |id: &str, line: &str| ToolCall {
        id: ToolCallId(id.into()),
        name: "run_command".into(),
        arguments: serde_json::json!({ "command": line }).to_string(),
    };
    let done = |id: &str, output: &str, is_error: bool| ToolResult {
        call_id: ToolCallId(id.into()),
        output: output.into(),
        is_error,
        image: None,
    };
    let build = command("scene-build", "cargo build");
    let test = command("scene-test", "cargo test config");
    apply(
        s,
        &[
            AgentEvent::TextDelta { run, text: "I'll build first to see the error.\n\n".into() },
            AgentEvent::ToolCallStarted { run, call: build },
            AgentEvent::ToolCallFinished {
                run,
                result: done("scene-build", "error[E0063]: missing field `timeout` in `Config`", true),
            },
            AgentEvent::TextDelta {
                run,
                text: "`Config` gained a `timeout` field that `load` never sets. Let me see which tests \
                       depend on it.\n\n"
                    .into(),
            },
            AgentEvent::ToolCallStarted { run, call: test },
            AgentEvent::ToolCallFinished {
                run,
                result: done("scene-test", "test result: FAILED. 2 passed; 2 failed", true),
            },
            AgentEvent::TextDelta {
                run,
                text: "Two tests fail for the same reason. Setting `timeout` to its default in `load` \
                       fixes the build and both tests."
                    .into(),
            },
            AgentEvent::Completed { run },
        ],
    );
}

/// A command the user ran themselves (`!cargo test config`): their message as a command, and its
/// card open, with no reply from the agent over it.
pub fn user_command(s: &mut KrampstaApp) {
    let run = staged(s, "!cargo test config");
    let id = ToolCallId("scene-user-command".into());
    let call = ToolCall {
        id: id.clone(),
        name: krampsta_agent::command::TOOL.into(),
        arguments: serde_json::json!({ "command": "cargo test config" }).to_string(),
    };
    let output = "running 4 tests\ntest config::loads_defaults ... ok\ntest config::reads_the_file ... ok\n\
                  test config::timeout_from_env ... FAILED\ntest config::rejects_bad_toml ... ok\n\n\
                  test result: FAILED. 3 passed; 1 failed\n\n";
    let ending = krampsta_agent::command::ending("exit code 101", krampsta_agent::command::Confinement::Full);
    let result = ToolResult { call_id: id.clone(), output: format!("{output}{ending}"), is_error: true, image: None };
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call },
            AgentEvent::ToolCallFinished { run, result },
            AgentEvent::Completed { run },
        ],
    );
    s.open_tools.insert(id);
}

/// The selected provider's limits, as if they had just arrived (so `poll` finds them fresh):
/// 23 % of the 5-hour window, 82 % of the weekly one.
pub fn limits(s: &mut KrampstaApp) {
    use krampsta_agent::limits::{LimitWindow, Limits};
    let at = crate::limits::now();
    let windows = vec![
        LimitWindow { used_percent: 23, minutes: 300, resets_at: at + 7800 },
        LimitWindow { used_percent: 82, minutes: 10_080, resets_at: at + 3 * 86_400 + 4 * 3600 },
    ];
    let state = crate::limits::PlanLimits::Ready { limits: Limits { windows }, at, refreshing: false };
    let provider = s.engine.selection.provider.clone();
    s.limits.set(&provider, state);
}

/// A question typed in the composer and a long log pasted under it, folded into a chip.
pub fn pasted(s: &mut KrampstaApp) {
    let id = s.new_session();
    s.set_draft("Why does the config test fail?");
    let log: String = (1..=240).map(|i| format!("[{i:>3}] test config::case_{i} ... ok\n")).collect();
    s.fold_paste(id, &log);
    s.focus_composer(id);
}

/// A file from outside the project attached by its path: a chip named after it, under the
/// question.
pub fn attached_file(s: &mut KrampstaApp) {
    let id = s.new_session();
    s.set_draft("Is this deploy plan safe to run on Friday?");
    let steps: String = (1..=40).map(|i| format!("{i}. Step {i} of the rollout\n")).collect();
    let text = format!("File `/home/me/notes/deploy-plan.md`:\n\n```md\n{steps}```");
    s.view_mut(id).pasted.push(crate::pastes::Paste { text, file: Some("deploy-plan.md".into()) });
    s.focus_composer(id);
}

/// Back in a project where a commit and a branch switch failed while another was on screen.
pub fn git_errors(s: &mut KrampstaApp) {
    s.notice = Some(
        "git commit failed: the pre-commit hook found 2 lint errors in src/retry.rs · git switch failed: your local \
         changes to src/retry.rs would be overwritten by checkout"
            .into(),
    );
}

/// A long conversation that couldn't be summed up before the last run: the hint under the composer
/// says the model may not see its oldest turns.
pub fn not_summarized(s: &mut KrampstaApp) {
    s.new_session();
    let Some(x) = s.sessions.first_mut() else { return };
    let id = x.id;
    x.push_message(MessageRole::User, "Profile the parser on the big fixture");
    x.push_message(
        MessageRole::Assistant,
        "Most of the time goes to `Lexer::next`, rebuilding the token table per file.",
    );
    if x.submit("Now add a benchmark for it", SCENE_RUN).is_ok() {
        for e in [
            AgentEvent::Started { run: SCENE_RUN },
            AgentEvent::TextDelta { run: SCENE_RUN, text: "Added `benches/lexer.rs` with criterion.".into() },
            AgentEvent::Completed { run: SCENE_RUN },
        ] {
            x.apply(&e);
        }
    }
    s.view_mut(id).not_summarized = Some(crate::session_view::NotSummarized {
        why: "the provider said: rate limit reached, try again in 20 s".into(),
        trimmed: true,
    });
}

/// A long conversation summed up before the last run), its summary open.
pub fn summary(s: &mut KrampstaApp) {
    s.new_session();
    let Some(x) = s.sessions.first_mut() else { return };
    x.push_message(MessageRole::User, "Profile the parser on the big fixture");
    x.push_message(
        MessageRole::Assistant,
        "Most of the time goes to `Lexer::next`, rebuilding the token table per file.",
    );
    let kept = x.push_message(MessageRole::User, "Cache the token table between files");
    x.push_message(
        MessageRole::Assistant,
        "Done: the table is built once in `Lexer::new` and shared; parsing the fixture went from 2.4 s to 0.9 s.",
    );
    let summary = "- The user wants the parser faster on `fixtures/big.rs`.\n- Profiling showed `Lexer::next` \
                   rebuilding the token table per file.\n- The table is now cached in `Lexer::new`: 2.4 s → 0.9 s.";
    if x.submit("Now add a benchmark for it", SCENE_RUN).is_ok() {
        for e in [
            AgentEvent::Started { run: SCENE_RUN },
            AgentEvent::Compacted { run: SCENE_RUN, summary: summary.into(), before: kept },
            AgentEvent::TextDelta { run: SCENE_RUN, text: "Added `benches/lexer.rs` with criterion.".into() },
            AgentEvent::Completed { run: SCENE_RUN },
        ] {
            x.apply(&e);
        }
    }
    let id = x.messages.iter().find(|m| m.role == MessageRole::Summary).map(|m| m.id);
    s.open_reasoning.extend(id);
}

/// Asking to rewind a finished turn that wrote two files.
pub fn rewind(s: &mut KrampstaApp) {
    scene_completed(s);
    let Some(x) = s.sessions.first_mut() else { return };
    let Some(turn) = x.messages.iter().find(|m| m.role == MessageRole::User).map(|m| m.id) else { return };
    for path in ["crates/krampsta-app/src/main.rs", "crates/krampsta-app/src/config.rs"] {
        x.record_write(FileWrite { turn, path: path.into(), before: Some("old".into()), after: "new".into() });
    }
    s.confirm = Some(Confirm::Rewind { session: x.id, message: turn });
}

/// The menu of the user's own message, with "Rewind to here…".
pub fn user_message_menu(s: &mut KrampstaApp) {
    scene_completed(s);
    let mine = s.current().and_then(|x| x.messages.iter().find(|m| m.role == MessageRole::User)).map(|m| m.id);
    if let Some(id) = mine {
        s.open_menu(MenuTarget::Message(id), rune::PointerPress { x: 560.0, y: 100.0 });
    }
}

/// A long message of the user's (a log pasted under a question), folded after its first lines.
pub fn folded(s: &mut KrampstaApp) {
    let log: String = (1..=40)
        .map(|n| {
            format!(
                "[{:02}:14:{:02}] WARN retry {n}/40: connection reset by peer (api.internal:443)\n",
                9 + n / 60,
                n % 60
            )
        })
        .collect();
    let run = staged(s, &format!("Why does the client keep retrying? This is the log:\n\n{log}"));
    let reply = "Every retry fires at once: `client.rs` waits a fixed 50 ms. Adding jitter spreads them out.";
    apply(s, &[AgentEvent::TextDelta { run, text: reply.into() }, AgentEvent::Completed { run }]);
}

/// A reply that shows an image of the project and links to it and to the web. The project is
/// this repository, so the image (one of its snapshots) is there to show.
pub fn reply_image(s: &mut KrampstaApp) {
    let run = staged(s, "Render the plan scene and show it to me");
    let reply = "Here is the capture:\n\n![The plan scene](assets/screenshots/plan.png)\n\n\
                 [Open the capture](assets/screenshots/plan.png) · [Rune's docs](https://docs.rs)";
    apply(s, &[AgentEvent::TextDelta { run, text: reply.into() }, AgentEvent::Completed { run }]);
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Ok(root) = repo.canonicalize() else { return };
    // The capture shows the image decoded, not still loading: wait for it here (headless only;
    // scenes run before setup, so the cache is made here, and setup keeps it).
    s.set_image_cache(std::sync::Arc::new(|| {}));
    if let Some(cache) = &s.images.cache {
        let image = cache.file(root.join("assets/screenshots/plan.png"), 640.0, 2.0);
        if image.wait().is_ok() {
            s.images.held.push(image);
        }
    }
    if let Some(x) = s.sessions.first_mut() {
        x.project = Some(root);
    }
}

/// A reply with a Mermaid diagram, drawn natively in the chat.
pub fn mermaid(s: &mut KrampstaApp) {
    let run = staged(s, "How does a run get from the composer to the provider?");
    let reply = "A message goes through the host, which runs the engine on its own task:\n\n\
                 ```mermaid\nflowchart LR\n  C[Composer] --> S[Session::submit]\n  S --> H[AgentHost::start]\n  \
                 H --> E[AgentEngine::run]\n  E --> P[(Provider)]\n  E -- events --> U[UI pump]\n```\n\n\
                 The UI only folds the events back in with `Session::apply`.";
    apply(s, &[AgentEvent::TextDelta { run, text: reply.into() }, AgentEvent::Completed { run }]);
}

/// `completed` after a long conversation, to scroll: `scripts/jump-latest.json` reads it far up,
/// where the button back to the latest messages shows.
pub fn long(s: &mut KrampstaApp) {
    scene_completed(s);
    if let Some(session) = s.sessions.first_mut() {
        let latest = session.messages.len();
        for i in 0..12 {
            session
                .push_message(MessageRole::User, format!("Question {}: where does the parser keep its state?", i + 1));
            session.push_message(
                MessageRole::Assistant,
                "In `Lexer`, rebuilt per file. A table cached in `Lexer::new` would avoid it.",
            );
        }
        // The earlier exchange goes before the run the scene staged.
        session.messages.rotate_left(latest);
    }
}

/// A wide audit flowchart: phases side by side, each with its findings.
pub(crate) const WIDE_DIAGRAM: &str = "flowchart LR\n  \
    subgraph F1[Phase 1: Recon]\n    A[Capture the app's traffic] --> B[List the API endpoints]\n    B --> C[Find the static token]\n  end\n  \
    subgraph F2[Phase 2: Offline PoC]\n    D[Decode header and payload] --> E[No exp field: never expires]\n    D --> G[iat 2024-02-01: three years unrotated]\n    D --> H[Password hash inside the JWT]\n  end\n  \
    subgraph F3[Phase 3: Exploitation]\n    I[Replay from another network] --> J[200 OK: full store catalogue]\n    J --> K[Customer member IDs]\n  end\n  \
    subgraph F4[Impact]\n    L[Commercial structure exposed]\n    M[Operations data]\n    N[Customer PII and a compromise chain]\n  end\n  \
    C --> D\n  C --> I\n  J --> L\n  K --> M\n  K --> N\n";

/// `mermaid` with a wide diagram, opened in the viewer.
pub fn diagram(s: &mut KrampstaApp) {
    let run = staged(s, "Draw the audit as a diagram");
    let reply = format!("The audit, phase by phase:\n\n```mermaid\n{WIDE_DIAGRAM}```\n");
    apply(s, &[AgentEvent::TextDelta { run, text: reply }, AgentEvent::Completed { run }]);
    s.open_diagram(WIDE_DIAGRAM);
}

/// The agent checked its change step by step: the format passed, the lint failed with the lines
/// that say why, the tests were skipped.
pub fn checks(s: &mut KrampstaApp) {
    use krampsta_agent::checks::{Report, Status, Step};
    let run = staged(s, "Add jitter to the retry backoff, then check it");
    let id = ToolCallId("scene-checks".into());
    let call = ToolCall { id: id.clone(), name: krampsta_agent::checks::TOOL.into(), arguments: "{}".into() };
    let step = |name: &str, command: &str, status, millis, diagnostics: &[&str]| Step {
        name: name.into(),
        command: command.into(),
        status,
        millis,
        diagnostics: diagnostics.iter().map(|d| (*d).to_owned()).collect(),
        output: (millis > 0).then_some(4),
    };
    let report = Report {
        plan: "full, from .krampsta/checks.json (also: quick)".into(),
        steps: vec![
            step("fmt", "cargo fmt --all -- --check", Status::Passed, 420, &[]),
            step(
                "clippy",
                "cargo clippy --workspace --all-targets -- -D warnings",
                Status::Failed("exit code 101".into()),
                38_600,
                &[
                    "error: unused variable: `spread`",
                    "  --> crates/net/src/backoff.rs:41:13",
                    "error: casting `f32` to `u64` may lose the sign of the value",
                    "  --> crates/net/src/backoff.rs:44:20",
                    "error: could not compile `net` (lib) due to 2 previous errors",
                ],
            ),
            step("test", "cargo test --workspace", Status::Skipped, 0, &[]),
        ],
    };
    let result = ToolResult { call_id: id, output: report.render(), is_error: true, image: None };
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call },
            AgentEvent::ToolCallFinished { run, result },
            AgentEvent::TextDelta {
                run,
                text: "Clippy found an unused variable and a sign-losing cast in `backoff.rs`; I'll fix both \
                       and check again."
                    .into(),
            },
            AgentEvent::Completed { run },
        ],
    );
}

/// `run_checks` asks once for all its commands, worded as commands in the project folder.
pub fn approval_checks(s: &mut KrampstaApp) {
    let run = staged(s, "Check the change");
    let call = ToolCall {
        id: ToolCallId("scene-approval-checks".into()),
        name: krampsta_agent::checks::TOOL.into(),
        arguments: "{}".into(),
    };
    apply(s, &[AgentEvent::ToolCallStarted { run, call: call.clone() }]);
    let what = "run the checks:\n`cargo fmt --all -- --check`\n`cargo clippy --workspace --all-targets -- -D warnings`\n\
                `cargo test --workspace`";
    s.ask(crate::approvals::Asking { copy: false, run, call: call.id, tool: call.name, what: what.into() });
}

/// The agent asks which way to go: the dialog with its options, over the call's card.
pub fn question(s: &mut KrampstaApp) {
    let run = staged(s, "Add a cache to the HTTP client");
    let (call, question, options) = question_call("scene-question");
    apply(
        s,
        &[
            AgentEvent::TextDelta { run, text: "There are two places the cache could live.".into() },
            AgentEvent::ToolCallStarted { run, call: call.clone() },
        ],
    );
    s.catch_up();
    s.question_from(s.selected, crate::questions::Questioning { run, call: call.id, question, options });
}

/// The question answered: its card in the conversation, with the person's answer.
pub fn question_answered(s: &mut KrampstaApp) {
    let run = staged(s, "Add a cache to the HTTP client");
    let (call, _, _) = question_call("scene-question-answered");
    let output = krampsta_agent::ask::Reply::Answer("In memory, per client".into()).result();
    let result = ToolResult { call_id: call.id.clone(), output, is_error: false, image: None };
    apply(
        s,
        &[
            AgentEvent::ToolCallStarted { run, call },
            AgentEvent::ToolCallFinished { run, result },
            AgentEvent::TextDelta { run, text: "I'll keep it in memory, one per client.".into() },
            AgentEvent::Completed { run },
        ],
    );
}

/// An `ask_user` call: the call, its question and its options.
fn question_call(id: &str) -> (ToolCall, String, Vec<String>) {
    let question = "Where should the cache live?";
    let options = ["In memory, per client", "On disk, shared by every client", "Don't cache: retry instead"];
    let arguments = serde_json::json!({"question": question, "options": options}).to_string();
    let call = ToolCall { id: ToolCallId(id.into()), name: krampsta_agent::ask::TOOL.into(), arguments };
    (call, question.into(), options.map(String::from).into())
}
