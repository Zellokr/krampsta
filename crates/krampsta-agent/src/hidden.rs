//! A hidden request: one turn to the engine the user picked, with no tools and no session, whose
//! reply goes to the app rather than to a conversation (a commit message, a session's title).

use std::sync::Arc;

use krampsta_core::{AgentEvent, Message, MessageId, MessageRole, RunId, SessionId, Usage};

use crate::CancellationToken;
use crate::engine::{AgentEngine, AgentError, RunContext, RunRequest};

/// Asks `engine` to answer `input` following `instructions`. Its text and the tokens it used.
pub async fn ask(
    engine: Arc<dyn AgentEngine>,
    handle: &tokio::runtime::Handle,
    instructions: &str,
    input: String,
    cancel: CancellationToken,
) -> Result<(String, Usage), AgentError> {
    let (events, received) = std::sync::mpsc::channel();
    let (session, run) = (SessionId(0), RunId(0));
    let ctx =
        RunContext::new(session, run, events, Arc::new(|| {}), cancel, None, Default::default(), Default::default());
    let history =
        vec![Message::new(MessageId(0), MessageRole::System, instructions), Message::user(MessageId(1), input)];
    let request = RunRequest { session, run, history, effort: None };
    // Its own task: a panic in the engine is an error here.
    let result = match handle.spawn(engine.run(request, ctx.clone())).await {
        Ok(result) => result,
        Err(join) => Err(AgentError::Provider(format!("engine task ended abnormally: {join}"))),
    };
    let (mut text, mut usage) = (String::new(), Usage::default());
    for event in received.try_iter() {
        match event.event {
            AgentEvent::TextDelta { text: delta, .. } => text.push_str(&delta),
            AgentEvent::Usage { usage: used, .. } => usage += used,
            _ => {}
        }
    }
    result?;
    ctx.check_cancelled()?;
    Ok((text, usage))
}
