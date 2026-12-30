//! What a download is made of, for both sides: its status, the state that changes while it lives (`JobState`), the
//! row the channel carries (`Row`); plus what the window's list is made of: Filter (the chips), Notice (links the
//! watcher skipped), the messages both read (`ALREADY_THERE`, `COOKIES_NEEDED`), `keeps_originals`, `NOT_SAID`.
//! The back's live job (its worker's part, the tool output) is the app's job.rs; jobs.tsv, the saved list, its
//! jobline.rs.

use crate::lang::{self, t};
use crate::message::Message;
use instatray_engine::{Engine, Link, Site};
use std::ops::{Deref, DerefMut};

channel_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Status {
        QUEUED,
        DOWNLOADING,
        DONE,
        FAILED,
        CANCELLED,
    }
}

impl Status {
    /// Spanish key.
    pub fn label(self) -> &'static str {
        match self {
            Status::QUEUED => lang::key("En cola"),
            Status::DOWNLOADING => lang::key("Descargando"),
            Status::DONE => lang::key("Listo"),
            Status::FAILED => lang::key("Falló"),
            Status::CANCELLED => lang::key("Cancelado"),
        }
    }
}

channel_enum! {
    /// The window's status chips.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
    pub enum Filter {
        #[default]
        ALL,
        DOWNLOADING,
        QUEUED,
        DONE,
        FAILED,
    }
}

impl Filter {
    pub fn matches(self, status: Status) -> bool {
        match self {
            Filter::ALL => true,
            Filter::DOWNLOADING => status == Status::DOWNLOADING,
            Filter::QUEUED => status == Status::QUEUED,
            Filter::DONE => status == Status::DONE,
            Filter::FAILED => status == Status::FAILED || status == Status::CANCELLED,
        }
    }
}

/// Job.message (its template) of a download that finished without new data: its files were already in the folder.
pub const ALREADY_THERE: &str = lang::key("Ya estaba en la carpeta");

/// Job.message (its template) of a failure the site's cookies would fix: the window's blue button opens Ajustes →
/// Cookies for it.
pub const COOKIES_NEEDED: &str = lang::key("%s pide sesión: exporta cookies nuevas de %s a Descargas");
/// A failure only the user can fix, said by the back, read by the window (its "what to do" and the alert over the
/// list): a tool is missing (`%s`: its name).
pub const TOOL_MISSING: &str = lang::key("Falta %s: pulsa «Instalar o actualizar» en Ajustes y reintenta");
/// yt-dlp lacks its YouTube component.
pub const YOUTUBE_PART_MISSING: &str =
    lang::key("A yt-dlp le falta su componente para YouTube: pulsa «Instalar o actualizar» en Ajustes y reintenta");
/// Pixiv wants the account connected once.
pub const PIXIV_CONNECT: &str =
    lang::key("Pixiv pide conectar tu cuenta (solo una vez): sigue los pasos en la Terminal y reintenta");
pub const DISK_FULL: &str = lang::key("El disco está lleno: libera espacio y reintenta");

/// gallery-dl sites save the site's original files: no quality cap (Ajustes → Calidad leaves them out), nothing to
/// ask the site before downloading (planned height, date, author).
pub fn keeps_originals(site: Site) -> bool {
    site.engine() == Engine::GALLERY_DL
}

/// Job.published / Job.author when the site doesn't say (or can't be asked: gallery-dl); "" = not known yet.
pub const NOT_SAID: &str = "-";

/// What changes while a job lives (the window's copy of a row holds one too, read from the channel).
#[derive(Clone, Debug, PartialEq)]
pub struct JobState {
    pub status: Status,
    /// 0..100 while downloading, -1 when unknown.
    pub percent: i32,
    /// Why it ended as it did (or waits for a retry), worded where it is shown.
    pub message: Message,
    pub files: Vec<String>,
    /// Page the link was found in (pasted HTML), or "" when the link itself was copied.
    pub page: String,
    /// Automatic retries already used for the current request.
    pub attempt: u32,
    /// Video title (or file name): tray tooltip while downloading, and the row title in the window.
    pub title: String,
    /// When the site published the video, "YYYYMMDD"; "" not known yet, [`NOT_SAID`] the site doesn't say.
    pub published: String,
    /// Who posted the video; "" not known yet, [`NOT_SAID`] the site doesn't say.
    pub author: String,
    pub speed: String,
    pub eta: String,
    /// Size of the first downloaded file in bytes, -1 when unknown or missing (not persisted).
    pub bytes: i64,
    /// DONE, but its file is no longer where it was saved (not persisted).
    pub missing: bool,
    /// A waiting automatic retry is not started before this time (epoch ms).
    pub not_before: i64,
    /// When it was downloaded (epoch ms); 0 = not downloaded, or by a version that didn't keep it.
    pub downloaded: i64,
}

