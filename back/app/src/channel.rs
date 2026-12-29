//! The loopback port that makes the app single-instance, lets it be driven from a terminal (one line in, one
//! line out) and carries the front's connection (PROTOCOL.md).

pub use instatray_shared::channel::{loopback, PORT};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

/// A listener on a loopback port: the app's own (PORT), or any free one (0) for the fake backs of the tests.
pub fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(loopback(port))
}

/// The port, for the first copy to run. None when another copy has it: that one was asked to show its window (or,
/// when nothing answers there, the port is someone else's: logged, since the app can't run without it).
pub fn claim() -> Option<TcpListener> {
    let busy = match bind(PORT) {
        Ok(l) => return Some(l),
        Err(e) => e,
    };
    match TcpStream::connect_timeout(&loopback(PORT), Duration::from_secs(2)) {
        Ok(mut s) => {
            let _ = s.write_all(b"\n");
            crate::log::write("Already running: asked that copy to show its window");
        }
        Err(e) => crate::log::write(format!("ERROR port {PORT} is taken ({busy}) and nothing answers there ({e})")),
    }
    None
}

/// A connection whose first line starts with "{": the front's hello. True = taken (it stays open, served on a
/// thread of its own); false = not a hello (the connection is dropped and logged).
pub trait Handoff: Send + Sync {
    fn take(&self, socket: TcpStream, input: BufReader<TcpStream>, first_line: &str) -> bool;
}

/// How long a new connection may take to send its first line.
const FIRST_LINE: Duration = Duration::from_secs(2);

/// Answers each connection on a thread of its own, forever (not a daemon in spirit: main waits on the tray's event
/// loop, and this keeps answering). A first line starting with "{" is offered to the front link; any other is one
/// of the old one-line text commands, answered with the command's reply. Each connection is read on its own
/// thread: a client that connects and says nothing, or a command that waits (a macOS permission prompt on a hard
/// link, a slow disk), must not stop the channel, the front's connection or a second launch's "show".
pub fn serve(
    listener: TcpListener,
    command: impl Fn(&str) -> String + Send + Sync + 'static,
    front: impl Handoff + 'static,
) {
    let command = Arc::new(command);
    let front = Arc::new(front);
    std::thread::Builder::new()
        .name("instance".into())
        .spawn(move || {
            for conn in listener.incoming() {
                let Ok(s) = conn else { continue };
                let (command, front) = (command.clone(), front.clone());
                let _ = std::thread::Builder::new().name("connection".into()).spawn(move || {
                    connection(s, &*command, &*front);
                });
            }
        })
        .expect("instance thread");
}

/// One connection: its first line decides whether it is the front's or a text command.
fn connection(s: TcpStream, command: &dyn Fn(&str) -> String, front: &dyn Handoff) {
    let _ = s.set_read_timeout(Some(FIRST_LINE));
    let Ok(read_half) = s.try_clone() else { return };
    let mut input = BufReader::new(read_half);
    let mut line = String::new();
    if input.read_line(&mut line).is_err() {
        return;
    }
    let line = line.trim_end_matches(['\r', '\n']).to_string();
    if line.starts_with('{') {
        // both halves: on Windows a cloned socket keeps the time limit it was cloned with, so clearing it on one
        // left the reading half with FIRST_LINE for good, and a front silent that long (a file picker open, its
        // window hidden) lost its connection
        let _ = s.set_read_timeout(None);
        let _ = input.get_ref().set_read_timeout(None);
        if !front.take(s, input, &line) {
            crate::log::write(format!(
                "Channel: a JSON line that isn't the front's hello: {}",
                crate::log::excerpt(&line)
            ));
        }
        return;
    }
    let reply = command(line.trim());
    let mut s = s;
    let _ = s.write_all(format!("{reply}\n").as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Takes any "{" line and then echoes every line it reads, as long as the connection lasts.
    struct Echo;

    impl Handoff for Echo {
        fn take(&self, mut socket: TcpStream, mut input: BufReader<TcpStream>, _: &str) -> bool {
            std::thread::spawn(move || {
                let mut line = String::new();
                while input.read_line(&mut line).is_ok_and(|n| n > 0) {
                    let _ = socket.write_all(line.as_bytes());
                    line.clear();
                }
            });
            true
        }
    }

    #[test]
    fn the_front_may_stay_silent_longer_than_the_first_line_may_take() {
        let listener = bind(0).unwrap();
        let port = listener.local_addr().unwrap().port();
        serve(listener, |_| String::new(), Echo);
        let mut s = TcpStream::connect(loopback(port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(b"{\"hello\":\"front\"}\n").unwrap();
        std::thread::sleep(FIRST_LINE + Duration::from_millis(600));
        s.write_all(b"still here\n").unwrap();
        let mut answer = String::new();
        BufReader::new(s).read_line(&mut answer).unwrap();
        assert_eq!(answer, "still here\n", "the connection was dropped while the front said nothing");
    }
}
