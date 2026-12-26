//! The loopback port that makes the app single-instance, lets it be driven from a terminal (one line in, one
//! line out) and carries the front's connection (PROTOCOL.md). (Port of ControlChannel.java.)

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::time::Duration;

pub const PORT: u16 = 48623;

fn addr() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, PORT))
}

/// A listener on another loopback port (0 = any free one): the fake back of the front's tests.
pub fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
}

/// The port, for the first copy to run. None when another copy has it: that one was asked to show its window.
pub fn claim() -> Option<TcpListener> {
    match TcpListener::bind(addr()) {
        Ok(l) => Some(l),
        Err(_) => {
            if let Ok(mut s) = TcpStream::connect_timeout(&addr(), Duration::from_secs(2)) {
                let _ = s.write_all(b"\n");
            }
            None
        }
    }
}

/// A connection whose first line may be the front's hello: true = taken (it stays open on its own thread).
pub trait Handoff: Send + Sync {
    fn take(&self, socket: TcpStream, input: BufReader<TcpStream>, first_line: &str) -> bool;
}

/// Answers each line with the command's reply, forever, on a thread of its own (not a daemon in spirit: main
/// waits on the tray's event loop, and this keeps answering). A first line starting with "{" is offered to the
/// front link first; the old one-line text commands keep working next to it.
pub fn serve(listener: TcpListener, command: impl Fn(&str) -> String + Send + Sync + 'static, front: impl Handoff + 'static) {
    let command = std::sync::Arc::new(command);
    std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(s) = conn else { continue };
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let Ok(read_half) = s.try_clone() else { continue };
                let mut input = BufReader::new(read_half);
                let mut line = String::new();
                if input.read_line(&mut line).is_err() {
                    continue;
                }
                let line = line.trim_end_matches(['\r', '\n']).to_string();
                if line.starts_with('{') {
                    let _ = s.set_read_timeout(None);
                    // taken, or a JSON line that isn't a hello: nothing to answer
                    front.take(s, input, &line);
                    continue;
                }
                // each command on its own short thread: one that waits (a macOS permission prompt on a hard link,
                // a slow disk) must not stop the channel, the front's connection or a second launch's "show"
                let command = command.clone();
                let _ = std::thread::Builder::new().name("command".into()).spawn(move || {
                    let reply = command(line.trim());
                    let mut s = s;
                    let _ = s.write_all(format!("{reply}\n").as_bytes());
                });
            }
        })
        .expect("instance thread");
}
