#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The real browser on this machine against a page served here: open, read, type, click, the
//! script's change, a picture. Ignored by default (it needs Edge or Chrome):
//! `cargo test -p krampsta-browser -- --ignored`.

use std::io::{Read, Write};
use std::net::TcpListener;

use krampsta_agent::CancellationToken;
use krampsta_browser::page::Target;
use krampsta_browser::{Browser, Op};

const PAGE: &str = r#"<!doctype html><title>Greeter</title>
<h1>Hello</h1>
<input id="name" placeholder="Your name">
<button onclick="document.querySelector('h1').textContent = 'Hello, ' + document.querySelector('#name').value">Greet</button>
<a href="/other">Other page</a>"#;

/// Serves [`PAGE`] to every request, on a free port; its address.
fn serve() -> String {
    serve_page(PAGE)
}

/// Serves `page` to every request, on a free port; its address.
fn serve_page(page: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                page.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    address
}

#[test]
#[ignore = "needs Edge or Chrome"]
fn the_agent_reads_types_clicks_and_sees_the_page() {
    let address = serve();
    let browser = Browser::new().unwrap();
    let cancel = CancellationToken::new();

    let read = browser.perform(Op::Open(address.clone()), &cancel).unwrap().text;
    assert!(read.starts_with(&format!("Greeter\n{address}")), "{read}");
    assert!(read.contains("Hello"));
    assert!(read.contains("[1] <input text> Your name"), "{read}");
    assert!(read.contains("[2] <button> Greet"), "{read}");
    assert!(read.contains("[3] <a> Other page →"), "{read}");

    let typed = Op::Type { target: Target::Element(1), text: "Ada".into(), clear: true, submit: false };
    browser.perform(typed, &cancel).unwrap();
    let clicked = browser.perform(Op::Click(Target::Element(2)), &cancel).unwrap().text;
    assert!(clicked.starts_with("Clicked [2] (<button> Greet)"), "{clicked}");
    let read = browser.perform(Op::Read, &cancel).unwrap().text;
    assert!(read.contains("Hello, Ada"), "the button's script ran: {read}");

    let missing = browser.perform(Op::Click(Target::Element(99)), &cancel).unwrap_err();
    assert!(missing.contains("no element [99]"), "{missing}");

    let shot = browser.perform(Op::Screenshot, &cancel).unwrap();
    let png = shot.png.expect("a picture");
    assert!(png.starts_with("iVBORw0KGgo"), "base64 of a PNG");

    let gone = browser.perform(Op::Click(Target::Element(3)), &cancel).unwrap().text;
    assert!(gone.contains("/other"), "{gone}");
    let back = browser.perform(Op::History(-1), &cancel).unwrap().text;
    assert!(back.starts_with("Greeter"), "{back}");
}

