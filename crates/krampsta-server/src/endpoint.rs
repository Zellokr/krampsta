//! Where `krampsta-server run` takes connections on its own machine: a TCP port on 127.0.0.1
//! and a token, both in `endpoint.json` in its folder, which only the account can read. A
//! connection proves it read it with `{"token":"…"}` as its first line; from then on it speaks
//! the protocol (`krampsta-remote`). `krampsta-server stdio` is what connects, for `ssh`.
//!
//! One path on every system: a Unix socket would do on Linux and macOS, but not on Windows.

use std::io::{BufReader, BufWriter, Write as _};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, sync_channel};
use std::thread::JoinHandle;

use krampsta_remote::{ClientMsg, ProtocolError, ServerMsg, encode, read};
use serde::{Deserialize, Serialize};

use crate::hub::{CLIENT_QUEUE, Input};

/// What `endpoint.json` holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Address {
    pub port: u16,
    pub token: String,
}

/// The first line of a connection.
#[derive(Serialize, Deserialize)]
pub struct Knock {
    pub token: String,
}

/// `endpoint.json` in the server's folder `dir`.
pub fn file(dir: &Path) -> PathBuf {
    dir.join("endpoint.json")
}

/// The address a running server wrote in `dir`, if it wrote one.
pub fn address(dir: &Path) -> Option<Address> {
    let text = std::fs::read_to_string(file(dir)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Listens on a port of 127.0.0.1, writes its address in `dir` and hands every connection that
/// knocks with the token to the hub.
pub fn listen(dir: &Path, hub: Sender<Input>) -> std::io::Result<JoinHandle<()>> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let address = Address { port: listener.local_addr()?.port(), token: token() };
    write_private(&file(dir), &serde_json::to_vec(&address).map_err(std::io::Error::other)?)?;
    let token = address.token;
    let clients = AtomicU64::new(1);
    Ok(std::thread::spawn(move || {
        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    let client = clients.fetch_add(1, Ordering::Relaxed);
                    let (hub, token) = (hub.clone(), token.clone());
                    std::thread::spawn(move || serve(stream, client, &token, &hub));
                }
                Err(e) => crate::log::say(format_args!("a connection failed: {e}")),
            }
        }
    }))
}

/// One connection: its knock, then its messages to the hub until it closes, and the hub's lines
/// back through a queue of its own.
fn serve(stream: TcpStream, client: u64, token: &str, hub: &Sender<Input>) {
    let Ok(writer) = stream.try_clone() else { return };
    let Ok(closer) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    let knocked = matches!(read::<Knock>(&mut reader), Ok(Some(knock)) if same(&knock.token, token));
    if !knocked {
        let refused = ServerMsg::Error { id: None, message: "this connection didn't give the server's token".into() };
        if let Ok(line) = encode(&refused) {
            // Refused either way: whether it heard why doesn't change that.
            let _ = (&writer).write_all(line.as_bytes());
        }
        return;
    }
    let (lines, queued) = sync_channel::<String>(CLIENT_QUEUE);
    std::thread::spawn(move || {
        let mut out = BufWriter::new(writer);
        for line in queued {
            if out.write_all(line.as_bytes()).and_then(|()| out.flush()).is_err() {
                break;
            }
        }
        // The hub let it go: what it was told has gone out, and the connection ends.
        let _ = out.get_ref().shutdown(Shutdown::Both);
    });
    // Ends the connection at once (a client too far behind): the read below returns.
    let close = Box::new(move || {
        // Already closed by the other side is as good as closed.
        let _ = closer.shutdown(Shutdown::Both);
    });
    if hub.send(Input::Connected { client, lines, close }).is_err() {
        return;
    }
    loop {
        let input = match read::<ClientMsg>(&mut reader) {
            Ok(Some(message)) => Input::Message { client, message },
            Ok(None) | Err(ProtocolError::Io(_)) => break,
            Err(e) => Input::Garbled { client, why: e.to_string() },
        };
        let garbled = matches!(input, Input::Garbled { .. });
        if hub.send(input).is_err() || garbled {
            break;
        }
    }
    // The hub gone, there is no one to tell.
    let _ = hub.send(Input::Disconnected { client });
}

/// Whether two tokens are equal, comparing every byte whatever differs first.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// 128 random bits as hex.
fn token() -> String {
    use std::hash::{BuildHasher, RandomState};
    let half = || RandomState::new().hash_one(std::time::SystemTime::now());
    format!("{:016x}{:016x}", half(), half())
}

/// Writes `bytes` to `path` so only this account can read it: whole or not at all.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let partial = path.with_extension("json.partial");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    // On Windows the account's own data folder is already its alone.
    let mut file = options.open(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_compare_whole_and_differ_each_time() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd") && !same("abc", "ab"));
        let (a, b) = (token(), token());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }

    #[test]
    fn the_address_is_written_whole_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let address = Address { port: 4100, token: token() };
        write_private(&file(dir.path()), &serde_json::to_vec(&address).unwrap()).unwrap();
        assert_eq!(super::address(dir.path()), Some(address));
        assert!(!dir.path().join("endpoint.json.partial").exists());
    }
}
