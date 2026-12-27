//! Ajustes' look at the machine (SetupHost): each slow answer is worked out on a thread of its own. The pickers
//! (folder, cookie file) are the front's. (Port of Setup.java.)

use crate::autostart;
use crate::cookiefiles::CookieFiles;
use crate::hosts::{CookieRow, Many, Once, Residue, SetupHost};
use crate::lang;
use crate::names;
use crate::opener;
use crate::platform;
use crate::prefs::Prefs;
use crate::queue::DownloadQueue;
use crate::residues::{self, Context};
use crate::time::now_ms;
use crate::toolsetup::ToolSetup;
use instatray_engine::Site;
use std::sync::Arc;

pub struct Setup {
    prefs: Arc<Prefs>,
    cookies: Arc<CookieFiles>,
    tools: Arc<ToolSetup>,
    queue: Arc<DownloadQueue>,
}

/// Works the answer out in the background and hands it over.
fn answer<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, to: Once<T>) {
    std::thread::spawn(move || to(work()));
}

impl Setup {
    pub fn new(
        prefs: Arc<Prefs>,
        cookies: Arc<CookieFiles>,
        tools: Arc<ToolSetup>,
        queue: Arc<DownloadQueue>,
    ) -> Setup {
        Setup { prefs, cookies, tools, queue }
    }
}

/// What residues needs to know now: folders, the per-site subfolders, the running download and its files.
fn residue_context(prefs: &Prefs, queue: &DownloadQueue) -> Context {
    let site_folders = Site::values().iter().map(|&s| names::folder_name(s).to_string()).collect();
    let running = queue.running();
    Context::new(
        &prefs.videos_dir(),
        platform::home(),
        site_folders,
        &std::env::temp_dir(),
        &opener::play_dir(),
        running.active,
        running.started_at,
        running.destinations,
        now_ms(),
    )
}

impl SetupHost for Setup {
    fn cookies_summary(&self, to: Once<String>) {
        let c = self.cookies.clone();
        answer(move || c.summary(), to);
    }

    fn cookie_rows(&self, to: Once<Vec<CookieRow>>) {
        let c = self.cookies.clone();
        answer(move || c.rows(), to);
    }

    fn find_residue(&self, to: Once<Residue>) {
        let (p, q) = (self.prefs.clone(), self.queue.clone());
        answer(
            move || {
                let f = residues::find(&residue_context(&p, &q));
                crate::log::write(format!(
                    "Residue: {} files, {}{}",
                    f.files.len(),
                    names::bytes(f.bytes as f64),
                    if f.videos_skipped { ", videos folder not searched" } else { "" }
                ));
                Residue { files: f.files, bytes: f.bytes, folder_unreadable: f.videos_skipped }
            },
            to,
        );
    }

    fn delete_residue(&self, residue: Residue, to: Once<String>) {
        let (p, q) = (self.prefs.clone(), self.queue.clone());
        answer(
            move || {
                // checked again file by file: one may have become the running download's since the search
                let (n, bytes) = residues::delete(&residue.files, &residue_context(&p, &q), &|l| crate::log::write(l));
                let size = names::bytes(bytes as f64);
                if n == 1 {
                    lang::f("Se borró 1 archivo (%s).", &[&size])
                } else {
                    lang::f("Se borraron %d archivos (%s).", &[&n, &size])
                }
            },
            to,
        );
    }

    fn autostart(&self, to: Once<autostart::Status>) {
        answer(autostart::current, to);
    }

    fn set_autostart(&self, on: bool, to: Once<autostart::Status>) {
        answer(
            move || {
                let status = autostart::set(on);
                crate::log::write(format!(
                    "Open at login {} -> {}",
                    if on { "on" } else { "off" },
                    status.state.name()
                ));
                status
            },
            to,
        );
    }

    fn missing_tools(&self) -> Vec<String> {
        self.tools.missing_tools()
    }

    fn install_tools(&self, progress: Many<String>, done: Once<()>) {
        self.tools.install_tools(progress, done);
    }
}
