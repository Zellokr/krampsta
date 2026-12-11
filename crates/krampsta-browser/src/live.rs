//! The browser while it runs, as both the agent and the window use it: one page, ops on it one at
//! a time, and the state the window shows ([`BrowserState`]), kept up to date by the page's own
//! events (another address, loading) and, while the window watches, by its screencast (a JPEG
//! per change, decoded off the async threads; the next comes once this one is acknowledged).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use base64::Engine;
use krampsta_agent::{BrowserFrame, BrowserState, Notifier};
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

use crate::cdp::{CLOSED, CLOSED_EVENT, Cdp, Event};
use crate::console::{self, Console};
use crate::launch::{self, HEIGHT, Launched, WIDTH};
use crate::page::Tab;
use crate::{Done, Op};

/// The browser while it runs, and the page it shows.
pub(crate) struct Live {
    tab: Tab,
    /// Last: the page's socket closes before the process is killed.
    _launched: Launched,
}

/// What the agent's calls and the window share.
#[derive(Default)]
pub(crate) struct Shared {
    live: tokio::sync::Mutex<Option<Live>>,
    view: Mutex<BrowserState>,
    version: AtomicU64,
    notify: Mutex<Option<Notifier>>,
    watching: AtomicBool,
    /// The page's DevTools session, for the screencast (without waiting for an op to end).
    page: Mutex<Option<(Weak<Cdp>, String)>>,
    /// What the page logged since the browser started (`browser_console`).
    console: Mutex<Console>,
}

