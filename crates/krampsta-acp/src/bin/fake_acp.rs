//! A fake ACP agent for Krampsta's tests, over stdio. Each prompt in a session:
//!
//! - `plan …`: sends a plan of two steps and answers.
//! - `slow …`: waits until the client cancels, then stops as cancelled.
//! - `exit …`: the process ends in the middle of the turn.
//! - anything else: a thought, a tool call that asks for permission (and fails when refused),
//!   then `echo #<n>: <text>`, `n` counting the session's prompts.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use agent_client_protocol::v1::schema::{
    AgentCapabilities, CancelNotification, ContentBlock, ContentChunk, InitializeRequest, InitializeResponse,
    NewSessionRequest, NewSessionResponse, PermissionOption, PermissionOptionId, PermissionOptionKind, Plan, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, PromptCapabilities, PromptRequest, PromptResponse, RequestPermissionOutcome,
    RequestPermissionRequest, SessionId, SessionNotification, SessionUpdate, StopReason, TextContent, ToolCall,
    ToolCallId, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields,
};
use agent_client_protocol::{Agent, Result, Stdio};
use tokio::sync::Notify;

fn text(t: impl Into<String>) -> ContentBlock {
    ContentBlock::Text(TextContent::new(t))
}

#[tokio::main]
async fn main() -> Result<()> {
    let prompts = Arc::new(AtomicUsize::new(0));
    let cancelled = Arc::new(Notify::new());
    let on_cancel = cancelled.clone();
    Agent
        .v1()
        .name("krampsta-fake-acp")
        .on_receive_request(
            async move |req: InitializeRequest, responder, _cx| {
                let capabilities = AgentCapabilities::new().prompt_capabilities(PromptCapabilities::new().image(true));
                responder.respond(InitializeResponse::new(req.protocol_version).agent_capabilities(capabilities))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_req: NewSessionRequest, responder, _cx| {
                responder.respond(NewSessionResponse::new(SessionId::new("fake-1")))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |_n: CancelNotification, _cx| {
                on_cancel.notify_one();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |req: PromptRequest, responder, cx| {
                let (prompts, cancelled, task_cx) = (prompts.clone(), cancelled.clone(), cx.clone());
                // The turn runs outside the dispatch loop: it waits for the client's answers.
                cx.spawn(async move {
                    let cx = task_cx;
                    let n = prompts.fetch_add(1, Ordering::SeqCst) + 1;
                    let sid = req.session_id.clone();
                    let said = match req.prompt.first() {
                        Some(ContentBlock::Text(t)) => t.text.clone(),
                        _ => String::new(),
                    };
                    let update = |u: SessionUpdate| cx.send_notification(SessionNotification::new(sid.clone(), u));
                    if said.starts_with("exit") {
                        std::process::exit(3);
                    }
                    if said.starts_with("slow") {
                        cancelled.notified().await;
                        return responder.respond(PromptResponse::new(StopReason::Cancelled));
                    }
                    if said.starts_with("plan") {
                        update(SessionUpdate::Plan(Plan::new(vec![
                            PlanEntry::new("Look", PlanEntryPriority::Medium, PlanEntryStatus::Completed),
                            PlanEntry::new("Change", PlanEntryPriority::Medium, PlanEntryStatus::InProgress),
                        ])))?;
                        return responder.respond(PromptResponse::new(StopReason::EndTurn));
                    }
                    update(SessionUpdate::AgentThoughtChunk(ContentChunk::new(text("thinking"))))?;
                    update(SessionUpdate::ToolCall(
                        ToolCall::new(ToolCallId::new(format!("t{n}")), "Edit a.txt")
                            .raw_input(serde_json::json!({"path": "a.txt"})),
                    ))?;
                    let options = vec![
                        PermissionOption::new(PermissionOptionId::new("ok"), "Allow", PermissionOptionKind::AllowOnce),
                        PermissionOption::new(
                            PermissionOptionId::new("no"),
                            "Reject",
                            PermissionOptionKind::RejectOnce,
                        ),
                    ];
                    let asked = ToolCallUpdate::new(
                        ToolCallId::new(format!("t{n}")),
                        ToolCallUpdateFields::new().title("Edit a.txt"),
                    );
                    let answer = cx
                        .send_request(RequestPermissionRequest::new(sid.clone(), asked, options))
                        .block_task()
                        .await?;
                    let allowed =
                        matches!(&answer.outcome, RequestPermissionOutcome::Selected(s) if &*s.option_id.0 == "ok");
                    let status = if allowed { ToolCallStatus::Completed } else { ToolCallStatus::Failed };
                    let fields = ToolCallUpdateFields::new().status(status);
                    update(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                        ToolCallId::new(format!("t{n}")),
                        fields,
                    )))?;
                    update(SessionUpdate::AgentMessageChunk(ContentChunk::new(text(format!("echo #{n}: {said}")))))?;
                    responder.respond(PromptResponse::new(StopReason::EndTurn))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(Stdio::new())
        .await
}
