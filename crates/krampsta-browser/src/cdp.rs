//! A Chrome DevTools Protocol connection over the browser's websocket: commands with an id and
//! their answers, and the events the browser sends on its own (a page's, with its session).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_tungstenite::tungstenite::Message;

/// How long one command may take to answer.
const ANSWER: Duration = Duration::from_secs(30);
/// Commands waiting to be written; a caller waits for room.
const OUTBOX: usize = 64;
/// Events kept for a slow listener before it misses some (screencast frames come fast).
const EVENTS: usize = 256;

type Answer = Result<Value, String>;
type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>;

/// Something the browser said on its own: `Page.loadEventFired`, `Page.screencastFrame`…
#[derive(Clone, Debug)]
pub struct Event {
    /// The page session it came from (`None`: the browser's).
    pub session: Option<String>,
    pub method: String,
    pub params: Value,
}

/// One connection to the browser. Dropping it closes the socket.
pub struct Cdp {
    outbox: mpsc::Sender<String>,
    pending: Pending,
    next: AtomicU64,
    events: broadcast::Sender<Event>,
}

impl Cdp {
    /// Connects to the browser's DevTools websocket (`ws://127.0.0.1:<port>/devtools/browser/…`).
    pub async fn connect(url: &str) -> Result<Arc<Cdp>, String> {
        let (socket, _) = tokio_tungstenite::connect_async(url)
            .await
            .map_err(|e| format!("the browser's DevTools socket refused the connection: {e}"))?;
        let (mut sink, mut stream) = socket.split();
        let (outbox, mut queued) = mpsc::channel::<String>(OUTBOX);
        let pending: Pending = Arc::default();
        let (events, _) = broadcast::channel(EVENTS);

        tokio::spawn(async move {
            while let Some(text) = queued.recv().await {
                if sink.send(Message::Text(text.into())).await.is_err() {
                    break;
                }
            }
            // The reader notices the socket closing and fails what still waits.
            let _ = sink.close().await;
        });

        let (answers, said) = (pending.clone(), events.clone());
        tokio::spawn(async move {
            while let Some(Ok(message)) = stream.next().await {
                let Message::Text(text) = message else { continue };
                let Ok(value) = serde_json::from_str::<Value>(&text) else { continue };
                dispatch(value, &answers, &said);
            }
            // Listeners learn the browser is gone (they may hold no other sign of it).
            let _ = said.send(Event { session: None, method: CLOSED_EVENT.to_owned(), params: Value::Null });
            let waiting: Vec<_> = answers.lock().unwrap_or_else(PoisonError::into_inner).drain().collect();
            for (_, waiter) in waiting {
                // Nobody waits any more if the call was abandoned: nothing to tell.
                let _ = waiter.send(Err(CLOSED.into()));
            }
        });

        Ok(Arc::new(Cdp { outbox, pending, next: AtomicU64::new(1), events }))
    }

    /// Sends `method` (to the page `session`, or to the browser) and waits for its answer.
    pub async fn call(&self, session: Option<&str>, method: &str, params: Value) -> Answer {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut command = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            command["sessionId"] = Value::from(session);
        }
        let (waiter, answer) = oneshot::channel();
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).insert(id, waiter);
        if self.outbox.send(command.to_string()).await.is_err() {
            self.forget(id);
            return Err(CLOSED.into());
        }
        match tokio::time::timeout(ANSWER, answer).await {
            Ok(Ok(answer)) => answer,
            Ok(Err(_)) => Err(CLOSED.into()),
            Err(_) => {
                self.forget(id);
                Err(format!("the browser didn't answer `{method}` in {} s", ANSWER.as_secs()))
            }
        }
    }

    /// Every event from now on.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Whether the socket is still open.
    pub fn is_open(&self) -> bool {
        !self.outbox.is_closed()
    }

    fn forget(&self, id: u64) {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }
}

/// The event every listener gets last, once the socket has closed.
pub const CLOSED_EVENT: &str = "Krampsta.closed";

/// What a failed call says once the browser is gone.
pub const CLOSED: &str = "the browser closed";

/// An answer to its caller, an event to the listeners.
fn dispatch(mut value: Value, pending: &Pending, events: &broadcast::Sender<Event>) {
    if let Some(id) = value.get("id").and_then(Value::as_u64) {
        let waiter = pending.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        let answer = match value.get("error") {
            Some(error) => {
                let message = error.get("message").and_then(Value::as_str).unwrap_or("unknown error");
                Err(format!("the browser refused: {message}"))
            }
            None => Ok(value.get_mut("result").map(Value::take).unwrap_or(Value::Null)),
        };
        if let Some(waiter) = waiter {
            // The caller gave up (timed out): nobody to tell.
            let _ = waiter.send(answer);
        }
        return;
    }
    let Some(method) = value.get("method").and_then(Value::as_str).map(str::to_owned) else { return };
    let session = value.get("sessionId").and_then(Value::as_str).map(str::to_owned);
    let params = value.get_mut("params").map(Value::take).unwrap_or(Value::Null);
    // No listener is fine: events nobody asked for are dropped.
    let _ = events.send(Event { session, method, params });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn an_answer_goes_to_its_caller_and_an_error_reads_well() {
        let pending: Pending = Arc::default();
        let (events, _) = broadcast::channel(4);
        let (ok, mut ok_rx) = oneshot::channel();
        let (bad, mut bad_rx) = oneshot::channel();
        pending.lock().unwrap().extend([(1, ok), (2, bad)]);
        dispatch(json!({"id": 1, "result": {"frameId": "F"}}), &pending, &events);
        dispatch(json!({"id": 2, "error": {"code": -32000, "message": "No node found"}}), &pending, &events);
        assert_eq!(ok_rx.try_recv().unwrap().unwrap()["frameId"], "F");
        assert_eq!(bad_rx.try_recv().unwrap().unwrap_err(), "the browser refused: No node found");
        assert!(pending.lock().unwrap().is_empty());
    }

    #[test]
    fn an_event_reaches_listeners_with_its_session() {
        let pending: Pending = Arc::default();
        let (events, mut heard) = broadcast::channel(4);
        dispatch(
            json!({"method": "Page.loadEventFired", "sessionId": "S", "params": {"timestamp": 1}}),
            &pending,
            &events,
        );
        let event = heard.try_recv().unwrap();
        assert_eq!((event.session.as_deref(), event.method.as_str()), (Some("S"), "Page.loadEventFired"));
        assert_eq!(event.params["timestamp"], 1);
    }
}