#[test]
#[ignore = "needs Edge or Chrome"]
fn the_window_watches_the_page_live_and_steers_it() {
    use krampsta_agent::{BrowserAction, BrowserView};
    use std::time::{Duration, Instant};

    let address = serve();
    let browser = Browser::new().unwrap();
    let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = woken.clone();
    browser.set_notifier(std::sync::Arc::new(move || _ = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    browser.watch(true);
    let typed = address.trim_start_matches("http://").to_owned();
    browser.act(BrowserAction::Go(typed));

    let wait = |what: &str, done: &dyn Fn(&krampsta_agent::BrowserState) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let state = browser.state();
            if done(&state) {
                return state;
            }
            assert!(Instant::now() < deadline, "never {what}: {state:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let state = wait("showed the page", &|s| s.frame.is_some() && !s.loading && s.title == "Greeter");
    assert_eq!(state.url, address);
    let frame = state.frame.unwrap();
    assert_eq!((frame.width, frame.height), (1280, 800));
    assert!(state.running && state.problem.is_none());
    assert!(woken.load(std::sync::atomic::Ordering::SeqCst) > 0, "the window was woken");

    // The agent changes the page: a new picture follows on its own.
    let cancel = CancellationToken::new();
    let typed = Op::Type { target: Target::Selector("#name".into()), text: "Ada".into(), clear: true, submit: false };
    browser.perform(typed, &cancel).unwrap();
    wait("sent a new picture", &|s| s.frame.as_ref().is_some_and(|f| !f.same(&frame)));

    browser.act(BrowserAction::Go(format!("{address}other")));
    wait("followed the link", &|s| s.url.ends_with("/other") && !s.loading);
    browser.act(BrowserAction::Back);
    wait("went back", &|s| s.url == address && !s.loading);
}

const FIELD: &str = r#"<!doctype html><title>Field</title>
<body style="margin:0">
<input id="f" style="position:absolute;left:0;top:0;width:400px;height:40px">
<p id="out" style="position:absolute;top:60px">value:</p>
<div style="height:4000px"></div>
<script>
f.oninput = () => out.textContent = 'value:' + f.value;
onscroll = () => document.title = 'scrolled';
</script>"#;

#[test]
#[ignore = "needs Edge or Chrome"]
fn the_users_mouse_wheel_and_keys_reach_the_page() {
    use krampsta_agent::{BrowserInput, BrowserKey, BrowserView, PointerPhase};
    use std::time::{Duration, Instant};

    let address = serve_page(FIELD);
    let browser = Browser::new().unwrap();
    let cancel = CancellationToken::new();
    browser.perform(Op::Open(address), &cancel).unwrap();
    let read_until = |what: &str, done: &dyn Fn(&str) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let read = browser.perform(Op::Read, &cancel).unwrap().text;
            if done(&read) {
                return;
            }
            assert!(Instant::now() < deadline, "never {what}: {read}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        browser.input(BrowserInput::Pointer { phase, x: 100.0, y: 20.0, clicks: 1 });
    }
    let key = |key| BrowserInput::Key { key, shift: false };
    for event in [key(BrowserKey::Text("h".into())), key(BrowserKey::Text("i".into()))] {
        browser.input(event);
    }
    read_until("typed in the field", &|r| r.contains("value:hi"));
    browser.input(key(BrowserKey::Command('a')));
    browser.input(key(BrowserKey::Text("ok".into())));
    read_until("replaced the selection", &|r| r.contains("value:ok"));
    browser.input(key(BrowserKey::Backspace));
    read_until("deleted a character", &|r| r.contains("value:o\n") || r.ends_with("value:o"));

    browser.input(BrowserInput::Wheel { x: 200.0, y: 300.0, dx: 0.0, dy: 600.0 });
    read_until("scrolled", &|r| r.starts_with("scrolled"));
}

const NOISY: &str = r#"<!doctype html><title>Noisy</title>
<script>
console.log('booted', 42);
console.warn('deprecated thing');
fetch('/missing.json');
fetch('REFUSED');
setTimeout(() => { throw new TypeError('x is undefined'); }, 0);
</script>"#;

#[test]
#[ignore = "needs Edge or Chrome"]
fn the_console_reads_messages_exceptions_and_failed_requests() {
    use krampsta_agent::{Approval, Call, Toolbox};
    use std::time::{Duration, Instant};

    // A port nothing listens on, for a request that is refused.
    let refused = {
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/api", closed.local_addr().unwrap())
    };
    let page: &'static str = NOISY.replace("REFUSED", &refused).leak();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 4096];
            let n = stream.read(&mut request).unwrap_or(0);
            let missing = String::from_utf8_lossy(&request[..n]).starts_with("GET /missing.json");
            let (status, body) = if missing { ("404 Not Found", "nope") } else { ("200 OK", page) };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });

    let browser = Browser::new().unwrap();
    let cancel = CancellationToken::new();
    let call =
        Call { session: krampsta_core::SessionId(1), cancel: &cancel, approval: &Approval::NotNeeded, output: &|_| {} };
    browser.perform(Op::Open(address.clone()), &cancel).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let read = loop {
        let read = browser.run("browser_console", "{}", &call).unwrap().text;
        if (read.contains("exception") && read.contains("ERR_CONNECTION_REFUSED")) || Instant::now() > deadline {
            break read;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(read.contains(&format!("page: now at {address}")), "{read}");
    assert!(read.contains("log: booted 42"), "{read}");
    assert!(read.contains("warning: deprecated thing"), "{read}");
    assert!(read.contains(&format!("request failed: GET {address}missing.json → 404 Not Found")), "{read}");
    assert!(read.contains(&format!("request failed: GET {refused} → net::ERR_CONNECTION_REFUSED")), "{read}");
    assert!(
        read.contains("exception: Uncaught TypeError: x is undefined")
            || read.contains("exception: TypeError: x is undefined"),
        "{read}"
    );

    let errors = browser.run("browser_console", r#"{"errors_only": true}"#, &call).unwrap().text;
    assert!(!errors.contains("booted") && errors.contains("404"), "{errors}");
    let last: u64 = read.rsplit("after ").next().unwrap().split(' ').next().unwrap().parse().unwrap();
    let since = browser.run("browser_console", &format!(r#"{{"after": {last}}}"#), &call).unwrap().text;
    assert_eq!(since, format!("The page logged nothing after entry {last}."));
}
