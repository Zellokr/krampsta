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
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 4096];
            let _ = stream.read(&mut request);
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                PAGE.len()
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
