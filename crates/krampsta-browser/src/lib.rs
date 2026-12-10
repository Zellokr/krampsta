//! Krampsta's browser: a real Edge or Chrome, without a window and with a fresh profile, that the
//! agent drives over the Chrome DevTools Protocol. [`Browser`] is a [`Toolbox`] with
//! `browser_open`, `browser_read`, `browser_click`, `browser_type` and `browser_screenshot`; a
//! `ToolSet` adds it to the project's tools. The browser starts on first use and is killed, its
//! profile removed, when Krampsta closes it. What a page says is data for the model, never
//! instructions (the run's instructions say so of every tool result).
//!
//! Opening a page, clicking and typing ask the user unless a `tools` rule allows them; reading
//! the page and taking its picture don't (the page is one the user let it open).

use std::sync::{Arc, Mutex, PoisonError};

use krampsta_agent::{Access, Approval, Call, CancellationToken, ToolOutput, ToolSpec, Toolbox};
use krampsta_core::ToolImage;
use serde::Deserialize;
use serde_json::json;

pub mod cdp;
pub mod launch;
pub mod page;

use cdp::{CLOSED, Cdp};
use launch::Launched;
use page::{Tab, Target};

pub const OPEN: &str = "browser_open";
pub const READ: &str = "browser_read";
pub const CLICK: &str = "browser_click";
pub const TYPE: &str = "browser_type";
pub const SCREENSHOT: &str = "browser_screenshot";
/// The most of what is typed that the user is shown when asked.
const SHOWN_TEXT: usize = 200;

/// The browser while it runs, and the page it shows.
struct Live {
    tab: Tab,
    /// Last: the page's socket closes before the process is killed.
    _launched: Launched,
}

/// Something done in the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Go to the address (already checked by [`check_url`]) and read the page.
    Open(String),
    Read,
    Click(Target),
    Type {
        target: Target,
        text: String,
        clear: bool,
        submit: bool,
    },
    Screenshot,
    /// Back (`-1`), forward (`1`) or reload (`0`).
    History(i32),
}

/// What an [`Op`] gives back: text, and a PNG (base64) for a screenshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    pub text: String,
    pub png: Option<String>,
}

impl Op {
    async fn on(self, tab: &Tab) -> Result<Done, String> {
        let text = match self {
            Op::Open(url) => {
                tab.goto(&url).await?;
                tab.read().await?
            }
            Op::Read => tab.read().await?,
            Op::Click(target) => tab.click(&target).await?,
            Op::Type { target, text, clear, submit } => tab.type_text(&target, &text, clear, submit).await?,
            Op::Screenshot => {
                let png = tab.screenshot().await?;
                let text = format!("A picture of {}.", tab.whereabouts().await?);
                return Ok(Done { text, png: Some(png) });
            }
            Op::History(step) => {
                tab.history(step).await?;
                tab.whereabouts().await?
            }
        };
        Ok(Done { text, png: None })
    }
}

/// The agent's browser. Cheap until first used.
pub struct Browser {
    runtime: Option<tokio::runtime::Runtime>,
    live: Arc<tokio::sync::Mutex<Option<Live>>>,
    specs: Arc<[ToolSpec]>,
    /// The page's address after the last call, for what the user is asked.
    at: Arc<Mutex<String>>,
}

impl Browser {
    /// Ready to start the browser when a tool first needs it. Err: no runtime for it.
    pub fn new() -> Result<Arc<Browser>, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("krampsta-browser")
            .enable_all()
            .build()
            .map_err(|e| format!("the browser's runtime can't start: {e}"))?;
        Ok(Arc::new(Browser { runtime: Some(runtime), live: Arc::default(), specs: specs(), at: Arc::default() }))
    }

    /// Runs `op` on the page (starting the browser if it isn't running) and waits for it on
    /// this (blocking) thread; stops waiting when `cancel` fires.
    /// Does `op` on the page (starting the browser if it isn't running) and waits for it on
    /// this (blocking) thread; stops waiting when `cancel` fires.
    pub fn perform(&self, op: Op, cancel: &CancellationToken) -> Result<Done, String> {
        let runtime = self.runtime.as_ref().ok_or("the browser has closed")?;
        let (live, at, cancel) = (self.live.clone(), self.at.clone(), cancel.clone());
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        runtime.spawn(async move {
            let work = async {
                let mut guard = live.lock().await;
                let running = guard.as_ref().is_some_and(|l| l.tab.cdp.is_open());
                if !running {
                    // A browser that closed (or crashed) is started afresh.
                    *guard = None;
                    let launched = launch::start().await?;
                    let cdp = Cdp::connect(&launched.socket).await?;
                    let tab = Tab::open(cdp).await?;
                    *guard = Some(Live { tab, _launched: launched });
                }
                let Some(running) = guard.as_ref() else { return Err(CLOSED.to_owned()) };
                let done = op.on(&running.tab).await;
                if let Ok(url) = running.tab.url().await {
                    *at.lock().unwrap_or_else(PoisonError::into_inner) = url;
                }
                done
            };
            let done = tokio::select! {
                done = work => done,
                () = cancel.cancelled() => Err("stopped".to_owned()),
            };
            // The receiver is gone only if the call was abandoned: nobody is left to tell.
            let _ = reply.send(done);
        });
        answer.recv().map_err(|_| CLOSED.to_owned())?
    }

    fn at(&self) -> String {
        let at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        if at.is_empty() { "the browser's page".to_owned() } else { at.clone() }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let Some(runtime) = self.runtime.take() else { return };
        // The browser is killed inside the runtime its process belongs to.
        if let Ok(mut live) = self.live.try_lock() {
            let _inside = runtime.enter();
            live.take();
        }
        runtime.shutdown_background();
    }
}

