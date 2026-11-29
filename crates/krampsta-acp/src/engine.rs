//! [`AcpEngine`]: an ACP agent as a Krampsta engine. The agent's process starts on a session's
//! first run and stays, one ACP session per Krampsta session, so it keeps its own context; each
//! run sends the new message and turns what the agent streams into the run's events.
//!
//! The connection lives in a task of its own. Its handlers never wait (the SDK's dispatch loop
//! would stall): updates go to the run through an unbounded channel, and a permission request is
//! answered from a spawned task once the person decides.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ContentBlock, ImageContent, InitializeRequest, NewSessionRequest, PermissionOptionKind,
    PromptRequest, RequestPermissionOutcome, RequestPermissionRequest, RequestPermissionResponse,
    SelectedPermissionOutcome, SessionNotification, SessionUpdate, StopReason, TextContent,
};
use agent_client_protocol::{AcpAgent, AcpAgentConfig, Agent};
use krampsta_agent::{AgentEngine, AgentError, BoxFuture, Decision, RunContext, RunRequest, compact};
use krampsta_core::{Message, MessageRole, SessionId, ToolCallId};
use tokio::sync::{mpsc, oneshot};

use crate::config::AgentConfig;
use crate::translate::{Out, Translator};

/// How long a cancelled run waits for the agent to say it stopped.
const CANCEL_GRACE: Duration = Duration::from_secs(5);

pub struct AcpEngine {
    name: String,
    agent: AgentConfig,
    /// The live connection of each Krampsta session. Never held across an `.await`.
    sessions: Mutex<HashMap<SessionId, Conn>>,
}

impl AcpEngine {
    pub fn new(name: &str, agent: AgentConfig) -> Self {
        AcpEngine { name: name.to_owned(), agent, sessions: Mutex::default() }
    }

    /// `session`'s connection, started (in `cwd`) if it has none or its agent has stopped.
    /// The bool says whether it is new (its agent hasn't seen the conversation yet).
    fn connection(&self, session: SessionId, cwd: PathBuf) -> (Conn, bool) {
        let mut sessions = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(conn) = sessions.get(&session).filter(|c| !c.turns.is_closed()) {
            return (conn.clone(), false);
        }
        let conn = Conn::start(&self.agent, cwd);
        sessions.insert(session, conn.clone());
        (conn, true)
    }

    fn forget(&self, session: SessionId) {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner).remove(&session);
    }
}

/// What a run gets from the connection.
enum Event {
    Update(SessionUpdate),
    /// The agent asks to be allowed something; the run answers with the person's decision.
    Ask(RequestPermissionRequest, oneshot::Sender<Option<Decision>>),
}

/// Where the connection sends what it gets: the run in progress, if any. Unbounded on purpose:
/// the connection's dispatch loop must never wait on the run (a full channel would hold it, and
/// the agent with it); a run takes its updates as fast as they come.
type Route = Arc<Mutex<Option<mpsc::UnboundedSender<Event>>>>;

/// One prompt, and where its stop reason (or the agent's error) goes.
struct Turn {
    prompt: Vec<ContentBlock>,
    done: oneshot::Sender<Result<StopReason, String>>,
}

#[derive(Clone)]
struct Conn {
    /// One turn at a time: a session runs once at a time.
    turns: mpsc::Sender<Turn>,
    cancels: mpsc::Sender<()>,
    route: Route,
    /// Why the connection ended, once it has.
    failure: Arc<Mutex<Option<String>>>,
    /// Whether the agent takes pictures in a prompt (known after `initialize`).
    images: Arc<Mutex<bool>>,
}