impl Shared {
    pub fn state(&self) -> BrowserState {
        self.view.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    pub fn set_notifier(&self, notify: Notifier) {
        *self.notify.lock().unwrap_or_else(PoisonError::into_inner) = Some(notify);
    }

    /// Changes what the window shows, and wakes it.
    pub fn change(&self, edit: impl FnOnce(&mut BrowserState)) {
        edit(&mut self.view.lock().unwrap_or_else(PoisonError::into_inner));
        self.version.fetch_add(1, Ordering::AcqRel);
        let notify = self.notify.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if let Some(notify) = notify {
            notify();
        }
    }

    /// The address the page is at, for what the user is asked.
    pub fn url(&self) -> String {
        self.view.lock().unwrap_or_else(PoisonError::into_inner).url.clone()
    }

    /// Does `op` on the page, starting the browser first if it isn't running.
    pub async fn run(self: &Arc<Self>, op: Op) -> Result<Done, String> {
        let mut guard = self.live.lock().await;
        let running = guard.as_ref().is_some_and(|l| l.tab.cdp.is_open());
        if !running {
            // A browser that closed (or crashed) is started afresh.
            *guard = None;
            let launched = launch::start().await?;
            let cdp = Cdp::connect(&launched.socket).await?;
            let tab = Tab::open(cdp).await?;
            self.started(&tab);
            // After `started` listens, so nothing the page says on enabling is missed.
            tab.enable_log().await?;
            *guard = Some(Live { tab, _launched: launched });
        }
        let Some(live) = guard.as_ref() else { return Err(CLOSED.to_owned()) };
        let done = op.on(&live.tab).await;
        if let Ok((url, title)) = live.tab.place().await {
            self.change(|s| {
                s.running = true;
                s.url = url;
                s.title = title;
            });
        }
        done
    }

    /// The browser closes now (Krampsta is closing): killed, its profile removed.
    pub fn close(&self) {
        if let Ok(mut live) = self.live.try_lock() {
            live.take();
        }
    }

    /// What the page logged, as `args` asks (`browser_console`).
    pub fn console(&self, args: &console::Args) -> String {
        self.console.lock().unwrap_or_else(PoisonError::into_inner).read(args)
    }

    fn hear(&self, edit: impl FnOnce(&mut Console)) {
        edit(&mut self.console.lock().unwrap_or_else(PoisonError::into_inner));
    }

    /// The page's DevTools session, if the browser runs.
    pub fn page(&self) -> Option<(Arc<Cdp>, String)> {
        let page = self.page.lock().unwrap_or_else(PoisonError::into_inner).clone()?;
        Some((page.0.upgrade()?, page.1))
    }

    /// Whether the window watches the page; the screencast follows.
    pub fn watch(self: &Arc<Self>, on: bool) {
        if self.watching.swap(on, Ordering::AcqRel) != on {
            self.screencast(on);
        }
    }

    /// A new page session: listen to it, and stream it if the window watches.
    fn started(self: &Arc<Self>, tab: &Tab) {
        *self.page.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((Arc::downgrade(&tab.cdp), tab.session.clone()));
        self.hear(|c| *c = Console::default());
        tokio::spawn(listen(Arc::downgrade(self), tab.cdp.events(), Arc::downgrade(&tab.cdp), tab.session.clone()));
        self.change(|s| s.running = true);
        if self.watching.load(Ordering::Acquire) {
            self.screencast(true);
        }
    }

    /// Starts or stops the page's screencast, if the browser runs.
    fn screencast(&self, on: bool) {
        let page = self.page.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let Some((cdp, session)) = page else { return };
        let Some(cdp) = cdp.upgrade() else { return };
        tokio::spawn(async move {
            let (method, params) = if on {
                let size = json!({ "format": "jpeg", "quality": 80, "maxWidth": WIDTH, "maxHeight": HEIGHT });
                ("Page.startScreencast", size)
            } else {
                ("Page.stopScreencast", json!({}))
            };
            if let Err(e) = cdp.call(Some(&session), method, params).await {
                eprintln!("krampsta: the browser's screencast didn't {}: {e}", if on { "start" } else { "stop" });
            }
        });
    }
}

/// Follows the page's events until the browser closes (or nobody holds the browser any more).
async fn listen(
    shared: Weak<Shared>,
    mut events: tokio::sync::broadcast::Receiver<Event>,
    cdp: Weak<Cdp>,
    session: String,
) {
    loop {
        let event = match events.recv().await {
            Ok(event) => event,
            // Frames dropped for a slow window: the next one shows the page all the same.
            Err(RecvError::Lagged(_)) => continue,
            Err(RecvError::Closed) => break,
        };
        let Some(shared) = shared.upgrade() else { return };
        if event.method == CLOSED_EVENT {
            *shared.page.lock().unwrap_or_else(PoisonError::into_inner) = None;
            shared.change(|s| {
                s.running = false;
                s.loading = false;
            });
            return;
        }
        if event.session.as_deref() != Some(session.as_str()) {
            continue;
        }
        shared.hear(|c| c.hear(&event.method, &event.params));
        match event.method.as_str() {
            "Page.screencastFrame" => {
                let Some(cdp) = cdp.upgrade() else { return };
                // The browser sends the next frame only once this one is acknowledged.
                let ack = json!({ "sessionId": event.params["sessionId"] });
                let jpeg = event.params["data"].as_str().unwrap_or_default().to_owned();
                let frame = tokio::task::spawn_blocking(move || decode(&jpeg)).await.ok().flatten();
                if let Some(frame) = frame {
                    shared.change(|s| s.frame = Some(frame));
                }
                if let Err(e) = cdp.call(Some(&session), "Page.screencastFrameAck", ack).await {
                    eprintln!("krampsta: the browser's screencast stalled: {e}");
                }
            }
            "Page.frameNavigated" if event.params["frame"].get("parentId").is_none() => {
                let url = event.params["frame"]["url"].as_str().unwrap_or_default().to_owned();
                shared.hear(|c| c.navigated(&url));
                shared.change(|s| s.url = url);
            }
            "Page.frameStartedLoading" => shared.change(|s| s.loading = true),
            "Page.loadEventFired" => {
                let title = match cdp.upgrade() {
                    Some(cdp) => title(&cdp, &session).await,
                    None => String::new(),
                };
                shared.change(|s| {
                    s.loading = false;
                    s.title = title;
                });
            }
            _ => {}
        }
    }
}

async fn title(cdp: &Cdp, session: &str) -> String {
    let params = json!({ "expression": "document.title", "returnByValue": true });
    let answer = cdp.call(Some(session), "Runtime.evaluate", params).await.unwrap_or(Value::Null);
    answer["result"]["value"].as_str().unwrap_or_default().to_owned()
}

/// A screencast frame (JPEG, base64) as RGBA pixels; `None` if it isn't one.
fn decode(jpeg: &str) -> Option<BrowserFrame> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(jpeg).ok()?;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).ok()?.into_rgba8();
    let (width, height) = image.dimensions();
    Some(BrowserFrame { width, height, rgba: image.into_raw().into() })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn a_frame_decodes_to_rgba_and_junk_does_not() {
        let mut jpeg = Vec::new();
        let picture = image::RgbImage::from_pixel(4, 2, image::Rgb([200, 30, 30]));
        picture.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
        let frame = decode(&base64::engine::general_purpose::STANDARD.encode(&jpeg)).unwrap();
        assert_eq!((frame.width, frame.height, frame.rgba.len()), (4, 2, 4 * 2 * 4));
        assert!(frame.rgba[0] > 150 && frame.rgba[3] == 255, "red, opaque");
        assert!(decode("not base64!").is_none());
    }

    #[test]
    fn every_change_wakes_the_window() {
        let shared = Shared::default();
        let woken = Arc::new(AtomicU64::new(0));
        let counter = woken.clone();
        shared.set_notifier(Arc::new(move || _ = counter.fetch_add(1, Ordering::SeqCst)));
        shared.change(|s| s.url = "http://localhost/".into());
        assert_eq!((shared.version(), woken.load(Ordering::SeqCst)), (1, 1));
        assert_eq!(shared.url(), "http://localhost/");
    }
}
