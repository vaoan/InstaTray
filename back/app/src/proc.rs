//! Running other programs: to the end for their answer, or started and left alone. (Port of Proc.java.)
//! Every short process the app runs goes through here; the long-running ones with live output (the download
//! tools, ffmpeg, the native helper, the front) have their own code.

use std::io::{self, Read};
use std::process::{Command, Stdio};

/// How a program ended and everything it printed (standard output and error together).
pub struct Output {
    pub exit: i32,
    pub text: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.exit == 0
    }
}

pub fn command(cmd: &[String], env: &[(String, String)]) -> Command {
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]);
    for (k, v) in env {
        c.env(k, v);
    }
    no_window(&mut c);
    c
}

/// Windows: no console window flashing up for each program the tray app runs.
#[cfg(windows)]
pub fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    c.creation_flags(CREATE_NO_WINDOW);
}

/// Elsewhere programs open no window.
#[cfg(not(windows))]
pub fn no_window(_: &mut Command) {}

/// Runs the command to its end with nothing to read, and gives what it printed (lossy UTF-8).
pub fn run(cmd: &[String], env: &[(String, String)]) -> io::Result<Output> {
    if cmd.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty command"));
    }
    let mut c = command(cmd, env);
    // stdout and stderr into one pipe, in the order printed (like Java's redirectErrorStream)
    let (mut reader, writer) = io::pipe()?;
    let writer2 = writer.try_clone()?;
    c.stdin(Stdio::null()).stdout(writer).stderr(writer2);
    let mut child = c.spawn()?;
    drop(c); // closes our copies of the write ends, so the read below ends with the program
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    let status = child.wait()?;
    Ok(Output { exit: status.code().unwrap_or(-1), text: String::from_utf8_lossy(&bytes).into_owned() })
}

/// Starts the command and does not wait for it. False when it could not be started.
pub fn start(cmd: &[String], env: &[(String, String)]) -> bool {
    if cmd.is_empty() {
        return false;
    }
    let mut c = command(cmd, env);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match c.spawn() {
        Ok(mut child) => {
            // reap it when it ends, so no zombie stays behind
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn runs_and_merges_output() {
        let out = run(&["sh".into(), "-c".into(), "echo a; echo b >&2; exit 3".into()], &[]).unwrap();
        assert_eq!(out.exit, 3);
        assert_eq!(out.text, "a\nb\n");
        assert!(run(&["/no/such/program".into()], &[]).is_err());
        assert!(!start(&["/no/such/program".into()], &[]));
    }
}