impl Conn {
    fn start(agent: &AgentConfig, cwd: PathBuf) -> Conn {
        let (turns, turns_rx) = mpsc::channel(1);
        let (cancels, cancels_rx) = mpsc::channel(4);
        let conn = Conn { turns, cancels, route: Arc::default(), failure: Arc::default(), images: Arc::default() };
        let config = AcpAgentConfig::new(&agent.command).args(agent.args.clone()).envs(agent.env.clone());
        let (route, failure, images) = (conn.route.clone(), conn.failure.clone(), conn.images.clone());
        tokio::spawn(async move {
            let ended = serve(AcpAgent::new(config), cwd, route.clone(), images, turns_rx, cancels_rx).await;
            let why = match ended {
                Ok(()) => "the agent ended the session".to_owned(),
                Err(e) => e.to_string(),
            };
            *failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
            route.lock().unwrap_or_else(PoisonError::into_inner).take();
        });
        conn
    }

    fn failure(&self) -> String {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| "the agent stopped".into())
    }
}

/// Runs the connection: `initialize`, a session in `cwd`, then each turn as a prompt (sending
/// `session/cancel` when the run is stopped) until the engine lets go of the session.
async fn serve(
    agent: AcpAgent,
    cwd: PathBuf,
    route: Route,
    images: Arc<Mutex<bool>>,
    mut turns: mpsc::Receiver<Turn>,
    mut cancels: mpsc::Receiver<()>,
) -> Result<(), agent_client_protocol::Error> {
    let (updates, asks) = (route.clone(), route);
    agent_client_protocol::Client
        .v1()
        .name("krampsta")
        .on_receive_notification(
            async move |n: SessionNotification, _cx| {
                if let Some(run) = updates.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                    // A run that went away just misses the rest.
                    let _ = run.send(Event::Update(n.update));
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, cx| {
                let asks = asks.clone();
                cx.spawn(async move {
                    let (tx, rx) = oneshot::channel();
                    let sent = asks
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .as_ref()
                        .is_some_and(|run| run.send(Event::Ask(request.clone(), tx)).is_ok());
                    let decision = if sent { rx.await.ok().flatten() } else { None };
                    responder.respond(RequestPermissionResponse::new(outcome(&request, decision)))
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(agent, async move |cx: ConnectionTo<Agent>| {
            let init = cx.send_request(InitializeRequest::new(ProtocolVersion::V1)).block_task().await?;
            *images.lock().unwrap_or_else(PoisonError::into_inner) = init.agent_capabilities.prompt_capabilities.image;
            let session = cx.send_request(NewSessionRequest::new(cwd)).block_task().await?.session_id;
            while let Some(turn) = turns.recv().await {
                // A cancel left from a turn that already ended doesn't stop this one.
                while cancels.try_recv().is_ok() {}
                let reply = cx.send_request(PromptRequest::new(session.clone(), turn.prompt)).block_task();
                tokio::pin!(reply);
                let result = loop {
                    tokio::select! {
                        result = &mut reply => break result,
                        Some(()) = cancels.recv() => {
                            cx.send_notification(CancelNotification::new(session.clone()))?;
                        }
                    }
                };
                let _ = turn.done.send(result.map(|r| r.stop_reason).map_err(|e| e.to_string()));
            }
            Ok(())
        })
        .await
}

/// The option the person's decision picks, by its kind (never by position or name): a narrow
/// allow before a broad one; no decision (the run ended) cancels.
fn outcome(request: &RequestPermissionRequest, decision: Option<Decision>) -> RequestPermissionOutcome {
    use PermissionOptionKind::{AllowAlways, AllowOnce, RejectAlways, RejectOnce};
    let wanted: &[PermissionOptionKind] = match decision {
        None => return RequestPermissionOutcome::Cancelled,
        Some(Decision::Once | Decision::Yolo) => &[AllowOnce, AllowAlways],
        Some(Decision::Always) => &[AllowAlways, AllowOnce],
        Some(Decision::Deny) => &[RejectOnce, RejectAlways],
    };
    wanted
        .iter()
        .find_map(|kind| request.options.iter().find(|o| o.kind == *kind))
        .map_or(RequestPermissionOutcome::Cancelled, |o| {
            RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(o.option_id.clone()))
        })
}

/// The prompt for the run's message: its text (headed by the conversation so far when the
/// agent is new to it) and its picture, if the agent takes them.
fn prompt(history: &[Message], new_agent: bool, images: bool) -> Vec<ContentBlock> {
    let Some(message) = history.iter().rev().find(|m| m.role == MessageRole::User) else { return Vec::new() };
    let earlier = if new_agent { compact::transcript(history, message.id) } else { String::new() };
    let text = if earlier.trim().is_empty() {
        message.content.clone()
    } else {
        format!(
            "[Krampsta: the conversation so far, from before you joined it]\n\n{earlier}\n\n[Krampsta: the new message]\n\n{}",
            message.content
        )
    };
    let mut blocks = vec![ContentBlock::Text(TextContent::new(text))];
    match &message.image_png {
        Some(png) if images => blocks.push(ContentBlock::Image(ImageContent::new(png.to_string(), "image/png"))),
        Some(_) => blocks.push(ContentBlock::Text(TextContent::new(
            "[Krampsta: an image was attached, but this agent takes none.]",
        ))),
        None => {}
    }
    blocks
}

/// What the approval dialog says the agent wants to do.
fn asked_for(request: &RequestPermissionRequest) -> String {
    let fields = &request.tool_call.fields;
    let title = fields.title.clone().unwrap_or_else(|| "a tool call".into());
    match &fields.raw_input {
        Some(input) => format!("{title}\n{input}"),
        None => title,
    }
}

impl AgentEngine for AcpEngine {
    fn name(&self) -> &str {
        &self.name
    }

    fn run(self: Arc<Self>, request: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
        Box::pin(async move {
            let cwd = request.project.clone().unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| ".".into()));
            let (conn, new_agent) = self.connection(request.session, cwd);
            let (tx, mut events) = mpsc::unbounded_channel();
            *conn.route.lock().unwrap_or_else(PoisonError::into_inner) = Some(tx);
            let images = *conn.images.lock().unwrap_or_else(PoisonError::into_inner);
            let (done, mut stopped) = oneshot::channel();
            let turn = Turn { prompt: prompt(&request.history, new_agent, images), done };
            if conn.turns.send(turn).await.is_err() {
                self.forget(request.session);
                return Err(AgentError::Provider(format!("{}: {}", self.name, conn.failure())));
            }
            let mut translator = Translator::default();
            let mut deadline = None;
            let result = loop {
                tokio::select! {
                    biased;
                    () = ctx.cancellation().cancelled(), if deadline.is_none() => {
                        let _ = conn.cancels.try_send(());
                        deadline = Some(tokio::time::Instant::now() + CANCEL_GRACE);
                    }
                    () = tokio::time::sleep_until(deadline.unwrap_or_else(tokio::time::Instant::now)), if deadline.is_some() => {
                        break Err(AgentError::Cancelled);
                    }
                    Some(event) = events.recv() => match event {
                        Event::Update(update) => apply(&ctx, translator.update(update)),
                        Event::Ask(asking, answer) => {
                            let call = ToolCallId(asking.tool_call.tool_call_id.0.to_string());
                            let tool = asking.tool_call.fields.title.clone().unwrap_or_else(|| self.name.clone());
                            let decision = ctx.ask(&call, &tool, asked_for(&asking)).await.ok();
                            let _ = answer.send(decision);
                        }
                    },
                    stop = &mut stopped => break match stop {
                        Ok(Ok(StopReason::EndTurn)) => Ok(()),
                        Ok(Ok(StopReason::Cancelled)) => Err(AgentError::Cancelled),
                        Ok(Ok(other)) => Err(AgentError::Provider(format!("{} stopped: {other:?}", self.name))),
                        Ok(Err(why)) => Err(AgentError::Provider(format!("{}: {why}", self.name))),
                        Err(_) => {
                            self.forget(request.session);
                            Err(AgentError::Provider(format!("{}: {}", self.name, conn.failure())))
                        }
                    },
                }
            };
            conn.route.lock().unwrap_or_else(PoisonError::into_inner).take();
            // What is still queued arrived before the end: show it, then close any open card.
            while let Ok(Event::Update(update)) = events.try_recv() {
                apply(&ctx, translator.update(update));
            }
            for result in translator.unfinished() {
                ctx.tool_finished(result);
            }
            result
        })
    }
}

/// Hands translated updates to the run.
fn apply(ctx: &RunContext, outs: Vec<Out>) {
    for out in outs {
        match out {
            Out::Text(text) => ctx.text(text),
            Out::Reasoning(text) => ctx.reasoning(text),
            Out::Started(call) => ctx.tool_started(call),
            Out::Finished(result) => ctx.tool_finished(result),
        }
    }
}

#[cfg(test)]
mod tests {
    use agent_client_protocol::v1::schema::{
        PermissionOption, PermissionOptionId, SessionId as AcpSession, ToolCallId as AcpId, ToolCallUpdate,
        ToolCallUpdateFields,
    };
    use krampsta_core::{MessageId, RunId};

    use super::*;

    fn asking() -> RequestPermissionRequest {
        RequestPermissionRequest::new(
            AcpSession::new("s"),
            ToolCallUpdate::new(AcpId::new("t"), ToolCallUpdateFields::new().title("Edit a.rs")),
            vec![
                PermissionOption::new(PermissionOptionId::new("always"), "Always", PermissionOptionKind::AllowAlways),
                PermissionOption::new(PermissionOptionId::new("once"), "Once", PermissionOptionKind::AllowOnce),
                PermissionOption::new(PermissionOptionId::new("no"), "No", PermissionOptionKind::RejectOnce),
            ],
        )
    }

    fn picked(outcome: RequestPermissionOutcome) -> Option<String> {
        match outcome {
            RequestPermissionOutcome::Selected(s) => Some(s.option_id.0.to_string()),
            _ => None,
        }
    }

    #[test]
    fn a_decision_picks_the_option_of_its_kind() {
        let r = asking();
        assert_eq!(picked(outcome(&r, Some(Decision::Once))).as_deref(), Some("once"));
        assert_eq!(picked(outcome(&r, Some(Decision::Yolo))).as_deref(), Some("once"), "yolo allows, narrowly");
        assert_eq!(picked(outcome(&r, Some(Decision::Always))).as_deref(), Some("always"));
        assert_eq!(picked(outcome(&r, Some(Decision::Deny))).as_deref(), Some("no"));
        assert_eq!(picked(outcome(&r, None)), None, "no decision cancels");
        assert_eq!(asked_for(&r), "Edit a.rs");
    }

    #[test]
    fn a_new_agent_gets_the_conversation_so_far() {
        let mut answer = Message::assistant(MessageId(2), RunId(1));
        answer.content = "It's in main.rs.".into();
        let history =
            vec![Message::user(MessageId(1), "Where is the config?"), answer, Message::user(MessageId(3), "Change it")];
        let ContentBlock::Text(fresh) = &prompt(&history, true, false)[0] else { panic!() };
        assert!(fresh.text.contains("Where is the config?") && fresh.text.ends_with("Change it"), "{}", fresh.text);
        let ContentBlock::Text(known) = &prompt(&history, false, false)[0] else { panic!() };
        assert_eq!(known.text, "Change it", "an agent that was there already knows it");

        let with_image = vec![Message { image_png: Some("iVBOR".into()), ..Message::user(MessageId(1), "This?") }];
        assert!(matches!(prompt(&with_image, false, true)[1], ContentBlock::Image(_)));
        assert!(
            matches!(&prompt(&with_image, false, false)[1], ContentBlock::Text(t) if t.text.contains("takes none"))
        );
    }
}
