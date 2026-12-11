//! What the agent does in the page: go to an address, read it (text, links and the elements it
//! can act on, numbered), click an element, type into one, take a picture of it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::cdp::Cdp;
use crate::launch::{HEIGHT, WIDTH};

/// The most of the page's text the model gets; the rest is said to be left out.
pub const MAX_TEXT: usize = 32 * 1024;
/// The most elements listed for the model to act on.
pub const MAX_ELEMENTS: usize = 150;
/// How long a page may take to load before the agent gets what it has.
const LOAD: Duration = Duration::from_secs(15);
/// How long to wait after a click or a key for the page to react (and maybe start leaving).
const SETTLE: Duration = Duration::from_millis(400);

/// The page the browser shows, as a DevTools session.
pub struct Tab {
    pub cdp: Arc<Cdp>,
    pub session: String,
}

impl Tab {
    /// Attaches to the browser's first page (or opens one) and sets its size.
    pub async fn open(cdp: Arc<Cdp>) -> Result<Tab, String> {
        let targets = cdp.call(None, "Target.getTargets", json!({})).await?;
        let page = targets["targetInfos"]
            .as_array()
            .and_then(|all| all.iter().find(|t| t["type"] == "page"))
            .and_then(|t| t["targetId"].as_str())
            .map(str::to_owned);
        let target = match page {
            Some(id) => id,
            None => {
                let made = cdp.call(None, "Target.createTarget", json!({ "url": "about:blank" })).await?;
                made["targetId"].as_str().ok_or("the browser opened no page")?.to_owned()
            }
        };
        let attached = cdp.call(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?;
        let session = attached["sessionId"].as_str().ok_or("the browser gave no page session")?.to_owned();
        let tab = Tab { cdp, session };
        tab.call("Page.enable", json!({})).await?;
        let size = json!({ "width": WIDTH, "height": HEIGHT, "deviceScaleFactor": 1, "mobile": false });
        tab.call("Emulation.setDeviceMetricsOverride", size).await?;
        Ok(tab)
    }

    /// Asks the page for what `browser_console` keeps: console messages and exceptions, the
    /// browser's own log, and its requests.
    pub async fn enable_log(&self) -> Result<(), String> {
        for domain in ["Runtime.enable", "Log.enable", "Network.enable"] {
            self.call(domain, json!({})).await?;
        }
        Ok(())
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, String> {
        self.cdp.call(Some(&self.session), method, params).await
    }

    /// Runs `script` in the page; its value, which must be JSON.
    async fn evaluate(&self, script: &str) -> Result<Value, String> {
        let params = json!({ "expression": script, "returnByValue": true, "awaitPromise": true });
        let answer = self.call("Runtime.evaluate", params).await?;
        if let Some(thrown) = answer.get("exceptionDetails") {
            let text = thrown["exception"]["description"].as_str().or(thrown["text"].as_str()).unwrap_or("an error");
            return Err(format!("the page's script failed: {text}"));
        }
        Ok(answer["result"]["value"].clone())
    }

    /// Goes to `url` and waits for it to load.
    pub async fn goto(&self, url: &str) -> Result<(), String> {
        let answer = self.call("Page.navigate", json!({ "url": url })).await?;
        if let Some(error) = answer["errorText"].as_str().filter(|e| !e.is_empty()) {
            return Err(format!("{url} didn't open: {error}"));
        }
        self.loaded().await;
        Ok(())
    }

    /// Back or forward in the page's history (`-1`, `1`), or a reload (`0`).
    pub async fn history(&self, step: i32) -> Result<(), String> {
        let script = match step {
            0 => "location.reload()",
            s if s < 0 => "history.back()",
            _ => "history.forward()",
        };
        self.evaluate(script).await?;
        tokio::time::sleep(SETTLE).await;
        self.loaded().await;
        Ok(())
    }

    /// Waits, at most [`LOAD`], until the document says it is complete.
    async fn loaded(&self) {
        let deadline = Instant::now() + LOAD;
        while Instant::now() < deadline {
            if let Ok(state) = self.evaluate("document.readyState").await
                && state == "complete"
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// The page as the model reads it.
    pub async fn read(&self) -> Result<String, String> {
        let script = format!("({READ})({MAX_ELEMENTS})");
        let page: Read = serde_json::from_value(self.evaluate(&script).await?)
            .map_err(|e| format!("the page couldn't be read: {e}"))?;
        Ok(page.describe())
    }

    /// The page's address.
    pub async fn url(&self) -> Result<String, String> {
        Ok(self.evaluate("location.href").await?.as_str().unwrap_or_default().to_owned())
    }

    /// The page's address and title.
    pub async fn place(&self) -> Result<(String, String), String> {
        let at: Value = self.evaluate("({ url: location.href, title: document.title })").await?;
        let text = |key: &str| at[key].as_str().unwrap_or_default().to_owned();
        Ok((text("url"), text("title")))
    }

    /// The page's address and title, for a short answer.
    pub async fn whereabouts(&self) -> Result<String, String> {
        let at: Value = self.evaluate("({ url: location.href, title: document.title })").await?;
        let (url, title) = (at["url"].as_str().unwrap_or(""), at["title"].as_str().unwrap_or(""));
        Ok(if title.is_empty() { url.to_owned() } else { format!("{title} — {url}") })
    }

    /// Clicks `target` where it is on the screen, as a person would.
    pub async fn click(&self, target: &Target) -> Result<String, String> {
        let found = self.evaluate(&format!("({LOCATE})({})", target.selector_json())).await?;
        let point: Located = serde_json::from_value(found).map_err(|_| target.missing())?;
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let event = json!({ "type": kind, "x": point.x, "y": point.y, "button": "left", "clickCount": 1 });
            self.call("Input.dispatchMouseEvent", event).await?;
        }
        tokio::time::sleep(SETTLE).await;
        self.loaded().await;
        Ok(format!("Clicked {} ({}). Now at {}.", target.shown(), point.what, self.whereabouts().await?))
    }

    /// Types `text` into `target` (emptied first if `clear`), then presses Enter if `submit`.
    pub async fn type_text(&self, target: &Target, text: &str, clear: bool, submit: bool) -> Result<String, String> {
        let focus = format!("({FOCUS})({}, {clear})", target.selector_json());
        let what: String = serde_json::from_value(self.evaluate(&focus).await?).map_err(|_| target.missing())?;
        self.call("Input.insertText", json!({ "text": text })).await?;
        if submit {
            for kind in ["keyDown", "keyUp"] {
                let key =
                    json!({ "type": kind, "key": "Enter", "code": "Enter", "windowsVirtualKeyCode": 13, "text": "\r" });
                self.call("Input.dispatchKeyEvent", key).await?;
            }
            tokio::time::sleep(SETTLE).await;
            self.loaded().await;
        }
        let submitted = if submit { " and pressed Enter" } else { "" };
        Ok(format!("Typed into {} ({what}){submitted}. Now at {}.", target.shown(), self.whereabouts().await?))
    }

    /// A PNG of what the page shows, base64.
    pub async fn screenshot(&self) -> Result<String, String> {
        let shot = self.call("Page.captureScreenshot", json!({ "format": "png" })).await?;
        shot["data"].as_str().map(str::to_owned).ok_or_else(|| "the browser sent no picture".into())
    }
}

/// An element the agent names: by the number `browser_read` gave it, or by a CSS selector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Element(u32),
    Selector(String),
}

impl Target {
    /// The CSS selector that finds it, as a JS string.
    fn selector_json(&self) -> String {
        let selector = match self {
            Target::Element(n) => format!("[data-krampsta=\"{n}\"]"),
            Target::Selector(s) => s.clone(),
        };
        Value::from(selector).to_string()
    }

    fn shown(&self) -> String {
        match self {
            Target::Element(n) => format!("[{n}]"),
            Target::Selector(s) => format!("`{s}`"),
        }
    }

    fn missing(&self) -> String {
        match self {
            Target::Element(n) => {
                format!("there is no element [{n}] on the page now: call browser_read again for the current numbers")
            }
            Target::Selector(s) => format!("nothing on the page matches `{s}`"),
        }
    }
}

#[derive(Deserialize)]
struct Located {
    x: f64,
    y: f64,
    what: String,
}

/// What [`READ`] returns.
#[derive(Debug, Deserialize)]
struct Read {
    url: String,
    title: String,
    text: String,
    elements: Vec<Element>,
    more: usize,
}

#[derive(Debug, Deserialize)]
struct Element {
    n: u32,
    what: String,
}

impl Read {
    fn describe(&self) -> String {
        let mut out = String::new();
        let title = if self.title.is_empty() { "(no title)" } else { &self.title };
        out.push_str(&format!("{title}\n{}\n\n", self.url));
        let text = self.text.trim();
        if text.len() > MAX_TEXT {
            let cut = (0..=MAX_TEXT).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
            out.push_str(&text[..cut]);
            out.push_str(&format!("\n… ({} more characters left out)\n", text.len() - cut));
        } else {
            out.push_str(text);
            out.push('\n');
        }
        if !self.elements.is_empty() {
            out.push_str("\nElements to act on (browser_click / browser_type take the number):\n");
            for element in &self.elements {
                out.push_str(&format!("[{}] {}\n", element.n, element.what));
            }
            if self.more > 0 {
                out.push_str(&format!("… and {} more not listed\n", self.more));
            }
        }
        out
    }
}

/// Reads the page: its visible text, and the visible elements one can act on, each marked with
/// a `data-krampsta` number (earlier marks are cleared, so numbers always match the last read).
const READ: &str = r#"(max) => {
  document.querySelectorAll('[data-krampsta]').forEach(e => e.removeAttribute('data-krampsta'));
  const seen = e => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e);
    return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; };
  const label = e => (e.getAttribute('aria-label') || e.innerText || e.value || e.placeholder
    || e.title || e.alt || e.name || '').replace(/\s+/g, ' ').trim().slice(0, 80);
  const pick = 'a[href], button, input:not([type=hidden]), textarea, select, summary, [role=button],'
    + ' [role=link], [role=checkbox], [role=tab], [role=menuitem], [contenteditable=""], [contenteditable=true]';
  const all = [...document.querySelectorAll(pick)].filter(seen);
  const elements = all.slice(0, max).map((e, i) => {
    const n = i + 1; e.setAttribute('data-krampsta', String(n));
    const tag = e.tagName.toLowerCase();
    const kind = tag === 'input' ? `input ${e.type || 'text'}` : tag;
    const extra = tag === 'a' ? ` → ${e.href}` : (e.disabled ? ' (disabled)' : '');
    return { n, what: `<${kind}> ${label(e)}${extra}` };
  });
  return { url: location.href, title: document.title, text: document.body ? document.body.innerText : '',
    elements, more: Math.max(0, all.length - max) };
}"#;

