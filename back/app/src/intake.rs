//! Where links come in: the clipboard watcher, the window's Descargar and link sheet, the tray's "download what is
//! copied" and the control channel. Finds the supported links in a text (or in a pasted page), puts the new ones
//! in the queue and keeps a notice of the ones it left alone, for the window to offer.

use crate::hosts::IntakeHost;
use crate::job::{Notice, NoticeKind};
use crate::message::Message;
use crate::names;
use crate::prefs::Prefs;
use crate::queue::DownloadQueue;
use crate::toolsetup;
use crate::tray::{Clipboard, Ui};
use instatray_engine::links::{self, PageVideos};
use instatray_engine::probe::Probe;
use instatray_engine::{Cancel, Link};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};

pub struct LinkIntake {
    prefs: Arc<Prefs>,
    queue: Arc<DownloadQueue>,
    ui: Arc<dyn Ui>,
    clipboard: OnceLock<Arc<dyn Clipboard>>,
    /// Asks the libraries about URLs no rule knows (catch-all sites).
    probe: Probe,
    last_clip: Mutex<String>,
    notice: Mutex<Option<Notice>>,
    /// Set once `skip_what_is_copied` has seen what was on the clipboard at start: the watcher waits for it, or a
    /// "changed" from the helper's start would download (or report) what was copied before the app ran.
    started: AtomicBool,
}

impl LinkIntake {
    pub fn new(prefs: Arc<Prefs>, queue: Arc<DownloadQueue>, ui: Arc<dyn Ui>) -> Arc<LinkIntake> {
        let probe = Probe::new(
            Box::new(toolsetup::library_python),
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
        self.clipboard.get().map_or_else(<(String, String)>::default, |c| c.read())
    }

    // ---------------------------------------------------------------- clipboard

    /// At startup: whatever is on the clipboard already is not downloaded, but the window offers it.
    pub fn skip_what_is_copied(&self) {
        let (text, _) = self.read();
        let copied_before: Vec<Link> = links::find(&text)
            .into_iter()
            .filter(|l| {
                !self.queue.was_downloaded(&l.key) && !self.queue.is_queued(&l.key) && self.prefs.site_on(l.site)
            })
            .collect();
        *self.last_clip.lock().unwrap() = text;
        if !copied_before.is_empty() {
            *self.notice.lock().unwrap() = Some(Notice { kind: NoticeKind::COPIED_BEFORE, links: copied_before });
        }
        self.started.store(true, Ordering::SeqCst);
    }

    /// The watcher's look at the clipboard: downloads what is new there. Not on the tray's own thread.
    fn poll(&self) {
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
            last.clone_from(&clip);
        }
        self.handle_with(&clip, &html, false);
    }

