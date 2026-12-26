//! The back's side of the interface process (the front: window, Ajustes, Acciones, written in Java;
//! PROTOCOL.md). Starts it, takes its connection from the control channel, tells it to show or quit, and says
//! when it comes and goes (the tray's "Cerrar interfaz"). The back works the same with no front at all.
//! (Port of FrontLink.java.)

use crate::backlink::{Back, BackLink};
use crate::channel::Handoff;
use crate::platform;
use std::io::BufReader;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

struct Started {
    child: Child,
    at: Instant,
}

pub struct FrontLink {
    state_dir: PathBuf,
    back: Back,
    on_change: Box<dyn Fn(bool) + Send + Sync>,
    /// The connected front.
    front: Mutex<Option<Arc<BackLink>>>,
    /// The front this back started, until it connects, or for good.
    process: Mutex<Option<Started>>,
    /// "Mostrar ventana" while the started front was not connected yet: shown when it connects.
    show_on_connect: Mutex<bool>,
}

impl FrontLink {
    /// on_change(connected): a front connected or went away (any thread).
    pub fn new(state_dir: PathBuf, back: Back, on_change: impl Fn(bool) + Send + Sync + 'static) -> Arc<FrontLink> {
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
            Some(f) if f.is_open() => f.event("show"),
            _ => self.start(true),
        }
    }

    /// Starts the front unless one was started a moment ago and is still connecting.
    pub fn start(&self, show: bool) {
        let mut p = self.process.lock().unwrap();
        if let Some(started) = p.as_mut() {
            let alive = matches!(started.child.try_wait(), Ok(None));
            if alive && started.at.elapsed() < Duration::from_secs(15) {
                if show {
                    *self.show_on_connect.lock().unwrap() = true;
                }
                return;
            }
        }
        let Some(cmd) = command(show) else {
            crate::log::write("ERROR starting the interface: no Java or no InstaTray.jar");
            return;
        };
        let mut c = Command::new(&cmd[0]);
        c.args(&cmd[1..]).stdin(Stdio::null()).stdout(Stdio::null());
        // its last run only
        match std::fs::File::create(self.state_dir.join("front.log")) {
            Ok(f) => c.stderr(f),
            Err(_) => c.stderr(Stdio::null()),
        };
        crate::proc::no_window(&mut c);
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
            f.event("quit");
        }
        if let Some(mut started) = self.process.lock().unwrap().take() {
            std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(3);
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
        let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(hello) else { return false };
        if m.get("hello").and_then(|v| v.as_str()) != Some("front") {
            return false;
        }
        let version = crate::wire::num(&m, "v", 0);
        let Ok(link) = BackLink::new(&socket, self.back.clone()) else { return false };
        let old = self.front.lock().unwrap().replace(link.clone());
        if let Some(old) = old {
            old.event("quit"); // one interface at a time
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
                        l2.event("show");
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

/// Light on memory (it mostly waits): one-thread serial GC, a small heap handed back when idle, only the quick
/// C1 compiler, and its own class-data archive (made on the first run) for cheaper starts. Same as the Java back
/// had (launcher.sh).
fn jvm_options(state_dir: &Path) -> Vec<String> {
    let mut o = platform::strings(&[
        "-XX:+UseSerialGC",
        "-Xmx256m",
        "-XX:MinHeapFreeRatio=10",
        "-XX:MaxHeapFreeRatio=30",
        "-XX:TieredStopAtLevel=1",
        "-XX:+AutoCreateSharedArchive",
    ]);
    o.push(format!("-XX:SharedArchiveFile={}", state_dir.join("instatray-front.jsa").display()));
    if !platform::WINDOWS {
        o.push("-Dapple.awt.UIElement=true".into());
        o.push("-Xdock:name=InstaTray".into());
    }
    o
}

/// java + options + "-cp InstaTray.jar InstaTray --front [--show]"; None when Java or the jar is missing.
pub fn command(show: bool) -> Option<Vec<String>> {
    let java = java()?;
    let jar = jar()?;
    let mut cmd = vec![java.to_string_lossy().into_owned()];
    cmd.extend(jvm_options(&platform::state_dir()));
    cmd.extend(["-cp".into(), jar.to_string_lossy().into_owned(), "InstaTray".into(), "--front".into()]);
    if show {
        cmd.push("--show".into());
    }
    Some(cmd)
}

/// The jar of the front: next to this program (Windows, cargo runs with INSTATRAY_JAR) or in the bundle's
/// Resources (macOS: Contents/MacOS/instatray-back → Contents/Resources/InstaTray.jar).
fn jar() -> Option<PathBuf> {
    if let Some(j) = std::env::var_os("INSTATRAY_JAR").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(j);
    }
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [dir.join("InstaTray.jar"), dir.join("../Resources/InstaTray.jar")].into_iter().find(|p| p.is_file())
}

/// The Java that runs the front: INSTATRAY_JAVA (launcher.sh sets it), java.txt next to this program (the
/// Windows installer writes javaw.exe's path there), else the usual places.
fn java() -> Option<PathBuf> {
    if let Some(j) = std::env::var_os("INSTATRAY_JAVA").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(j);
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        if let Ok(text) = std::fs::read_to_string(dir.join("java.txt")) {
            let p = PathBuf::from(text.trim());
            if p.is_file() {
                return Some(p);
            }
        }
    }
    let candidates: Vec<PathBuf> = if platform::WINDOWS {
        platform::bin_dirs().into_iter().map(|d| d.join("javaw.exe")).collect()
    } else {
        ["/opt/homebrew/opt/openjdk/bin/java", "/usr/local/opt/openjdk/bin/java", "/usr/bin/java"]
            .iter()
            .map(PathBuf::from)
            .collect()
    };
    candidates.into_iter().find(|p| p.is_file())
}
