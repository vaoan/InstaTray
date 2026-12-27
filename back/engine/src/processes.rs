//! Starting and stopping the tools. Each tool runs in its own process group (Unix) so that stopping it reaches the
//! children it started (yt-dlp → ffmpeg); on Windows `taskkill /T` walks the tree. No console window flashes up on
//! Windows.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::cancel::{Cancel, Stop};

/// A command for a tool: no stdin, its own process group, no console window.
pub(crate) fn command<S: AsRef<OsStr>>(argv: &[S], env: &[(String, String)]) -> Command {
    let mut c = Command::new(&argv[0]);
    c.args(&argv[1..]);
    c.envs(env.iter().map(|(k, v)| (k.as_str(), v.as_str())));
    c.stdin(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    no_window(&mut c);
    c
}

/// Windows: no console window flashing up for the program (the apps using this library have none). Elsewhere
/// programs open no window.
pub fn no_window(c: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = c;
}

/// Starts it with stdout and stderr in one pipe (Java's `redirectErrorStream(true)`).
pub(crate) fn spawn_merged(mut cmd: Command) -> io::Result<(Child, io::PipeReader)> {
    let (reader, writer) = io::pipe()?;
    cmd.stdout(writer.try_clone()?);
    cmd.stderr(writer);
    let child = cmd.spawn();
    drop(cmd); // closes this side's copies of the writer, or the read would never end
    Ok((child?, reader))
}

/// Starts it with stdout piped and stderr discarded.
pub(crate) fn spawn_quiet(mut cmd: Command) -> io::Result<(Child, std::process::ChildStdout)> {
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    let out = child.stdout.take().ok_or_else(|| io::Error::other("no stdout"))?;
    Ok((child, out))
}

/// Everything the tool prints (a `read` for `watch`); a read error ends it early, as the tool's end does.
pub(crate) fn read_all(out: &mut impl Read) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = out.read_to_end(&mut bytes);
    bytes
}

/// How a watched run ended.
pub(crate) struct Watched<R> {
    /// Some when the run was stopped (cancelled or past its limit): the tool and its children are gone.
    pub stop: Option<Stop>,
    pub status: Option<ExitStatus>,
    pub value: R,
}

/// The tool's exit code as Java reports it (128 + signal for a killed process); -1 when unknown.
pub(crate) fn exit_code(status: Option<ExitStatus>) -> i32 {
    let Some(s) = status else { return -1 };
    if let Some(c) = s.code() {
        return c;
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = s.signal() {
            return 128 + sig;
        }
    }
    -1
}

/// Runs `read` on the tool's output in this thread, then waits for the tool, while a watcher stops it (and its
/// children, and waits until they are gone) when `cancel` fires or `limit` passes. `read` returns when the output
/// ends, which killing the tool brings about.
pub(crate) fn watch<O: Read, R>(
    mut child: Child,
    mut out: O,
    limit: Option<Duration>,
    cancel: &Cancel,
    read: impl FnOnce(&mut O) -> R,
) -> Watched<R> {
    let pid = child.id();
    let deadline = limit.map(|l| Instant::now() + l);
    let finished = AtomicBool::new(false);
    let reaped = AtomicBool::new(false);
    thread::scope(|s| {
        let watcher = s.spawn(|| {
            let stop = cancel.wait_until(deadline, || finished.load(Ordering::SeqCst));
            if stop.is_some() {
                kill_and_wait(pid, &reaped);
            }
            stop
        });
        // also when `read` panics (a listener's bug): the watcher must not wait forever
        let done = Done { reaped: &reaped, finished: &finished, cancel };
        let value = read(&mut out);
        drop(out);
        let status = child.wait().ok();
        drop(done);
        let stop = watcher.join().unwrap_or(None);
        Watched { stop, status, value }
    })
}

/// Tells the watcher the run is over (on drop).
struct Done<'a> {
    reaped: &'a AtomicBool,
    finished: &'a AtomicBool,
    cancel: &'a Cancel,
}

impl Drop for Done<'_> {
    fn drop(&mut self) {
        self.reaped.store(true, Ordering::SeqCst);
        self.finished.store(true, Ordering::SeqCst);
        self.cancel.wake();
    }
}

/// How long a stopping tool gets after each signal before the next, stronger one.
const GRACE: Duration = Duration::from_secs(3);
/// How long the killed children may take to be gone.
#[cfg(unix)]
const LAST_GRACE: Duration = Duration::from_secs(1);
/// How often a stop looks again whether the tool is gone.
const POLL: Duration = Duration::from_millis(10);

/// Waits until `done()` (true) or past `limit` (false), looking every `POLL`.
fn poll_until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(POLL);
    }
}

fn wait_for(flag: &AtomicBool, limit: Duration) -> bool {
    poll_until(limit, || flag.load(Ordering::SeqCst))
}

/// Stops the tool and its children and waits until they are really gone: a dying yt-dlp can still reopen its .part
/// file for the next fragment, so cleaning up earlier leaves the file behind. (`reaped` turns true when the caller's
/// wait for the tool returned.)
#[cfg(unix)]
fn kill_and_wait(pid: u32, reaped: &AtomicBool) {
    let group = pid as libc::pid_t;
    signal_group(group, libc::SIGTERM);
    if !wait_for(reaped, GRACE) {
        signal_group(group, libc::SIGKILL);
        wait_for(reaped, GRACE);
    }
    // the children: same group
    if !wait_group_gone(group, GRACE) {
        signal_group(group, libc::SIGKILL);
        wait_group_gone(group, LAST_GRACE);
    }
}

#[cfg(unix)]
fn signal_group(group: libc::pid_t, signal: libc::c_int) {
    // SAFETY: kill(2) takes plain integers; a negative pid addresses the process group
    unsafe {
        libc::kill(-group, signal);
    }
}

#[cfg(unix)]
fn wait_group_gone(group: libc::pid_t, limit: Duration) -> bool {
    poll_until(limit, || !group_alive(group))
}

/// True while a process of the group exists (EPERM: it exists, under another user).
#[cfg(unix)]
fn group_alive(group: libc::pid_t) -> bool {
    // SAFETY: signal 0 only checks that the group exists
    (unsafe { libc::kill(-group, 0) }) == 0 || io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(windows)]
fn kill_and_wait(pid: u32, reaped: &AtomicBool) {
    let pid = pid.to_string();
    let mut c = command(&["taskkill", "/T", "/F", "/PID", &pid], &[]);
    c.stdout(Stdio::null()).stderr(Stdio::null());
    let _ = c.status();
    wait_for(reaped, GRACE);
}

#[cfg(not(any(unix, windows)))]
fn kill_and_wait(_pid: u32, reaped: &AtomicBool) {
    wait_for(reaped, GRACE);
}

/// True if a process with this id is running (tests).
#[cfg(all(unix, test))]
pub(crate) fn is_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only checks
    unsafe { libc::kill(pid, 0) == 0 }
}

/// `Files.isExecutable` (a folder one may enter counts too).
pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        // SAFETY: a valid NUL-terminated path
        unsafe { libc::access(c.as_ptr(), libc::X_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        path.exists()
    }
}
