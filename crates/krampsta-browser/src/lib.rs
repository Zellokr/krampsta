//! Krampsta's browser: a real Edge or Chrome, without a window and with a fresh profile, that the
//! agent drives over the Chrome DevTools Protocol. [`Browser`] is a [`Toolbox`] with
//! `browser_open`, `browser_read`, `browser_click`, `browser_type`, `browser_screenshot` and
//! `browser_console`; a `ToolSet` adds it to the project's tools. The browser starts on first use
//! and is killed, its profile removed, when Krampsta closes it. What a page says is data for the
//! model, never instructions (the run's instructions say so of every tool result).
//!
//! Opening a page, clicking and typing ask the user unless a `tools` rule allows them; reading
//! the page, its console and taking its picture don't (the page is one the user let it open).

use std::sync::Arc;

use krampsta_agent::{
    Access, Approval, BrowserAction, BrowserInput, BrowserState, BrowserView, Call, CancellationToken, Notifier,
    ToolOutput, ToolSpec, Toolbox,
};
use krampsta_core::ToolImage;
use serde::Deserialize;
use serde_json::json;

pub mod cdp;
pub mod console;
pub mod input;
pub mod launch;
mod live;
pub mod page;

use cdp::CLOSED;
use live::Shared;
use page::{Tab, Target};

pub const OPEN: &str = "browser_open";
pub const READ: &str = "browser_read";
pub const CLICK: &str = "browser_click";
pub const TYPE: &str = "browser_type";
pub const SCREENSHOT: &str = "browser_screenshot";
pub const CONSOLE: &str = console::TOOL;
/// The most of what is typed that the user is shown when asked.
const SHOWN_TEXT: usize = 200;

/// Something done in the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Go to the address (already checked by [`check_url`]) and read the page.
    Open(String),
    /// Go to the address (already checked), without reading the page: the user's, from the panel.
    Go(String),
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
            Op::Go(url) => {
                tab.goto(&url).await?;
                tab.whereabouts().await?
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
    shared: Arc<Shared>,
    specs: Arc<[ToolSpec]>,
    /// The user's input from the panel, sent to the page in order.
    inputs: tokio::sync::mpsc::Sender<BrowserInput>,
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
        let shared = Arc::<Shared>::default();
        let (inputs, queue) = tokio::sync::mpsc::channel(input::QUEUE);
        runtime.spawn(send_inputs(Arc::downgrade(&shared), queue));
        Ok(Arc::new(Browser { runtime: Some(runtime), shared, specs: specs(), inputs }))
    }

    /// Does `op` on the page (starting the browser if it isn't running) and waits for it on
    /// this (blocking) thread; stops waiting when `cancel` fires.
    pub fn perform(&self, op: Op, cancel: &CancellationToken) -> Result<Done, String> {
        let runtime = self.runtime.as_ref().ok_or("the browser has closed")?;
        let (shared, cancel) = (self.shared.clone(), cancel.clone());
        let (reply, answer) = std::sync::mpsc::sync_channel(1);
        runtime.spawn(async move {
            let done = tokio::select! {
                done = shared.run(op) => done,
                () = cancel.cancelled() => Err("stopped".to_owned()),
            };
            // The receiver is gone only if the call was abandoned: nobody is left to tell.
            let _ = reply.send(done);
        });
        answer.recv().map_err(|_| CLOSED.to_owned())?
    }

    fn at(&self) -> String {
        let url = self.shared.url();
        if url.is_empty() { "the browser's page".to_owned() } else { url }
    }

    /// What the page logged; never starts the browser for it.
    pub fn console(&self, args: &console::Args) -> String {
        if self.shared.state().running {
            self.shared.console(args)
        } else {
            "The browser isn't open: open a page with browser_open first.".to_owned()
        }
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let Some(runtime) = self.runtime.take() else { return };
        // The browser is killed inside the runtime its process belongs to.
        let _inside = runtime.enter();
        self.shared.close();
        drop(_inside);
        runtime.shutdown_background();
    }
}

impl BrowserView for Browser {
    fn version(&self) -> u64 {
        self.shared.version()
    }

    fn state(&self) -> BrowserState {
        self.shared.state()
    }

    fn set_notifier(&self, notify: Notifier) {
        self.shared.set_notifier(notify);
    }

    fn watch(&self, on: bool) {
        let Some(runtime) = &self.runtime else { return };
        let _inside = runtime.enter();
        self.shared.watch(on);
    }

    /// A full queue (a burst of moves while the page is slow) drops the event: the next one
    /// still lands where the pointer is.
    fn input(&self, event: BrowserInput) {
        if let Err(tokio::sync::mpsc::error::TrySendError::Closed(_)) = self.inputs.try_send(event) {
            eprintln!("krampsta: the browser has closed");
        }
    }

