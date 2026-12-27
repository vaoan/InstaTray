// no console window on Windows (the notification-area icon is the app)
#![cfg_attr(windows, windows_subsystem = "windows")]
//! InstaTray's back: the menu-bar / notification-area item that watches the clipboard for video links and
//! downloads them in the background with yt-dlp / gallery-dl, using each site's cookies found in Downloads.
//!
//! This file only starts the app and puts its parts together: Prefs (what the user chose), `TrayUi` (the icon),
//! `DownloadQueue` (the downloads), `LinkIntake` (clipboard and typed links), `ToolSetup` (the download tools) and
//! `FrontLink` (the windows, which live in another process — instatray-window — talking to this one through
//! PROTOCOL.md). Closing the front stops nothing here. (Port of InstaTray.java.)

use instatray::backlink::Back;
use instatray::cookiefiles::CookieFiles;
use instatray::frontlink::FrontLink;
use instatray::hosts::{IntakeHost, QueueHost};
use instatray::intake::LinkIntake;
use instatray::prefs::{self, Prefs};
use instatray::queue::DownloadQueue;
use instatray::toolsetup::ToolSetup;
use instatray::tray::{Actions, TrayUi, Ui};
use instatray::{channel, jobfiles, log, opener, platform, settings, setup};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

struct App {
    prefs: Arc<Prefs>,
    tray: Arc<TrayUi>,
    queue: Arc<DownloadQueue>,
    intake: Arc<LinkIntake>,
    tools: Arc<ToolSetup>,
    front: Arc<FrontLink>,
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("instatray back {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    // Single instance: if another copy is running, it was asked to show its window; quit
    let Some(listener) = channel::claim() else { return };
    let state_dir = platform::state_dir();
    let _ = std::fs::create_dir_all(&state_dir);
    log::to(Some(&state_dir.join("instatray.log")));

    let prefs = Arc::new(Prefs::new(Box::new(settings::Disk)));
    // the language and the log follow the choices (first: the menu relabels itself after the language is set)
    prefs::follow(&prefs);
    let cookies = Arc::new(CookieFiles::new(prefs.clone(), platform::downloads_dir()));

    // the menu's actions reach parts made after the menu
    let front_cell: Arc<OnceLock<Arc<FrontLink>>> = Arc::new(OnceLock::new());
    let intake_cell: Arc<OnceLock<Arc<LinkIntake>>> = Arc::new(OnceLock::new());
    let tray = TrayUi::new(prefs.clone(), menu_actions(&front_cell, &intake_cell));
    let ui: Arc<dyn Ui> = tray.clone();
    let queue = DownloadQueue::new(&state_dir, prefs.clone(), cookies.clone(), ui.clone());
    // the tools hold the queue while they replace one, and the queue asks the tools for a missing one
    let tools = ToolSetup::new(ui.clone(), queue.clone());
    queue.set_tools(tools.clone());
    let intake = LinkIntake::new(prefs.clone(), queue.clone(), ui.clone());
    let _ = intake_cell.set(intake.clone());
    let back = Back {
        queue: queue.clone(),
        intake: intake.clone(),
        actions: Arc::new(jobfiles::JobFiles::new(prefs.clone(), cookies.clone())),
        setup: Arc::new(setup::Setup::new(prefs.clone(), cookies.clone(), tools.clone(), queue.clone())),
        prefs: prefs.clone(),
    };
    let t2 = tray.clone();
    let front = FrontLink::new(state_dir.clone(), back, move |connected| t2.front_connected(connected));
    let _ = front_cell.set(front.clone());

    let app = Arc::new(App {
        prefs,
        tray: tray.clone(),
        queue: queue.clone(),
        intake: intake.clone(),
        tools,
        front: front.clone(),
    });
    let _ = std::fs::create_dir_all(app.prefs.videos_dir());
    app.queue.load();

    let clip_tx = intake.watch();

    let control_app = app.clone();
    channel::serve(listener, move |cmd| control(&control_app, cmd), front.clone());

    let started = app.clone();
    let ready = move || on_ready(&started);
    // on the main thread: macOS parks it (the helper draws), Windows runs its message loop here
    tray.run(queue, ready, move || {
        let _ = clip_tx.send(());
    });
}

/// The menu's actions: they reach parts made after the menu (the front, the intake) through these cells.
fn menu_actions(front_cell: &Arc<OnceLock<Arc<FrontLink>>>, intake_cell: &Arc<OnceLock<Arc<LinkIntake>>>) -> Actions {
    let (f1, f2, f3, i1) = (front_cell.clone(), front_cell.clone(), front_cell.clone(), intake_cell.clone());
    Actions {
        show_window: Arc::new(move || {
            if let Some(f) = f1.get() {
                f.show();
            }
        }),
        download_copied: Arc::new(move || {
            if let Some(i) = i1.get() {
                i.download_copied_now();
            }
        }),
        close_front: Arc::new(move || {
            if let Some(f) = f2.get() {
                f.close();
            }
        }),
        quit: Arc::new(move || {
            log::write("Quit");
            if let Some(f) = f3.get() {
                f.close_and_flush();
            }
            std::process::exit(0);
        }),
    }
}

/// Once the menu-bar item is up (on its thread).
fn on_ready(app: &Arc<App>) {
    if let Some(c) = app.tray.clipboard() {
        app.intake.set_clipboard(c);
    }
    // what is copied already is offered, not downloaded; the watcher starts after this look
    app.intake.skip_what_is_copied();
    app.tools.start_maintenance();
    app.tray.refresh(); // initial tooltip
    app.queue.start();
    app.tray.status_idle();
    app.queue.start_details();
    if app.prefs.front_at_start() {
        app.front.start(false); // hidden: the window opens at once when asked
    }
    log::write(format!(
        "InstaTray started (Rust back {}). Output: {}{}",
        env!("CARGO_PKG_VERSION"),
        app.prefs.videos_dir().display(),
        if app.prefs.subfolders() { "/<Site>" } else { "" }
    ));
}

/// The control channel's commands. An empty line (a second launch) shows the window; the others exist so the
/// queue can be exercised from a terminal: queue, tooltip, notice, accept, get TEXT, pause, resume, top KEY,
/// cancel KEY, remove KEY, menu, front (connected or none), closefront, playable FILE (what "Ver" opens).
fn control(app: &App, cmd: &str) -> String {
    let (name, arg) = cmd.split_once(char::is_whitespace).map_or((cmd, ""), |(n, a)| (n, a.trim()));
    let job = app.queue.find_key(arg);
    // top and cancel: only what is downloading or waiting
    let queued = job.clone().filter(|j| !j.is_finished());
    let no_job = || "no such job".to_string();
    match name {
        "" => app.front.show(),
        "queue" => {
            let mut sb = String::from(if app.queue.is_paused() { "paused" } else { "running" });
            for j in app.queue.queue_snapshot() {
                _ = write!(sb, " | {} {}", j.link.key, j.status_text());
            }
            return sb;
        }
        "tooltip" => return app.tray.last_tooltip(),
        "notice" => {
            return match app.intake.notice() {
                None => "none".into(),
                Some(n) => {
                    let keys: Vec<&str> = n.links.iter().map(|l| l.key.as_str()).collect();
                    format!("{} | {}", n.kind.name(), keys.join(" "))
                }
            }
        }
        "accept" => app.intake.accept_notice(),
        // like the window field
        "get" => return if app.intake.handle(arg, true) { "ok".into() } else { "no supported link".into() },
        "front" => return if app.front.connected() { "connected".into() } else { "none".into() },
        "closefront" => app.front.close(), // like the menu's "Cerrar interfaz"
        "playable" => return opener::playable_path(&PathBuf::from(arg)).to_string_lossy().into_owned(),
        "menu" => {
            // to capture the click highlight
            if !app.tray.toggle_menu() {
                return "no native bar".into();
            }
        }
        "pause" => app.queue.set_paused(true),
        "resume" => app.queue.set_paused(false),
        "top" => match queued {
            Some(j) => app.queue.move_job(&j, i32::MIN),
            None => return no_job(),
        },
        "cancel" => match queued {
            Some(j) => app.queue.cancel(&j),
            None => return no_job(),
        },
        "remove" => match job {
            Some(j) => app.queue.remove(&j),
            None => return no_job(),
        },
        _ => return "unknown command".into(),
    }
    "ok".into()
}
