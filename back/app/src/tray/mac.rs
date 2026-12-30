//! macOS: the menu-bar item is drawn by the native helper (src/InstaTrayBar.swift → Contents/Helpers/
//! InstaTrayBar.app, an app of its own: bundle id `local.instatray.helper`), driven through its stdin with one
//! tab-separated command per line; it answers on stdout ("click N", "clip", "clipboard <b64> <b64>", "notified N",
//! "unnotified N why"). It is as narrow as Apple's own items, watches the pasteboard's change count (nearly free),
//! reads/writes the pasteboard and posts the notifications for us (`UserNotifications` refuses them to a program
//! that is not its bundle's main one; their clicks come back). If it dies it is started again and told everything
//! anew.

use super::{Backend, Clipboard, Events, Line};
use crate::b64;
use crate::names::one_line as clean;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

/// The clipboard's text and HTML, as "read" answers them.
type Clip = (String, String);

/// Before a dead helper is started again (a crash loop must not spin).
const RESTART_PAUSE: Duration = Duration::from_secs(2);
/// The longest a clipboard read waits for the helper's answer.
const READ_TIMEOUT: Duration = Duration::from_secs(3);
/// Notifications kept until the helper says whether it could show them (else AppleScript shows them).
const NOTES_KEPT: usize = 20;

struct Helper {
    /// Itself, for the clipboard it hands out.
    me: Weak<Helper>,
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
    /// The latest notifications sent (tag, title, text), for those the helper could not show.
    notes: Mutex<VecDeque<(u64, String, String)>>,
}

/// Contents/Helpers/InstaTrayBar.app/Contents/MacOS/InstaTrayBar, from Contents/MacOS/<this program>;
/// `INSTATRAY_HELPER` for a cargo run.
fn helper_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("INSTATRAY_HELPER").map(PathBuf::from) {
        return Some(p);
    }
    let contents = std::env::current_exe().ok()?.parent()?.parent()?.to_path_buf();
    let p = contents.join("Helpers/InstaTrayBar.app/Contents/MacOS/InstaTrayBar");
    p.is_file().then_some(p)
}

