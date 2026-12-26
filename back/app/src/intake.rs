//! Where links come in: the clipboard watcher, the window's field, the tray's "download what is copied" and the
//! control channel. Finds the supported links in a text (or in a pasted page), puts the new ones in the queue and
//! keeps a notice of the ones it left alone, for the window to offer. (Port of LinkIntake.java.)

use crate::hosts::{IntakeHost, Once};
use crate::job::{Notice, NoticeKind};
use crate::names;
use crate::prefs::Prefs;
use crate::queue::DownloadQueue;
use crate::toolsetup;
use crate::tray::{Clipboard, Ui};
use instatray_engine::links::{self, PageVideos};
use instatray_engine::probe::Probe;
use instatray_engine::{Cancel, Link};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub struct LinkIntake {
    prefs: Arc<Prefs>,
    queue: Arc<DownloadQueue>,
    ui: Arc<dyn Ui>,
    clipboard: OnceLock<Arc<dyn Clipboard>>,
    /// Asks the libraries about URLs no rule knows (catch-all sites).
    probe: Probe,
    last_clip: Mutex<String>,
    notice: Mutex<Option<Notice>>,
    /// Set once skip_what_is_copied has seen what was on the clipboard at start: the watcher waits for it, or a
    /// "changed" from the helper's start would download (or report) what was copied before the app ran.
    started: AtomicBool,
}

impl LinkIntake {
    pub fn new(prefs: Arc<Prefs>, queue: Arc<DownloadQueue>, ui: Arc<dyn Ui>) -> Arc<LinkIntake> {
        let probe = Probe::new(
            Box::new(|tool: &str| toolsetup::library_python(tool)),
            toolsetup::tool_environment(),
            Box::new(|line: &str| crate::log::write(line)),
        );
        Arc::new(LinkIntake {
            prefs,
            queue,
            ui,
            clipboard: OnceLock::new(),
            probe,
            last_clip: Mutex::new(String::new()),
            notice: Mutex::new(None),
            started: AtomicBool::new(false),
        })
    }

    /// The tray's backend gives the clipboard once it is up.
    pub fn set_clipboard(&self, c: Arc<dyn Clipboard>) {
        let _ = self.clipboard.set(c);
    }

    fn read(&self) -> (String, String) {
        self.clipboard.get().map(|c| c.read()).unwrap_or_default()
    }

    // ---------------------------------------------------------------- clipboard

    /// At startup: whatever is on the clipboard already is not downloaded, but the window offers it.
    pub fn skip_what_is_copied(&self) {
        let (text, _) = self.read();
        let copied_before: Vec<Link> = links::find(&text)
            .into_iter()
            .filter(|l| !self.queue.is_done(&l.key) && !self.queue.is_queued(&l.key) && self.prefs.site_on(l.site))
            .collect();
        *self.last_clip.lock().unwrap() = text;
        if !copied_before.is_empty() {
            *self.notice.lock().unwrap() = Some(Notice { kind: NoticeKind::COPIED_BEFORE, links: copied_before });
        }
        self.started.store(true, Ordering::SeqCst);
    }

    /// The watcher's look at the clipboard: downloads what is new there. Not on the tray's own thread.
    pub fn poll(&self) {
        if !self.prefs.is_watching() || !self.started.load(Ordering::SeqCst) {
            return;
        }
        // the helper reports pasteboard changes: no change, no read
        if !self.clipboard.get().is_some_and(|c| c.may_have_changed()) {
            return;
        }
        let (clip, html) = self.read();
        {
            let mut last = self.last_clip.lock().unwrap();
            if *last == clip {
                return;
            }
            *last = clip.clone();
        }
        self.handle_with(&clip, &html, false);
    }

    /// The tray's "Descargar enlace copiado ahora": like the window field, with what is on the clipboard.
    pub fn download_copied_now(&self) {
        let (text, html) = self.read();
        if !self.handle_with(&text, &html, true) {
            self.ui.status("No hay un enlace de video compatible copiado", &[]);
        }
    }

    // ---------------------------------------------------------------- text → downloads

