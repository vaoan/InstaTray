//! macOS: the menu-bar item is drawn by the native helper (src/InstaTrayBar.swift → Contents/Resources/
//! InstaTrayBar), driven through its stdin with one tab-separated command per line; it answers on stdout ("click
//! N", "clip", "clipboard <b64> <b64>"). It is as narrow as Apple's own items, watches the pasteboard's change count
//! (nearly free) and reads/writes the pasteboard for us. If it dies it is started again and told everything anew.
//! (Port of NativeBar.java.)

use super::{Backend, Clipboard, Events, Line};
use crate::b64;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The clipboard's text and HTML, as "read" answers them.
type Clip = (String, String);

pub struct Helper {
    events: Events,
    io: Mutex<Option<(Child, ChildStdin)>>,
    /// What was last sent of each kind, to tell a restarted helper everything again.
    last_icon: Mutex<Option<String>>,
    last_tip: Mutex<Option<String>>,
    last_menu: Mutex<Option<String>>,
    /// Answers to "read", in order: the reader thread sends, `read()` waits. Two locks, so that `read()` waiting
    /// never keeps the reader from handing the answer over.
    answer_tx: Mutex<Sender<Clip>>,
    answer_rx: Mutex<Receiver<Clip>>,
    clip_changed: AtomicBool,
    watching: AtomicBool,
}

/// Contents/Resources/InstaTrayBar next to Contents/MacOS/<this program>; `INSTATRAY_HELPER` for a cargo run.
fn helper_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("INSTATRAY_HELPER").map(PathBuf::from) {
        return Some(p);
    }
    let exe = std::env::current_exe().ok()?;
    let p = exe.parent()?.join("../Resources/InstaTrayBar");
    p.is_file().then_some(p)
}

pub fn start(events: Events) -> Arc<dyn Backend> {
    let (tx, rx) = mpsc::channel();
    let h = Arc::new(Helper {
        events,
        io: Mutex::new(None),
        last_icon: Mutex::new(None),
        last_tip: Mutex::new(None),
        last_menu: Mutex::new(None),
        answer_tx: Mutex::new(tx),
        answer_rx: Mutex::new(rx),
        clip_changed: AtomicBool::new(true),
        watching: AtomicBool::new(false),
    });
    Helper::spawn(&h);
    h
}

/// The main thread has nothing else to do: the helper draws, other threads work.
pub fn park() -> ! {
    loop {
        std::thread::park();
    }
}

impl Helper {
    fn spawn(me: &Arc<Helper>) {
        let Some(path) = helper_path() else {
            crate::log::write("ERROR: the menu-bar helper InstaTrayBar is missing");
            return;
        };
        let child = Command::new(&path).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                crate::log::write(format!("ERROR starting the menu-bar helper: {e}"));
                return;
            }
        };
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        *me.io.lock().unwrap() = Some((child, stdin));
        crate::log::write("Menu-bar item: native helper");
        // a restarted helper gets everything again
        for last in [&me.last_icon, &me.last_tip, &me.last_menu] {
            if let Some(cmd) = last.lock().unwrap().clone() {
                me.send_raw(&cmd);
            }
        }
        let me2 = me.clone();
        std::thread::Builder::new()
            .name("native-bar".into())
            .spawn(move || {
                me2.read_lines(BufReader::new(stdout));
                // it died: start it again after a pause (a crash loop must not spin)
                if let Some((mut c, _)) = me2.io.lock().unwrap().take() {
                    let _ = c.wait();
                }
                crate::log::write("Menu-bar helper exited; starting it again");
                std::thread::sleep(Duration::from_secs(2));
                Helper::spawn(&me2);
            })
            .ok();
    }

    fn read_lines(&self, out: impl BufRead) {
        for line in out.lines() {
            let Ok(line) = line else { break };
            if line == "clip" {
                self.watching.store(true, Ordering::Relaxed);
                self.clip_changed.store(true, Ordering::Relaxed);
                (self.events.clip)();
            } else if let Some(i) = line.strip_prefix("click\t") {
                if let Ok(i) = i.trim().parse() {
                    (self.events.click)(i);
                }
            } else if let Some(rest) = line.strip_prefix("clipboard\t") {
                let (t, h) = rest.split_once('\t').unwrap_or((rest, ""));
                let _ = self.answer_tx.lock().unwrap().send((decode(t), decode(h)));
            }
        }
    }

    fn send_raw(&self, lines: &str) {
        let mut io = self.io.lock().unwrap();
        let Some((_, stdin)) = io.as_mut() else { return };
        if stdin.write_all(lines.as_bytes()).and_then(|()| stdin.flush()).is_err() {
            // the reader sees EOF and starts it again
            if let Some((c, _)) = io.as_mut() {
                let _ = c.kill();
            }
        }
    }

    fn send_kept(&self, slot: &Mutex<Option<String>>, cmd: &str) {
        {
            let mut s = slot.lock().unwrap();
            if s.as_deref() == Some(cmd) {
                return;
            }
            *s = Some(cmd.to_owned());
        }
        self.send_raw(cmd);
    }
}

