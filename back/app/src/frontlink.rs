//! The back's side of the interface process (the front: window, Ajustes, Acciones; `instatray-window`, the
//! crate back/window; PROTOCOL.md). Starts it, takes its connection from the control channel, tells it to show or quit, and says
//! when it comes and goes (the tray's "Cerrar interfaz"). The back works the same with no front at all.
//! (Port of FrontLink.java.)

use crate::backlink::{Back, BackLink};
use crate::channel::Handoff;
use crate::ops::Event;
use crate::platform;
use std::io::BufReader;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A front started this recently and still running is taken as on its way (not started again).
const CONNECTING: Duration = Duration::from_secs(15);
/// How long a front told to quit has before it is killed.
const QUIT_GRACE: Duration = Duration::from_secs(3);
/// "Salir del todo": the moment the quit line gets to go out before the back exits.
const QUIT_FLUSH: Duration = Duration::from_millis(300);

struct Started {
    child: Child,
    at: Instant,
}

/// Told when a front connects or goes away (true = connected), from any thread.
type OnChange = Box<dyn Fn(bool) + Send + Sync>;

pub struct FrontLink {
    state_dir: PathBuf,
    back: Back,
    on_change: OnChange,
    /// The connected front.
    front: Mutex<Option<Arc<BackLink>>>,
    /// The front this back started, until it connects, or for good.
    process: Mutex<Option<Started>>,
    /// "Mostrar ventana" while the started front was not connected yet: shown when it connects.
    show_on_connect: Mutex<bool>,
}

impl FrontLink {
    /// `on_change(connected)`: a front connected or went away (any thread).
    pub fn new(state_dir: PathBuf, back: Back, on_change: impl Fn(bool) + Send + Sync + 'static) -> Arc<FrontLink> {
        // the Java front's class-data archive (tens of MB), left by versions before instatray-window
        let _ = std::fs::remove_file(state_dir.join("instatray-front.jsa"));
        Arc::new(FrontLink {
            state_dir,
            back,
            on_change: Box::new(on_change),
            front: Mutex::new(None),
            process: Mutex::new(None),
            show_on_connect: Mutex::new(false),
        })
    }

    pub fn connected(&self) -> bool {
        self.front.lock().unwrap().as_ref().is_some_and(|f| f.is_open())
    }

    /// The window: shown by the connected front, else by a new one.
    pub fn show(&self) {
        let f = self.front.lock().unwrap().clone();
        match f {
            Some(f) if f.is_open() => f.event(Event::Show),
            _ => self.start(true),
        }
    }

    /// Starts the front unless one was started a moment ago and is still connecting.
    pub fn start(&self, show: bool) {
        let mut p = self.process.lock().unwrap();
        if let Some(started) = p.as_mut() {
            let alive = matches!(started.child.try_wait(), Ok(None));
            if alive && started.at.elapsed() < CONNECTING {
                if show {
                    *self.show_on_connect.lock().unwrap() = true;
                }
                return;
            }
        }
        let Some(cmd) = command(show) else {
            crate::log::write("ERROR starting the interface: instatray-window is missing");
            return;
        };
        let mut c = crate::proc::command(&cmd, &[]);
        c.stdin(Stdio::null()).stdout(Stdio::null());
        // its last run only
        match std::fs::File::create(self.state_dir.join("front.log")) {
            Ok(f) => c.stderr(f),
            Err(_) => c.stderr(Stdio::null()),
        };
        match c.spawn() {
            Ok(child) => {
                crate::log::write(format!(
                    "Interface started{}, pid {}",
                    if show { " (window)" } else { " (hidden)" },
                    child.id()
                ));
                if let Some(mut old) = p.replace(Started { child, at: Instant::now() }) {
                    reap(&mut old.child);
                }
            }
            Err(e) => crate::log::write(format!("ERROR starting the interface: {e}")),
        }
    }