pub fn start(events: Events) -> Arc<dyn Backend> {
    let (tx, rx) = mpsc::channel();
    let h = Arc::new_cyclic(|me| Helper {
        me: me.clone(),
        events,
        io: Mutex::new(None),
        last_icon: Mutex::new(None),
        last_tip: Mutex::new(None),
        last_menu: Mutex::new(None),
        answer_tx: Mutex::new(tx),
        answer_rx: Mutex::new(rx),
        clip_changed: AtomicBool::new(true),
        watching: AtomicBool::new(false),
        notes: Mutex::new(VecDeque::new()),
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
            crate::log::write("ERROR the menu-bar helper InstaTrayBar is missing");
            return;
        };
        let mut cmd = crate::proc::command(&[path.to_string_lossy().into_owned()], &[]);
        let child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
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
        let reader = me.clone();
        let started = std::thread::Builder::new().name("native-bar".into()).spawn(move || {
            reader.read_lines(BufReader::new(stdout));
            // it died: start it again after a pause (a crash loop must not spin)
            if let Some((mut c, _)) = reader.io.lock().unwrap().take() {
                let _ = c.wait();
            }
            crate::log::write("Menu-bar helper exited; starting it again");
            std::thread::sleep(RESTART_PAUSE);
            Helper::spawn(&reader);
        });
        if let Err(e) = started {
            crate::log::write(format!("ERROR starting the menu-bar helper's reader: {e}"));
        }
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
            } else if let Some(tag) = line.strip_prefix("notified\t").and_then(|t| t.trim().parse().ok()) {
                (self.events.notified)(tag);
            } else if let Some(rest) = line.strip_prefix("unnotified\t") {
                let (tag, why) = rest.split_once('\t').unwrap_or((rest, ""));
                crate::log::write(format!("Notification without a click (macOS: {why})"));
                if let Ok(tag) = tag.trim().parse() {
                    self.show_without_helper(tag);
                }
            } else if let Some(rest) = line.strip_prefix("clipboard\t") {
                let (t, h) = rest.split_once('\t').unwrap_or((rest, ""));
                let _ = self.answer_tx.lock().unwrap().send((decode(t), decode(h)));
            }
        }
    }

    /// A notification the helper could not show (outside the app's bundle, or not allowed): AppleScript's, which
    /// can't be clicked.
    fn show_without_helper(&self, tag: u64) {
        let note = self.notes.lock().unwrap().iter().find(|(t, ..)| *t == tag).cloned();
        if let Some((_, title, text)) = note {
            crate::proc::start(&crate::platform::notification_command(&title, &text), &[]);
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

/// One field of a "clipboard" line (the helper's base64 is standard and padded).
fn decode(b: &str) -> String {
    String::from_utf8_lossy(&b64::decode(b)).into_owned()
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

    fn notify(&self, title: &str, text: &str, tag: u64) {
        {
            let mut notes = self.notes.lock().unwrap();
            notes.push_back((tag, title.to_owned(), text.to_owned()));
            if notes.len() > NOTES_KEPT {
                notes.pop_front();
            }
        }
        if self.io.lock().unwrap().is_none() {
            self.show_without_helper(tag);
            return;
        }
        let field = |s: &str| b64::encode(s.as_bytes());
        self.send_raw(&format!("notify\t{tag}\t{}\t{}\n", field(title), field(text)));
    }

    fn clipboard(&self) -> Arc<dyn Clipboard> {
        Arc::new(HelperClipboard(self.me.upgrade().expect("the helper lives as long as the app")))
    }
}

/// The helper lives as long as the app (it is never dropped).
struct HelperClipboard(Arc<Helper>);

impl Clipboard for HelperClipboard {
    fn read(&self) -> (String, String) {
        let h = &self.0;
        // one read at a time
        let rx = h.answer_rx.lock().unwrap();
        // answers left over from a read that timed out
        while rx.try_recv().is_ok() {}
        h.send_raw("read\n");
        rx.recv_timeout(READ_TIMEOUT).unwrap_or_else(|_| {
            crate::log::write("Clipboard: no answer from the menu-bar helper");
            Clip::default()
        })
    }

    fn write(&self, text: &str) {
        self.0.send_raw(&format!("copy\t{}\n", b64::encode(text.as_bytes())));
    }

    fn may_have_changed(&self) -> bool {
        let h = &self.0;
        !h.watching.load(Ordering::Relaxed) || h.clip_changed.swap(false, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::super::Events;

    /// The clipboard comes back through the helper's reader thread while `read()` waits for it (it once waited on
    /// the very lock the reader needed, and every read timed out empty); so does a notification's click.
    #[test]
    fn reads_the_clipboard_through_the_helper() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testkit::temp_dir("helper");
        let script = dir.join("InstaTrayBar");
        std::fs::write(
            &script,
            "#!/bin/sh\necho clip\nwhile read line; do case \"$line\" in read) printf 'clipboard\\taGk=\\tPGI+\\n';; notify*) set -- $line; printf 'notified\\t%s\\n' \"$2\";; esac; done\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::env::set_var("INSTATRAY_HELPER", &script);
        let (tx, clicked) = std::sync::mpsc::channel();
        let tx = std::sync::Mutex::new(tx);
        let events = Events {
            click: Box::new(|_| {}),
            clip: Box::new(|| {}),
            activate: Box::new(|| {}),
            notified: Box::new(move |tag| {
                let _ = tx.lock().unwrap().send(tag);
            }),
        };
        let backend = super::start(events);
        let clip = backend.clipboard();
        // a read that timed out would answer empty: no clock needed (a busy machine made one flaky)
        assert_eq!(clip.read(), ("hi".to_string(), "<b>".to_string()));
        assert_eq!(clip.read(), ("hi".to_string(), "<b>".to_string()));
        // a notification goes to the helper, and its click comes back with its tag
        backend.notify("Descarga lista", "Pan casero", 7);
        assert_eq!(clicked.recv_timeout(std::time::Duration::from_secs(5)), Ok(7));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decodes() {
        assert_eq!(super::decode(&crate::b64::encode("héllo\tworld".as_bytes())), "héllo\tworld");
        assert_eq!(super::decode(""), "");
    }
}