/// Scrolls the element into view; where its middle is on the screen, and what it is.
const LOCATE: &str = r#"(sel) => {
  const e = document.querySelector(sel); if (!e) return null;
  e.scrollIntoView({ block: 'center', inline: 'center' });
  const r = e.getBoundingClientRect();
  const what = `<${e.tagName.toLowerCase()}> ` + (e.innerText || e.value || e.getAttribute('aria-label') || '')
    .replace(/\s+/g, ' ').trim().slice(0, 60);
  return { x: r.left + r.width / 2, y: r.top + r.height / 2, what };
}"#;

/// Focuses the element (emptied first if asked); what it is.
const FOCUS: &str = r#"(sel, clear) => {
  const e = document.querySelector(sel); if (!e) return null;
  e.scrollIntoView({ block: 'center' }); e.focus();
  if (clear) {
    if ('value' in e) { e.value = ''; e.dispatchEvent(new Event('input', { bubbles: true })); }
    else if (e.isContentEditable) { e.textContent = ''; }
  }
  return `<${e.tagName.toLowerCase()}> ` + (e.getAttribute('aria-label') || e.placeholder || e.name || '');
}"#;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    #[test]
    fn a_read_lists_the_text_then_the_numbered_elements() {
        let page = Read {
            url: "http://localhost:3000/".into(),
            title: "Shop".into(),
            text: "Welcome\n".into(),
            elements: vec![Element { n: 1, what: "<button> Buy".into() }],
            more: 3,
        };
        let text = page.describe();
        assert!(text.starts_with("Shop\nhttp://localhost:3000/\n\nWelcome\n"));
        assert!(text.contains("[1] <button> Buy\n… and 3 more not listed"));
    }

    #[test]
    fn long_text_is_cut_on_a_character() {
        let page =
            Read { url: "u".into(), title: String::new(), text: "é".repeat(MAX_TEXT), elements: vec![], more: 0 };
        let text = page.describe();
        assert!(text.starts_with("(no title)\nu\n\n"));
        assert!(text.contains("more characters left out"));
    }

    #[test]
    fn a_target_becomes_a_safe_selector() {
        assert_eq!(Target::Element(4).selector_json(), r#""[data-krampsta=\"4\"]""#);
        // A quote in the selector can't break out of the script.
        assert_eq!(Target::Selector("a[title='x\"y']".into()).selector_json(), r#""a[title='x\"y']""#);
    }
}