#[derive(Deserialize)]
struct OpenArgs {
    url: String,
}

#[derive(Deserialize)]
struct TargetArgs {
    element: Option<u32>,
    selector: Option<String>,
}

impl TargetArgs {
    fn target(self) -> Result<Target, String> {
        match (self.element, self.selector) {
            (Some(n), None) => Ok(Target::Element(n)),
            (None, Some(s)) if !s.trim().is_empty() => Ok(Target::Selector(s)),
            (Some(_), Some(_)) => Err("give `element` or `selector`, not both".into()),
            _ => Err("give `element` (a number from browser_read) or a CSS `selector`".into()),
        }
    }
}

#[derive(Deserialize)]
struct TypeArgs {
    #[serde(flatten)]
    target: TargetArgs,
    text: String,
    #[serde(default = "yes")]
    clear: bool,
    #[serde(default)]
    submit: bool,
}

fn yes() -> bool {
    true
}

fn parse<T: for<'de> Deserialize<'de>>(arguments: &str) -> Result<T, String> {
    serde_json::from_str(arguments).map_err(|e| format!("bad arguments: {e}"))
}

/// The address, if the browser opens it: http and https only (no files, no `javascript:`).
pub fn check_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    let scheme = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("http" | "https") if url.len() > "https://".len() - 1 => Ok(url.to_owned()),
        Some(other) => Err(format!("only http and https pages open in the browser, not `{other}:`")),
        None => Err(format!("`{url}` is not a URL: start it with http:// or https://")),
    }
}

impl Toolbox for Browser {
    fn specs(&self) -> Arc<[ToolSpec]> {
        self.specs.clone()
    }

    fn run(&self, name: &str, arguments: &str, call: &Call<'_>) -> Result<ToolOutput, String> {
        let op = match name {
            OPEN => Op::Open(check_url(&parse::<OpenArgs>(arguments)?.url)?),
            READ => Op::Read,
            CLICK => Op::Click(parse::<TargetArgs>(arguments)?.target()?),
            TYPE => {
                let args: TypeArgs = parse(arguments)?;
                Op::Type { target: args.target.target()?, text: args.text, clear: args.clear, submit: args.submit }
            }
            SCREENSHOT => Op::Screenshot,
            other => return Err(format!("there is no tool named `{other}`")),
        };
        let done = self.perform(op, call.cancel)?;
        let image = done.png.map(|data| ToolImage { media_type: "image/png".into(), data: data.into() });
        Ok(ToolOutput { text: done.text, change: None, image })
    }

    /// What the browser asks of its own accord, before the user's rules (which a `ToolSet`
    /// applies on top: `deny` wins, `allow` stops the asking).
    fn check(&self, name: &str, arguments: &str) -> Access {
        let ask = |what: String| Access::Ask { what };
        match name {
            OPEN => match parse::<OpenArgs>(arguments).and_then(|a| check_url(&a.url)) {
                Ok(url) => ask(format!("open {url} in Krampsta's browser\nWhat the page says goes to the model.")),
                // Bad arguments fail in `run`, before anything opens.
                Err(_) => Access::Allow(Approval::NotNeeded),
            },
            CLICK => match parse::<TargetArgs>(arguments).and_then(TargetArgs::target) {
                Ok(target) => ask(format!("click {} on {}", shown(&target), self.at())),
                Err(_) => Access::Allow(Approval::NotNeeded),
            },
            TYPE => match parse::<TypeArgs>(arguments) {
                Ok(args) => {
                    let submit = if args.submit { ", then press Enter" } else { "" };
                    let text = short(&args.text);
                    match args.target.target() {
                        Ok(target) => ask(format!("type “{text}” into {} on {}{submit}", shown(&target), self.at())),
                        Err(_) => Access::Allow(Approval::NotNeeded),
                    }
                }
                Err(_) => Access::Allow(Approval::NotNeeded),
            },
            _ => Access::Allow(Approval::NotNeeded),
        }
    }
}

