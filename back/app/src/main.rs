// no console window on Windows (the notification-area icon is the app)
#![cfg_attr(windows, windows_subsystem = "windows")]
//! InstaTray's back: the menu-bar / notification-area item that watches the clipboard for video links and
//! downloads them in the background with yt-dlp / gallery-dl, using each site's cookies found in Downloads.
//!
//! This file only starts the app and puts its parts together: Prefs (what the user chose), `TrayUi` (the icon),
//! `DownloadQueue` (the downloads), `LinkIntake` (clipboard and typed links), `ToolSetup` (the download tools) and
//! `FrontLink` (the windows, which live in another process — instatray-window — talking to this one through
//! PROTOCOL.md). Closing the front stops nothing here.

use instatray::backlink::Back;
use instatray::cookiefiles::CookieFiles;
use instatray::frontlink::FrontLink;
use instatray::hosts::{IntakeHost, QueueHost, QueueStatus};
use instatray::intake::LinkIntake;
use instatray::job::JobRef;
use instatray::prefs::{self, Prefs};
use instatray::queue::DownloadQueue;
use instatray::toolsetup::ToolSetup;
use instatray::tray::{MenuActions, TrayUi, Ui};
use instatray::{channel, jobfiles, log, opener, platform, settings, setup, thumbs};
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
    let state_dir = platform::state_dir();
    let _ = std::fs::create_dir_all(&state_dir);
    log::to(Some(&state_dir.join("instatray.log")));
    // Single instance: if another copy is running, it was asked to show its window; quit
    let Some(listener) = channel::claim() else { return };

    let prefs = Arc::new(Prefs::new(Box::new(settings::Disk::in_dir(&state_dir))));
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
    let tools = ToolSetup::with_store(ui.clone(), queue.clone(), Box::new(settings::Disk::in_dir(&state_dir)));
    queue.set_tools(tools.clone());
    let intake = LinkIntake::new(prefs.clone(), queue.clone(), ui.clone());
    let _ = intake_cell.set(intake.clone());
    let back = Back {
        queue: queue.clone(),
        intake: intake.clone(),
        actions: Arc::new(jobfiles::JobFiles::new(
            prefs.clone(),
            cookies.clone(),
            thumbs::Thumbs::new(state_dir.join("thumbs")),
        )),
        setup: Arc::new(setup::Setup::new(prefs.clone(), cookies.clone(), tools.clone(), queue.clone())),
        prefs: prefs.clone(),
    };
    let tray_for_front = tray.clone();
    let front = FrontLink::new(state_dir.clone(), back, move |connected| tray_for_front.front_connected(connected));
    let _ = front_cell.set(front.clone());

    let app = Arc::new(App {
        prefs,
        tray: tray.clone(),
        queue: queue.clone(),
        intake: intake.clone(),
        tools,
        front: front.clone(),
    });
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
fn menu_actions(
    front_cell: &Arc<OnceLock<Arc<FrontLink>>>,
    intake_cell: &Arc<OnceLock<Arc<LinkIntake>>>,
) -> MenuActions {
    MenuActions {
        show_window: via(front_cell, FrontLink::show),
        download_copied: via(intake_cell, LinkIntake::download_copied_now),
        close_front: via(front_cell, FrontLink::close),
        quit: {
            let front = front_cell.clone();
            Arc::new(move || {
                log::write("Quit");
                if let Some(f) = front.get() {
                    f.close_and_flush();
                }
                std::process::exit(0);
            })
        },
    }
}

/// A menu action on a part made after the menu: nothing until the part is there.
fn via<T: Send + Sync + 'static>(
    cell: &Arc<OnceLock<Arc<T>>>,
    action: impl Fn(&T) + Send + Sync + 'static,
) -> Arc<dyn Fn() + Send + Sync> {
    let cell = cell.clone();
    Arc::new(move || {
        if let Some(part) = cell.get() {
            action(part);
        }
    })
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
    app.tray.status_idle(); // before the queue: its resumed downloads say "En cola" over it
    app.queue.start();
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
    // the row of the key in arg; top and cancel: only what is downloading or waiting
    let on_row = |queued_only: bool, action: &dyn Fn(&JobRef)| match app.queue.find_key(arg) {
        Some(j) if !(queued_only && j.is_finished()) => {
            action(&j);
            "ok".to_string()
        }
        _ => "no such job".to_string(),
    };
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
        // like a link given in the window
        "get" => return if app.intake.submit(arg) { "ok".into() } else { "no supported link".into() },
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
        "top" => return on_row(true, &|j| app.queue.to_top(j)),
        "cancel" => return on_row(true, &|j| app.queue.cancel(j)),
        "remove" => return on_row(false, &|j| app.queue.remove(j)),
        _ => return "unknown command".into(),
    }
    "ok".into()
}