    /// "Cerrar interfaz": the front exits (its memory goes back to the system); downloads go on here.
    pub fn close(&self) {
        if let Some(f) = self.front.lock().unwrap().clone() {
            f.event(Event::Quit);
        }
        if let Some(mut started) = self.process.lock().unwrap().take() {
            std::thread::spawn(move || {
                let deadline = Instant::now() + QUIT_GRACE;
                while Instant::now() < deadline {
                    if !matches!(started.child.try_wait(), Ok(None)) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                let _ = started.child.kill();
                let _ = started.child.wait();
            });
        }
    }

    /// "Salir del todo": the front is told to quit and given a moment for that line to go out (the caller exits).
    pub fn close_and_flush(&self) {
        self.close();
        std::thread::sleep(QUIT_FLUSH);
    }
}

fn reap(child: &mut Child) {
    if matches!(child.try_wait(), Ok(None)) {
        return; // still running (connected): it ends with its connection
    }
    let _ = child.wait();
}

impl Handoff for Arc<FrontLink> {
    /// A first line that is the front's hello: the connection becomes the front's.
    fn take(&self, socket: TcpStream, input: BufReader<TcpStream>, hello: &str) -> bool {
        let Some((link, version)) = BackLink::accept(&socket, hello, self.back.clone()) else { return false };
        let old = self.front.lock().unwrap().replace(link.clone());
        if let Some(old) = old {
            old.event(Event::Quit); // one interface at a time
        }
        let show = std::mem::take(&mut *self.show_on_connect.lock().unwrap());
        let me = self.clone();
        std::thread::Builder::new()
            .name("front-link".into())
            .spawn(move || {
                crate::log::write(format!("Interface connected (protocol {version})"));
                (me.on_change)(true);
                let l2 = link.clone();
                link.serve(input, move || {
                    if show {
                        l2.event(Event::Show);
                    }
                });
                {
                    let mut f = me.front.lock().unwrap();
                    if f.as_ref().is_some_and(|f| Arc::ptr_eq(f, &link)) {
                        *f = None;
                    }
                }
                crate::log::write("Interface closed");
                (me.on_change)(me.connected());
            })
            .is_ok()
    }
}

// ---------------------------------------------------------------- how the front is started

/// The front's program on macOS (Contents/MacOS/, next to instatray-back) and in cargo's target folder.
const WINDOW_EXE: &str = "instatray-window";
/// The front's program on Windows, next to InstaTray.exe (install.ps1 copies both).
const WINDOW_EXE_WINDOWS: &str = "InstaTrayWindow.exe";

/// Where the front's program may be, in `dir` (the back's own folder): the installed name first, then cargo's.
fn window_candidates(dir: &Path, windows: bool) -> Vec<PathBuf> {
    if windows {
        vec![dir.join(WINDOW_EXE_WINDOWS), dir.join(format!("{WINDOW_EXE}.exe"))]
    } else {
        vec![dir.join(WINDOW_EXE)]
    }
}

/// "instatray-window [--show]" from `dir`; None when the program is not there. The back always listens on the
/// default port (`channel::PORT`), which is also the front's default: no --port.
pub fn command_in(dir: &Path, windows: bool, show: bool) -> Option<Vec<String>> {
    let exe = window_candidates(dir, windows).into_iter().find(|p| p.is_file())?;
    let mut cmd = vec![exe.to_string_lossy().into_owned()];
    if show {
        cmd.push("--show".into());
    }
    Some(cmd)
}

/// The front's command line, from this program's folder.
pub fn command(show: bool) -> Option<Vec<String>> {
    let exe = std::env::current_exe().ok()?;
    command_in(exe.parent()?, platform::WINDOWS, show)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("instatray-frontlink-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn mac_command() {
        let d = temp("mac");
        assert_eq!(command_in(&d, false, true), None);
        std::fs::write(d.join(WINDOW_EXE), "").unwrap();
        let exe = d.join(WINDOW_EXE).to_string_lossy().into_owned();
        assert_eq!(command_in(&d, false, false), Some(vec![exe.clone()]));
        assert_eq!(command_in(&d, false, true), Some(vec![exe, "--show".into()]));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn windows_command_prefers_the_installed_name() {
        let d = temp("win");
        std::fs::write(d.join("instatray-window.exe"), "").unwrap();
        let cargo = d.join("instatray-window.exe").to_string_lossy().into_owned();
        assert_eq!(command_in(&d, true, false), Some(vec![cargo]));
        std::fs::write(d.join(WINDOW_EXE_WINDOWS), "").unwrap();
        let installed = d.join(WINDOW_EXE_WINDOWS).to_string_lossy().into_owned();
        assert_eq!(command_in(&d, true, true), Some(vec![installed, "--show".into()]));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