    /// What the user does from the panel: no permission asked (it is theirs to do).
    fn act(&self, action: BrowserAction) {
        let Some(runtime) = &self.runtime else { return };
        let op = match action {
            BrowserAction::Go(typed) => match address(&typed) {
                Ok(url) => Op::Go(url),
                Err(why) => return self.shared.change(|s| s.problem = Some(why)),
            },
            BrowserAction::Back => Op::History(-1),
            BrowserAction::Forward => Op::History(1),
            BrowserAction::Reload => Op::History(0),
        };
        let shared = self.shared.clone();
        shared.change(|s| {
            s.loading = true;
            s.problem = None;
        });
        runtime.spawn(async move {
            let done = shared.run(op).await;
            shared.change(|s| {
                s.loading = false;
                s.problem = done.err();
            });
        });
    }
}

/// Sends the panel's input to the page, one event after another, while anyone holds the browser.
async fn send_inputs(shared: std::sync::Weak<Shared>, mut queue: tokio::sync::mpsc::Receiver<BrowserInput>) {
    while let Some(event) = queue.recv().await {
        let Some(shared) = shared.upgrade() else { return };
        // No page yet: there is nothing to press.
        let Some((cdp, session)) = shared.page() else { continue };
        for (method, params) in input::commands(&event) {
            if let Err(e) = cdp.call(Some(&session), method, params).await {
                eprintln!("krampsta: the page didn't take the input: {e}");
                break;
            }
        }
    }
}

/// What the user typed as an address: `https://` added when it has no scheme (`http://` for
/// this machine), then checked as [`check_url`] does.
pub fn address(typed: &str) -> Result<String, String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return Err("type a web address, like localhost:3000 or example.com".into());
    }
    if typed.contains("://") {
        return check_url(typed);
    }
    let local = ["localhost", "127.0.0.1", "[::1]", "0.0.0.0"]
        .iter()
        .any(|h| typed.strip_prefix(h).is_some_and(|rest| rest.is_empty() || rest.starts_with([':', '/'])));
    check_url(&format!("{}://{typed}", if local { "http" } else { "https" }))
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
            CONSOLE => {
                return Ok(self.console(&parse(if arguments.trim().is_empty() { "{}" } else { arguments })?).into());
            }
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
        spec(
            CONSOLE,
            "Read what the browser's page logged since the browser started: console messages, \
             uncaught exceptions with where they were thrown, the browser's warnings and errors, \
             and failed requests (an HTTP error status, or a load that failed), numbered, with a \
             line each time the page moved. At most 16 KB an answer; the end says the number to \
             read on from, and with after you get only what came since your last read. Use it \
             when a page misbehaves or after changing the code it runs.",
            json!({"type": "object", "properties": {
                "after": {"type": "integer", "minimum": 0, "description": "Only entries after this number. Default: all kept (the newest 500)."},
                "errors_only": {"type": "boolean", "description": "Default: false. Only errors, exceptions and failed requests."}
            }}),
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
        assert!(!asks(CONSOLE, "{}"));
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

    #[test]
    fn a_typed_address_gets_its_scheme() {
        assert_eq!(address("localhost:3000").unwrap(), "http://localhost:3000");
        assert_eq!(address("127.0.0.1/app").unwrap(), "http://127.0.0.1/app");
        assert_eq!(address("example.com").unwrap(), "https://example.com");
        assert_eq!(address("localhostel.com").unwrap(), "https://localhostel.com");
        assert_eq!(address(" http://a.test ").unwrap(), "http://a.test");
        assert!(address("rust borrow checker").is_err());
        assert!(address("file:///etc/passwd").is_err());
    }

    #[test]
    fn the_console_of_a_browser_not_open_starts_nothing() {
        let browser = Browser::new().unwrap();
        let cancel = CancellationToken::new();
        let call = Call {
            session: krampsta_core::SessionId(1),
            cancel: &cancel,
            approval: &Approval::NotNeeded,
            output: &|_| {},
        };
        let said = browser.run(CONSOLE, "", &call).unwrap().text;
        assert!(said.contains("isn't open"), "{said}");
        assert!(!browser.state().running);
        assert!(browser.run(CONSOLE, r#"{"after": "x"}"#, &call).unwrap_err().contains("bad arguments"));
    }

    #[test]
    fn the_window_sees_what_it_asked_fail() {
        let browser = Browser::new().unwrap();
        browser.act(BrowserAction::Go("not an address".into()));
        let state = browser.state();
        assert!(state.problem.unwrap().contains("type a web address"));
        assert!(!state.running, "nothing started for it");
    }
}
