//! Which cookie file each site uses: the one picked in Ajustes → Cookies while it still exists, else the newest
//! one in Downloads that names the site. (Port of CookieFiles.java.) The first look into Downloads may trigger
//! the macOS privacy prompt: never from a thread that answers the window right away.

use crate::hosts::CookieRow;
use crate::prefs::Prefs;
use instatray_engine::fetch::Request;
use instatray_engine::{cookies, Link, Quality, Site};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct CookieFiles {
    prefs: Arc<Prefs>,
    downloads: PathBuf,
}

impl CookieFiles {
    pub fn new(prefs: Arc<Prefs>, downloads: PathBuf) -> CookieFiles {
        CookieFiles { prefs, downloads }
    }

    /// The file picked for the site in Ajustes, while it still exists.
    pub fn chosen(&self, site: Site) -> Option<PathBuf> {
        self.prefs.chosen_cookies(site).filter(|p| p.is_file())
    }

    /// The site's cookies.
    pub fn of(&self, site: Site) -> Option<PathBuf> {
        self.chosen(site).or_else(|| cookies::find(&self.downloads, site))
    }

    /// Like of(site), for a link (catch-all sites go by the link's domain and have no file of their own).
    pub fn of_link(&self, link: &Link) -> Option<PathBuf> {
        let chosen = if link.site.is_catch_all() { None } else { self.chosen(link.site) };
        chosen.or_else(|| cookies::for_link(&self.downloads, link))
    }

    /// A question to the site about the link that downloads nothing (its details, the height a download would
    /// get): with the link's cookies, or private videos answer nothing.
    pub fn probe_request(&self, link: &Link, timeout: Duration, quality: Quality) -> Request {
        Request::new(link.clone(), self.prefs.videos_dir(), None, self.of_link(link), Some(timeout), quality, 1)
    }

    /// One row per named site for Ajustes → Cookies.
    pub fn rows(&self) -> Vec<CookieRow> {
        Site::named()
            .iter()
            .map(|&site| CookieRow {
                site,
                file: self.of(site),
                chosen: self.chosen(site).is_some(),
                on: self.prefs.site_on(site),
            })
            .collect()
    }
}