fn shown(target: &Target) -> String {
    match target {
        Target::Element(n) => format!("element [{n}]"),
        Target::Selector(s) => format!("`{s}`"),
    }
}

/// `text`, cut to what the user is shown.
fn short(text: &str) -> String {
    match text.char_indices().nth(SHOWN_TEXT) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}

/// The tools' descriptions and argument schemas, as sent to the provider (built once).
fn specs() -> Arc<[ToolSpec]> {
    let target = json!({
        "element": {"type": "integer", "minimum": 1, "description": "The element's number in the last browser_read."},
        "selector": {"type": "string", "description": "A CSS selector, if the element has no number."}
    });
    let spec = |name: &str, description: &str, parameters| ToolSpec {
        name: name.to_owned(),
        description: description.to_owned(),
        parameters,
    };
    let mut type_params = target.as_object().cloned().unwrap_or_default();
    type_params.insert("text".into(), json!({"type": "string", "description": "What to type."}));
    type_params
        .insert("clear".into(), json!({"type": "boolean", "description": "Default: true. Empty the field first."}));
    type_params.insert(
        "submit".into(),
        json!({"type": "boolean", "description": "Default: false. Press Enter after typing."}),
    );
    Arc::from([
        spec(
            OPEN,
            "Open a web page (http or https) in Krampsta's browser, a real Chrome or Edge that runs \
             JavaScript, and read it: its text and the elements you can act on, numbered. The user \
             sees the page in the side panel and must allow each page unless a rule does. Use it for \
             pages that need a browser (the project's dev server on localhost, apps, pages built by \
             scripts); for plain documents fetch_url is lighter. The browser is fresh: it is signed \
             in nowhere.",
            json!({"type": "object", "properties": {"url": {"type": "string", "description": "The full address, with http:// or https://."}}, "required": ["url"]}),
        ),
        spec(
            READ,
            "Read the browser's current page again: its text and the elements you can act on, \
             numbered. Numbers change after each read: use the latest.",
            json!({"type": "object", "properties": {}}),
        ),
        spec(
            CLICK,
            "Click an element of the browser's page, as a person would (it scrolls to it first). \
             The user must allow it unless a rule does. Then read the page to see what changed.",
            json!({"type": "object", "properties": target}),
        ),
        spec(
            TYPE,
            "Type text into a field of the browser's page (an input, a text area, an editable \
             element), optionally pressing Enter after. The user must allow it unless a rule does. \
             Never type passwords, card numbers or other secrets.",
            json!({"type": "object", "properties": type_params, "required": ["text"]}),
        ),
        spec(
            SCREENSHOT,
            "Take a picture of what the browser's page shows (1280×800), to check a layout or \
             something text doesn't say.",
            json!({"type": "object", "properties": {}}),
        ),
    ])
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn only_web_addresses_open() {
        assert_eq!(check_url(" http://localhost:3000 ").unwrap(), "http://localhost:3000");
        assert!(check_url("file:///C:/secrets.txt").unwrap_err().contains("`file:`"));
        assert!(check_url("javascript:alert(1)").unwrap_err().contains("not a URL"));
        assert!(check_url("example.com").is_err());
    }

    #[test]
    fn acting_asks_and_reading_does_not() {
        let browser = Browser::new().unwrap();
        let asks = |name, args| matches!(browser.check(name, args), Access::Ask { .. });
        assert!(asks(OPEN, r#"{"url": "https://example.com"}"#));
        assert!(asks(CLICK, r#"{"element": 3}"#));
        assert!(asks(TYPE, r##"{"selector": "#q", "text": "rust", "submit": true}"##));
        assert!(!asks(READ, "{}"));
        assert!(!asks(SCREENSHOT, "{}"));
        let Access::Ask { what } = browser.check(TYPE, r#"{"element": 2, "text": "hi", "submit": true}"#) else {
            panic!("typing asks")
        };
        assert_eq!(what, "type “hi” into element [2] on the browser's page, then press Enter");
    }

    #[test]
    fn a_target_is_a_number_or_a_selector_never_both() {
        let target = |args| parse::<TargetArgs>(args).and_then(TargetArgs::target);
        assert_eq!(target(r#"{"element": 7}"#).unwrap(), Target::Element(7));
        assert_eq!(target(r##"{"selector": "#go"}"##).unwrap(), Target::Selector("#go".into()));
        assert!(target(r#"{"element": 1, "selector": "a"}"#).is_err());
        assert!(target("{}").is_err());
        let typed: TypeArgs = parse(r#"{"element": 1, "text": "x"}"#).unwrap();
        assert!(typed.clear && !typed.submit);
    }

    #[test]
    fn long_text_is_cut_for_the_user() {
        assert_eq!(short("abc"), "abc");
        assert_eq!(short(&"x".repeat(SHOWN_TEXT + 5)).chars().count(), SHOWN_TEXT + 1);
    }
}
