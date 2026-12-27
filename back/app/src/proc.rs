//! Running other programs: to the end for their answer, or started and left alone. (Port of Proc.java.)
//! Every process the app starts is made by `command` (no console window flashing up on Windows); the short ones
//! also run here, the long-running ones with live output (the native helper, ffmpeg's encoders) take the command
//! and wire their own pipes. The download tools are the engine's.

use std::io::{self, BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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
    instatray_engine::no_window(&mut c); // Windows: no console window flashing up for each program
    c
}

/// Runs the command to its end with nothing to read, and gives what it printed (lossy UTF-8).
pub fn run(cmd: &[String], env: &[(String, String)]) -> io::Result<Output> {
    let mut text = String::new();
    let exit = run_lines(cmd, env, None, &mut |line| {
        text.push_str(line);
        text.push('\n');
    })?;
    Ok(Output { exit, text })
}

/// Runs the command to its end with nothing to read, handing over each line it prints (standard output and error
/// together, in the order printed; lossy UTF-8, without the line end) as it comes. Past `limit` it is killed at
/// its next line. Gives its exit code (-1 when it had none: killed).
pub fn run_lines(
    cmd: &[String],
    env: &[(String, String)],
    limit: Option<Duration>,
    on_line: &mut dyn FnMut(&str),
) -> io::Result<i32> {
    if cmd.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty command"));
    }
    let mut c = command(cmd, env);
    // stdout and stderr into one pipe, in the order printed (like Java's redirectErrorStream)
    let (reader, writer) = io::pipe()?;
    let writer2 = writer.try_clone()?;
    c.stdin(Stdio::null()).stdout(writer).stderr(writer2);
    let mut child = c.spawn()?;
    drop(c); // closes our copies of the write ends, so the reading below ends with the program
    let started = Instant::now();
    let mut reader = BufReader::new(reader);
    let mut bytes = Vec::new();
    while reader.read_until(b'\n', &mut bytes)? > 0 {
        {
            let line = String::from_utf8_lossy(&bytes);
            on_line(line.strip_suffix('\n').map_or(&*line, |l| l.strip_suffix('\r').unwrap_or(l)));
        }
        bytes.clear();
        if limit.is_some_and(|l| started.elapsed() > l) {
            let _ = child.kill();
            break;
        }
    }
    Ok(child.wait()?.code().unwrap_or(-1))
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
        let mut lines = Vec::new();
        let exit = run_lines(&["sh".into(), "-c".into(), "printf 'x\\r\\ny'".into()], &[], None, &mut |l| {
            lines.push(l.to_string());
        });
        assert_eq!(exit.unwrap(), 0);
        assert_eq!(lines, ["x", "y"]);
        assert!(!start(&["/no/such/program".into()], &[]));
    }
}
