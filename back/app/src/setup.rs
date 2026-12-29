//! Ajustes' look at the machine (SetupHost): each slow answer is worked out on a thread of its own. The pickers
//! (folder, cookie file) are the front's.

use crate::autostart;
use crate::cookiefiles::CookieFiles;
use crate::hosts::{answer, Many, Reply, SetupHost};
use crate::message::Message;
use crate::names;
use crate::opener;
use crate::platform;
use crate::prefs::Prefs;
use crate::replies::{AutostartStatus, CookieRow, Freed, Residue};
use crate::residues::{self, Context, RunningDownload};
use crate::time::now_ms;
use crate::toolsetup::{self, ToolSetup};
use instatray_engine::Site;
use std::path::PathBuf;
use std::sync::Arc;

pub struct Setup {
    prefs: Arc<Prefs>,
    cookies: Arc<CookieFiles>,
    tools: Arc<ToolSetup>,
    /// The download in progress (the queue): its files are never residue.
    downloads: Arc<dyn RunningDownload>,
}

impl Setup {
    pub fn new(
        prefs: Arc<Prefs>,
        cookies: Arc<CookieFiles>,
        tools: Arc<ToolSetup>,
        downloads: Arc<dyn RunningDownload>,
    ) -> Setup {
        Setup { prefs, cookies, tools, downloads }
    }
}

/// What residues needs to know now: folders, the per-site subfolders, the running download and its files.
fn residue_context(prefs: &Prefs, downloads: &dyn RunningDownload) -> Context {
    let site_folders = Site::values().iter().map(|&s| names::folder_name(s).to_string()).collect();
    Context::new(
        &prefs.videos_dir(),
        platform::home(),
        site_folders,
        &std::env::temp_dir(),
        &opener::play_dir(),
        downloads.running(),
        now_ms(),
    )
}

impl SetupHost for Setup {
    fn cookie_rows(&self, to: Reply<Vec<CookieRow>>) {
        let c = self.cookies.clone();
        answer(move || c.rows(), to);
    }

    fn find_residue(&self, to: Reply<Residue>) {
        let (p, d) = (self.prefs.clone(), self.downloads.clone());
        answer(
            move || {
                let f = residues::find(&residue_context(&p, d.as_ref()));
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

    fn delete_residue(&self, files: Vec<PathBuf>, to: Reply<Freed>) {
        let (p, d) = (self.prefs.clone(), self.downloads.clone());
        answer(
            move || {
                // checked again file by file: one may have become the running download's since the search
                let (count, bytes) =
                    residues::delete(&files, &residue_context(&p, d.as_ref()), &|l| crate::log::write(l));
                Freed { count, bytes }
            },
            to,
        );
    }

    fn autostart(&self, to: Reply<AutostartStatus>) {
        answer(autostart::current, to);
    }

    fn set_autostart(&self, on: bool, to: Reply<AutostartStatus>) {
        answer(
            move || {
                let status = autostart::set(on);
                crate::log::write(format!("Open at login {} -> {}", crate::prefs::on_off(on), status.state.name()));
                status
            },
            to,
        );
    }

    fn missing_tools(&self, to: Reply<Vec<String>>) {
        answer(toolsetup::missing_tools, to);
    }

    fn install_tools(&self, progress: Many<Message>, done: Reply<()>) {
        self.tools.install_tools(progress, done);
    }
}