impl Default for JobState {
    /// A new job: waiting, nothing known yet.
    fn default() -> JobState {
        JobState {
            status: Status::QUEUED,
            percent: -1,
            message: Message::default(),
            files: Vec::new(),
            page: String::new(),
            attempt: 0,
            title: String::new(),
            published: String::new(),
            author: String::new(),
            speed: String::new(),
            eta: String::new(),
            bytes: -1,
            missing: false,
            not_before: 0,
            downloaded: 0,
        }
    }
}

impl JobState {
    pub fn is_finished(&self) -> bool {
        matches!(self.status, Status::DONE | Status::FAILED | Status::CANCELLED)
    }

    /// A real publication date (not "" nor [`NOT_SAID`]).
    pub fn has_published(&self) -> bool {
        crate::time::parse_yyyymmdd(&self.published).is_some()
    }

    pub fn has_author(&self) -> bool {
        !self.author.is_empty() && self.author != NOT_SAID
    }

    /// "45% · 2.1 MB/s · quedan 0:12" ("preparando…" before the first percentage): a download's progress in the
    /// tray's tooltip and the window's grey line. `spaced`: "45 %" (the window in Spanish).
    pub fn progress_line(&self, spaced: bool) -> String {
        let mut s = if self.percent >= 0 {
            format!("{}{}", self.percent, if spaced { " %" } else { "%" })
        } else {
            t("preparando…")
        };
        if !self.speed.trim().is_empty() {
            s.push_str(" · ");
            s.push_str(&self.speed);
        }
        if !self.eta.trim().is_empty() {
            s.push_str(" · ");
            s.push_str(&lang::f("quedan %s", &[&self.eta]));
        }
        s
    }

    /// "Descargando 45%", "Reintento en 12 s", "Listo"… (Detalles' second line, the control channel's queue).
    pub fn status_text(&self, now: i64) -> String {
        if self.status == Status::DOWNLOADING && self.percent >= 0 {
            return format!("{} {}%", t(self.status.label()), self.percent);
        }
        if self.status == Status::QUEUED && self.not_before > now {
            return lang::f("Reintento en %d s", &[&((self.not_before - now) / 1000).max(1)]);
        }
        t(self.status.label())
    }
}

/// One row as both sides see it: what names it and a copy of its state (the back writes it from its live job,
/// `wire::job`; the window keeps one per row, `wire::read_job`; the search reads it, query.rs). The state's
/// fields read as the row's own (`Deref`).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Unique while the back runs (not persisted): how the front names a row over the channel (PROTOCOL.md).
    pub id: u64,
    pub link: Link,
    /// When the download was asked for (epoch ms).
    pub created: i64,
    pub state: JobState,
}

impl Row {
    /// When it was downloaded, else (failed rows, or saved by a version that didn't keep it) when it was asked
    /// for: what the order and the date words (hoy, ayer…) go by.
    pub fn downloaded_at(&self) -> i64 {
        if self.downloaded > 0 {
            self.downloaded
        } else {
            self.created
        }
    }
}

impl Deref for Row {
    type Target = JobState;
    fn deref(&self) -> &JobState {
        &self.state
    }
}

impl DerefMut for Row {
    fn deref_mut(&mut self) -> &mut JobState {
        &mut self.state
    }
}

// ---------------------------------------------------------------- the notice of skipped links

channel_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[expect(non_camel_case_types, reason = "SCREAMING names: what the channel and the files carry")]
    pub enum NoticeKind {
        ALREADY_DONE,
        COPIED_BEFORE,
    }
}

/// Links the clipboard watcher saw but did not download; a card in the window with a button to get them.
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub links: Vec<Link>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters() {
        assert!(Filter::FAILED.matches(Status::CANCELLED));
        assert!(!Filter::DONE.matches(Status::FAILED));
        assert_eq!(Filter::parse("DONE"), Some(Filter::DONE));
        assert_eq!(Filter::parse("done"), None);
    }

    #[test]
    fn published_dates_and_status_texts() {
        let mut s = JobState { published: "20261220".into(), ..JobState::default() };
        assert!(s.has_published());
        for bad in ["", "-", "2026122x", "20261340"] {
            s.published = bad.into();
            assert!(!s.has_published(), "{bad}");
        }
        lang::force(false);
        s.not_before = 5_000;
        assert_eq!(s.status_text(0), "Reintento en 5 s");
        assert_eq!(s.status_text(9_000), "En cola");
        s.status = Status::DOWNLOADING;
        s.percent = 45;
        assert_eq!(s.status_text(0), "Descargando 45%");
    }

    #[test]
    fn progress_lines() {
        lang::force(false);
        let mut s = JobState { percent: 45, speed: "2.1 MB/s".into(), eta: "0:12".into(), ..JobState::default() };
        assert_eq!(s.progress_line(false), "45% · 2.1 MB/s · quedan 0:12");
        assert_eq!(s.progress_line(true), "45 % · 2.1 MB/s · quedan 0:12");
        s.percent = -1;
        s.eta = " ".into();
        assert_eq!(s.progress_line(false), "preparando… · 2.1 MB/s");
    }
}