fn decode(b: &str) -> String {
    // the helper's base64 is standard and padded
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0;
    for c in b.bytes() {
        let v = u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        });
        buf = buf << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One line of the helper's protocol: no tabs or line breaks inside a field.
fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

impl Backend for Helper {
    fn set_icon(&self, png: &[u8], template: bool) {
        let cmd = format!("icon\t{}{}\n", b64::encode(png), if template { "\ttemplate" } else { "" });
        self.send_kept(&self.last_icon, &cmd);
    }

    fn set_tooltip(&self, text: &str) {
        self.send_kept(&self.last_tip, &format!("tip\t{}\n", clean(text)));
    }

    /// "menu N" and one line per item; tags are the line indexes.
    fn set_menu(&self, lines: &[Line]) {
        let mut cmd = format!("menu\t{}\n", lines.len());
        for (i, l) in lines.iter().enumerate() {
            match l {
                Line::Separator => cmd.push_str("sep\n"),
                Line::Item { label, enabled, checked } => {
                    let c = match checked {
                        None => -1,
                        Some(true) => 1,
                        Some(false) => 0,
                    };
                    _ = writeln!(cmd, "item\t{i}\t{}\t{c}\t{}", u8::from(*enabled), clean(label));
                }
            }
        }
        self.send_kept(&self.last_menu, &cmd);
    }

    fn toggle_menu(&self) -> bool {
        self.send_raw("open\n");
        self.io.lock().unwrap().is_some()
    }

    fn notify(&self, title: &str, text: &str) {
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            crate::platform::apple_script_text(text),
            crate::platform::apple_script_text(title)
        );
        crate::proc::start(&crate::platform::strings(&["osascript", "-e", &script]), &[]);
    }

    fn clipboard(&self) -> Arc<dyn Clipboard> {
        Arc::new(HelperClipboard(std::ptr::from_ref::<Helper>(self) as usize))
    }
}

/// The helper lives as long as the app (it is never dropped), so a plain address is enough here.
struct HelperClipboard(usize);

impl HelperClipboard {
    fn helper(&self) -> &Helper {
        // SAFETY: the Helper is created once at start, held in an Arc by TrayUi for the whole run, never freed
        unsafe { &*(self.0 as *const Helper) }
    }
}

impl Clipboard for HelperClipboard {
    fn read(&self) -> (String, String) {
        let h = self.helper();
        // one read at a time
        let rx = h.answer_rx.lock().unwrap();
        // answers left over from a read that timed out
        while rx.try_recv().is_ok() {}
        h.send_raw("read\n");
        rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|_| {
            crate::log::write("Clipboard: no answer from the menu-bar helper");
            Clip::default()
        })
    }

    fn write(&self, text: &str) {
        self.helper().send_raw(&format!("copy\t{}\n", b64::encode(text.as_bytes())));
    }

    fn may_have_changed(&self) -> bool {
        let h = self.helper();
        !h.watching.load(Ordering::Relaxed) || h.clip_changed.swap(false, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Events;

    /// The clipboard comes back through the helper's reader thread while `read()` waits for it (it once waited on
    /// the very lock the reader needed, and every read timed out empty).
    #[test]
    fn reads_the_clipboard_through_the_helper() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("instatray-helper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("InstaTrayBar");
        std::fs::write(
            &script,
            "#!/bin/sh\necho clip\nwhile read line; do case \"$line\" in read) printf 'clipboard\\taGk=\\tPGI+\\n';; esac; done\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("INSTATRAY_HELPER", &script);
        crate::log::to(None);
        let events = Events { click: Box::new(|_| {}), clip: Box::new(|| {}), activate: Box::new(|| {}) };
        let backend = super::start(events);
        let clip = backend.clipboard();
        let started = std::time::Instant::now();
        assert_eq!(clip.read(), ("hi".to_string(), "<b>".to_string()));
        assert_eq!(clip.read(), ("hi".to_string(), "<b>".to_string()));
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes() {
        assert_eq!(super::decode(&crate::b64::encode("héllo\tworld".as_bytes())), "héllo\tworld");
        assert_eq!(super::decode(""), "");
    }
}