    /// force: an explicit request, so links already downloaded and sites turned off are taken too.
    pub fn handle(&self, text: &str, force: bool) -> bool {
        self.handle_with(text, "", force)
    }

    /// Queues every supported link found in the text, or in the page when the text is HTML source / the
    /// clipboard also carries HTML (rich copy). Returns true if any link was found.
    fn handle_with(&self, text: &str, rich_html: &str, force: bool) -> bool {
        let source = links::looks_like_html(text);
        let plain = if source { "" } else { text };
        // explicit requests (window field, "Descargar enlace copiado ahora") may use the generic extractor even
        // with embeds off
        let mut found_links = self.links_in(plain, self.prefs.embeds() || force);
        let html = if source { text } else { rich_html };
        let pv = if html.is_empty() { None } else { Some(links::page_videos(html)) };
        let from_page = pv.as_ref().map(|p| self.page_links(p, force)).unwrap_or_default();
        found_links.extend(from_page.iter().cloned());
        let mut found = false;
        let mut ignored = Vec::new();
        for link in found_links {
            // a site turned off: the watcher leaves its links alone; an explicit request still works
            if !force && !self.prefs.site_on(link.site) {
                crate::log::write(format!("Ignored (site off) {}", link.key));
                continue;
            }
            found = true;
            if self.queue.is_queued(&link.key) {
                continue;
            }
            if self.queue.is_done(&link.key) && !force {
                self.ui.status("Ya descargado: %s %s", &[names::label(&link), links::short_key(&link.key)]);
                ignored.push(link);
                continue;
            }
            let page = match &pv {
                Some(p) if from_page.contains(&link) => p.page.clone(),
                _ => None,
            };
            self.queue.add(link, page);
        }
        if found {
            *self.notice.lock().unwrap() =
                if ignored.is_empty() { None } else { Some(Notice { kind: NoticeKind::ALREADY_DONE, links: ignored }) };
        }
        found
    }

    /// The links of the named sites in the text, then what the libraries take of the other URLs (catch-alls).
    fn links_in(&self, text: &str, with_embeds: bool) -> Vec<Link> {
        let mut l = links::find(text);
        l.extend(self.probe.links(&links::other_candidates(text), with_embeds, &Cancel::new()));
        l
    }

    /// Links for the videos of a pasted page. What the page itself plays may go to the generic extractor (copying
    /// a page with a video in it is the request); embedded players only through a real extractor unless embeds is
    /// on, so ad and widget iframes stay out. Falls back to the page's own canonical URL.
    fn page_links(&self, pv: &PageVideos, force: bool) -> Vec<Link> {
        if pv.is_empty() {
            return Vec::new();
        }
        crate::log::write(format!(
            "Pasted page: {} media, {} players, page {}",
            pv.media.len(),
            pv.players.len(),
            pv.page.as_deref().unwrap_or("null")
        ));
        let with_embeds = self.prefs.embeds() || force;
        let mut l = self.links_in(&pv.media.join("\n"), true);
        l.extend(self.links_in(&pv.players.join("\n"), with_embeds));
        if l.is_empty() {
            if let Some(page) = &pv.page {
                l.extend(self.links_in(page, with_embeds));
            }
        }
        l
    }
}

impl IntakeHost for LinkIntake {
    fn submit(&self, text: &str, on_nothing_found: Once<()>) {
        if !self.handle(text, true) {
            on_nothing_found(());
        }
    }

    fn notice(&self) -> Option<Notice> {
        self.notice.lock().unwrap().clone()
    }

    fn accept_notice(&self) {
        let Some(n) = self.notice.lock().unwrap().take() else { return };
        let queue = self.queue.clone();
        std::thread::spawn(move || {
            for link in n.links {
                if !queue.is_queued(&link.key) {
                    queue.add(link, None);
                }
            }
        });
    }

    fn dismiss_notice(&self) {
        *self.notice.lock().unwrap() = None;
    }

    fn copy_to_clipboard_silently(&self, text: &str) {
        *self.last_clip.lock().unwrap() = text.to_string();
        if let Some(c) = self.clipboard.get() {
            c.write(text);
        }
    }
}