    /// Starts the watcher's thread: the helper's reader (macOS) and the message loop (Windows) only say that the
    /// clipboard may have changed, through the returned sender; several notices waiting make one look.
    pub fn watch(self: &Arc<Self>) -> mpsc::Sender<()> {
        let (tx, rx) = mpsc::channel::<()>();
        let me = self.clone();
        std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    while rx.try_recv().is_ok() {}
                    me.poll();
                }
            })
            .expect("clipboard thread");
        tx
    }

    /// The tray's "Descargar enlace copiado ahora": what the window's Descargar does, said on the status line when
    /// nothing was there.
    pub fn download_copied_now(&self) {
        if !self.submit_copied() {
            self.ui.status(&Message::new("No hay un enlace de video compatible copiado"));
        }
    }

    // ---------------------------------------------------------------- text → downloads

    /// Queues every supported link found in the text, or in the page when the text is HTML source / the
    /// clipboard also carries HTML (rich copy). Returns true if any link was found. force: an explicit request
    /// (the window's Descargar or link sheet, "Descargar enlace copiado ahora", control `get`), so links already
    /// downloaded and sites turned off are taken too.
    fn handle_with(&self, text: &str, rich_html: &str, force: bool) -> bool {
        let (found_links, page) = self.find_links(text, rich_html, force);
        let mut found = false;
        let mut ignored = Vec::new();
        for (link, from_page) in found_links {
            // a site turned off: the watcher leaves its links alone; an explicit request still works
            if !force && !self.prefs.site_on(link.site) {
                crate::log::write(format!("Ignored (site off) {}", link.key));
                continue;
            }
            found = true;
            if self.queue.is_queued(&link.key) {
                continue;
            }
            if self.queue.was_downloaded(&link.key) && !force {
                self.ui.status(&Message::new("Ya descargado: %s").arg(names::job_name(&link)));
                ignored.push(link);
                continue;
            }
            self.queue.add(link, if from_page { page.clone() } else { None });
        }
        if found {
            *self.notice.lock().unwrap() =
                if ignored.is_empty() { None } else { Some(Notice { kind: NoticeKind::ALREADY_DONE, links: ignored }) };
        }
        found
    }

    /// The links in the plain text and in the page (the text itself when it is HTML source, else the rich copy's
    /// HTML), each with whether it came from the page; and the page's own address. Explicit requests (force) may
    /// use the generic extractor even with embeds off.
    fn find_links(&self, text: &str, rich_html: &str, force: bool) -> (Vec<(Link, bool)>, Option<String>) {
        let source = links::looks_like_html(text);
        let with_embeds = self.prefs.embeds() || force;
        let mut found: Vec<(Link, bool)> =
            self.links_in(if source { "" } else { text }, with_embeds).into_iter().map(|l| (l, false)).collect();
        let html = if source { text } else { rich_html };
        if html.is_empty() {
            return (found, None);
        }
        let pv = links::page_videos(html);
        let from_page = self.page_links(&pv, with_embeds);
        for (link, in_page) in &mut found {
            *in_page = from_page.contains(link); // also in the page: it goes with the page
        }
        found.extend(from_page.into_iter().map(|l| (l, true)));
        (found, pv.page)
    }

    /// The links of the named sites in the text, then what the libraries take of the other URLs (catch-alls).
    fn links_in(&self, text: &str, with_embeds: bool) -> Vec<Link> {
        let mut l = links::find(text);
        l.extend(self.probe.links(&links::other_candidates(text), with_embeds, &Cancel::new()));
        l
    }

    /// Links for the videos of a pasted page. What the page itself plays may go to the generic extractor (copying
    /// a page with a video in it is the request); embedded players only through a real extractor unless embeds is
    /// on (or the request is explicit: `with_embeds`), so ad and widget iframes stay out. Falls back to the page's
    /// own canonical URL.
    fn page_links(&self, pv: &PageVideos, with_embeds: bool) -> Vec<Link> {
        if pv.is_empty() {
            return Vec::new();
        }
        crate::log::write(format!(
            "Pasted page: {} media, {} players, page {}",
            pv.media.len(),
            pv.players.len(),
            pv.page.as_deref().unwrap_or("-")
        ));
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
    fn submit(&self, text: &str) -> bool {
        self.handle_with(text, "", true)
    }

    fn submit_copied(&self) -> bool {
        let (text, html) = self.read();
        self.handle_with(&text, &html, true)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cookiefiles::CookieFiles;
    use crate::hosts::QueueHost;
    use crate::job::Status;
    use crate::testkit::{temp_dir, Said};
    use instatray_engine::Site;
    use std::path::PathBuf;

    /// The clipboard: (plain text, HTML), whether the helper said it changed, and what was written to it.
    #[derive(Default)]
    struct Board {
        now: Mutex<(String, String)>,
        changed: AtomicBool,
        written: Mutex<Vec<String>>,
    }

    impl Board {
        fn copy(&self, text: &str, html: &str) {
            *self.now.lock().unwrap() = (text.into(), html.into());
            self.changed.store(true, Ordering::SeqCst);
        }
    }

    impl Clipboard for Board {
        fn read(&self) -> (String, String) {
            self.now.lock().unwrap().clone()
        }
        fn write(&self, text: &str) {
            self.written.lock().unwrap().push(text.into());
        }
        fn may_have_changed(&self) -> bool {
            self.changed.swap(false, Ordering::SeqCst)
        }
    }

    struct World {
        dir: PathBuf,
        intake: Arc<LinkIntake>,
        queue: Arc<DownloadQueue>,
        prefs: Arc<Prefs>,
        board: Arc<Board>,
        said: Arc<Said>,
    }

    impl Drop for World {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// yt:done0000001 was downloaded before; the clipboard starts with `copied`.
    fn world(name: &str, copied: &str) -> World {
        let dir = temp_dir(&format!("intake-{name}"));
        std::fs::write(dir.join("downloaded.txt"), "yt:done0000001\n").unwrap();
        let prefs = Arc::new(Prefs::memory(crate::prefs::Props::new()));
        let cookies = Arc::new(CookieFiles::new(prefs.clone(), dir.join("Downloads")));
        let said = Arc::new(Said::default());
        let queue = DownloadQueue::new(&dir, prefs.clone(), cookies, said.clone());
        queue.load();
        let intake = LinkIntake::new(prefs.clone(), queue.clone(), said.clone());
        let board = Arc::new(Board::default());
        board.copy(copied, "");
        intake.set_clipboard(board.clone());
        World { dir, intake, queue, prefs, board, said }
    }

    const NEW: &str = "https://www.youtube.com/watch?v=new00000001";
    const DONE: &str = "https://www.youtube.com/watch?v=done0000001";

    fn keys(w: &World) -> Vec<String> {
        w.queue.queue_snapshot().iter().map(|j| j.link.key.clone()).collect()
    }

    #[test]
    fn what_was_copied_before_is_offered_not_downloaded() {
        let w = world("before", &format!("{NEW} {DONE}"));
        w.intake.poll();
        assert!(keys(&w).is_empty(), "the watcher waits for the first look");
        w.intake.skip_what_is_copied();
        let n = w.intake.notice().expect("a notice");
        assert_eq!(n.kind, NoticeKind::COPIED_BEFORE);
        assert_eq!(n.links.iter().map(|l| l.key.as_str()).collect::<Vec<_>>(), ["yt:new00000001"], "not the done one");
        w.intake.poll(); // the helper's "changed" at its start: the same text, nothing new
        assert_eq!(keys(&w), [] as [String; 0]);
        w.intake.accept_notice();
        for _ in 0..200 {
            if !keys(&w).is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(keys(&w), ["yt:new00000001"]);
        assert!(w.intake.notice().is_none());
    }

    #[test]
    fn the_watcher_downloads_what_is_new() {
        let w = world("watch", "");
        w.intake.skip_what_is_copied();
        assert!(w.intake.notice().is_none());
        w.board.copy(&format!("mira {NEW}"), "");
        w.intake.poll();
        assert_eq!(keys(&w), ["yt:new00000001"]);
        assert_eq!(w.queue.queue_snapshot()[0].status(), Status::QUEUED);
        // the same text again: no second download; no "changed" from the helper: not even read
        w.board.copy(&format!("mira {NEW}"), "");
        w.intake.poll();
        w.intake.poll();
        assert_eq!(keys(&w).len(), 1);

        // already downloaded: left alone, with a notice and a status line
        w.board.copy(DONE, "");
        w.intake.poll();
        assert_eq!(keys(&w).len(), 1);
        assert_eq!(w.intake.notice().map(|n| n.kind), Some(NoticeKind::ALREADY_DONE));
        assert!(w.said.any("status Ya descargado"));
        w.intake.dismiss_notice();
        assert!(w.intake.notice().is_none());

        // watching off: nothing happens
        w.prefs.set_watching(false);
        w.board.copy("https://www.youtube.com/watch?v=off00000001", "");
        w.intake.poll();
        assert_eq!(keys(&w).len(), 1);
    }

    #[test]
    fn sites_turned_off_and_explicit_requests() {
        let w = world("force", "");
        w.intake.skip_what_is_copied();
        w.prefs.set_site_on(Site::YOUTUBE, false);
        w.board.copy(NEW, "");
        w.intake.poll();
        assert!(keys(&w).is_empty(), "the watcher ignores a site turned off");
        // a link given in the window (force): taken anyway, even what was downloaded before
        assert!(w.intake.submit(&format!("{NEW}\n{DONE}")));
        assert_eq!(keys(&w), ["yt:new00000001", "yt:done0000001"]);
        assert!(!w.intake.submit("hola"), "nothing found is said");

        // the tray's "Descargar enlace copiado ahora" with no link copied: the status line says so
        w.board.copy("sin enlaces", "");
        w.intake.download_copied_now();
        assert!(w.said.any("status No hay un enlace"));
        // the window's Descargar: the same, answered instead of said; a site off is taken too
        assert!(!w.intake.submit_copied());
        w.board.copy("mira https://www.youtube.com/watch?v=copy0000001", "");
        assert!(w.intake.submit_copied());
        assert_eq!(keys(&w), ["yt:new00000001", "yt:done0000001", "yt:copy0000001"]);
    }

    #[test]
    fn a_copied_page_and_a_silent_copy() {
        let w = world("page", "");
        w.intake.skip_what_is_copied();
        // a rich copy: the plain text has no link, its HTML has a YouTube player
        let html = r#"<p>mira</p><iframe src="https://www.youtube.com/embed/page0000001"></iframe>"#;
        w.board.copy("mira", html);
        w.intake.poll();
        assert_eq!(keys(&w), ["yt:page0000001"]);
        // "Copiar enlace": on the clipboard, but the watcher doesn't take it as new
        w.intake.copy_to_clipboard_silently(NEW);
        assert_eq!(w.board.written.lock().unwrap().as_slice(), [NEW]);
        w.board.copy(NEW, "");
        w.intake.poll();
        assert_eq!(keys(&w).len(), 1);
    }
}
