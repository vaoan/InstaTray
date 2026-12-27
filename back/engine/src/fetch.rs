//! Downloads one link with yt-dlp or gallery-dl (`Site::engine`) and reports progress while it runs. Blocking; one
//! call per download. Nothing is ever overwritten (a file already there counts as downloaded).
//!
//! Cancelling: call `cancel()` on the `Cancel` given to `run` (from any thread). The tool and its child processes are
//! killed (and waited for), the partial files it announced are deleted, and `run` returns `Outcome::CANCELLED` with
//! the request cleared (`Cancel::reset`), as Java clears the interrupt it was cancelled with.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use crate::cancel::Stop;
pub use crate::cancel::{Cancel, Cancelled};
use crate::commands;
use crate::cookie_copy::CookieCopy;
use crate::engine::Engine;
use crate::failure;
use crate::fetch_output::FetchOutput;
use crate::jre;
use crate::leftovers;
use crate::link::Link;
use crate::media;
use crate::processes;
use crate::quality::Quality;
use crate::site::Site;
use crate::tools::Tools;

/// gallery-dl file names; "{num:?_//}" adds "_N" only for multi-file posts, so single files don't end in "_None".
pub const GALLERY_DL_FILENAME: &str = "{category}_{id}{num:?_//}.{extension}";
/// Video/animation files kept from gallery-dl posts ("zip" = Pixiv ugoira, converted to mp4 by gallery-dl).
pub const GALLERY_DL_FILTER: &str = "extension in ('mp4', 'webm', 'mov', 'm4v', 'mkv', 'gif', 'zip')";
/// Most items a catch-all yt-dlp link may download (an extractor can return an album or a multi-part episode).
pub const CATCH_ALL_MAX_ITEMS: u32 = 10;
/// yt-dlp prints the title on a line starting with this, before downloading (reported through `Listener::title`).
pub const TITLE_PREFIX: &str = "TITLE ";
/// Line yt-dlp prints before downloading: when the site published the video ("PUBLISHED 20261220").
pub const PUBLISHED_PREFIX: &str = "PUBLISHED ";
/// Line yt-dlp prints before downloading: who posted the video ("AUTHOR horse dentist").
pub const AUTHOR_PREFIX: &str = "AUTHOR ";
/// yt-dlp's output template for the author: the first of these fields the site gives.
pub const AUTHOR_FIELDS: &str = "%(uploader,channel,creator,uploader_id)s";
/// EMBED downloads print what the Generic extractor found on a line starting with this (passed to `Listener::line)`:
/// "extractor · format · protocol · resolution · size · url".
pub const FOUND_PREFIX: &str = "FOUND ";

// Reasons of FAILED_PERMANENT results (callers compare them to show their own text)
pub const NO_VIDEO_IN_POST: &str = "The post has no video or animation (only images)";
pub const PIXIV_LOGIN: &str = "Pixiv needs a one-time login: gallery-dl oauth:pixiv";
pub const LOGIN_NEEDED: &str = "The site asks for a login: export fresh cookies";
pub const ANTI_BOT: &str = "The site blocks automated downloads (anti-bot challenge)";
/// yt-dlp could not solve YouTube's JS challenges: its solver scripts (yt-dlp-ejs) or the JS runtime (deno) are missing.
pub const JS_SOLVER: &str = "yt-dlp cannot solve YouTube's challenges: install yt-dlp[default] (yt-dlp-ejs) and deno";
pub const PAGE_ONLY: &str = "The site only plays this video on its own page (HTTP 403)";
/// EMBED only: most likely the page was copied for its text, so callers may stay silent.
pub const NO_VIDEO_ON_PAGE: &str = "No video found on the page";
pub const NOT_FOUND: &str = "Not found, removed or private";
pub const LIVE: &str = "It is a live stream: not recorded";
pub const NO_VIDEO: &str = "The post has no video";
/// The disk filled up (retrying won't help until space is freed).
pub const DISK_FULL: &str = "The disk is full";
/// Suffix of the reason when the tool is missing: "yt-dlp is not installed".
pub const NOT_INSTALLED: &str = " is not installed";
/// Reason of a FAILED result that ran past `Request::limit`.
pub const TIMED_OUT: &str = "Took longer than the time limit";
/// Reason of a CANCELLED result.
pub const CANCELLED: &str = "Cancelled";

/// Fragments at once in "fast" mode: about 60% faster on a Twitch VOD than one at a time (measured, 2026-12).
pub const FAST_FRAGMENTS: u32 = 8;

/// Free space below this is "the disk is full" for a failure that doesn't say why.
pub const MIN_FREE_BYTES: i64 = leftovers::MIN_FREE_BYTES;

/// What to download and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub link: Link,
    pub out_dir: PathBuf,
    /// When given, every saved file's name gets " [`name_tag`]" right before its extension (characters not allowed in
    /// file names become "_"); when None, names are the site's templates.
    pub name_tag: Option<String>,
    /// A cookie file (see `cookies`); the tool gets a temporary copy with only the link's cookies, deleted afterwards.
    pub cookies: Option<PathBuf>,
    /// None: no time limit; otherwise the download is stopped (and FAILED) after this long.
    pub limit: Option<Duration>,
    pub quality: Quality,
    /// Pieces of a fragmented video (HLS/DASH: Twitch, Kick…) downloaded at once by yt-dlp; 1 = one at a time.
    /// `FAST_FRAGMENTS` is the "fast" value.
    pub fragments: u32,
}

impl Request {
    /// fragments below 1 count as 1 (Java's compact constructor).
    pub fn new(
        link: Link,
        out_dir: PathBuf,
        name_tag: Option<String>,
        cookies: Option<PathBuf>,
        limit: Option<Duration>,
        quality: Quality,
        fragments: u32,
    ) -> Request {
        Request { link, out_dir, name_tag, cookies, limit, quality, fragments: fragments.max(1) }
    }
}

/// What a running download reports. Called from the thread that called `run`, one call at a time.
pub trait Listener {
    /// fraction 0..1 (never 1 before the end), or -1 while unknown (gallery-dl reading a post).
    fn progress(&mut self, fraction: f64, speed: &str, eta: &str);

    /// The video's title (yt-dlp) or the name of the file being written (gallery-dl).
    fn title(&mut self, title: &str);

    /// When the site published the video, "YYYYMMDD" (yt-dlp's `upload_date`); not called when it doesn't say.
    fn published(&mut self, _yyyymmdd: &str) {}

    /// Who posted the video (yt-dlp's uploader, else channel, creator, uploader id); not called when unknown.
    fn author(&mut self, _name: &str) {}

    /// Every other output line of the tool (progress and title lines excluded), as printed.
    fn line(&mut self, raw_output_line: &str);

    /// A file the tool is about to write ("[download] Destination: …").
    fn destination(&mut self, _path: &str) {}

    /// Diagnostics that are not tool output (partial files deleted…).
    fn log(&mut self, _message: &str) {}
}

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outcome {
    DONE,
    FAILED,
    FAILED_PERMANENT,
    CANCELLED,
}

impl Outcome {
    pub const ALL: &'static [Outcome] =
        &[Outcome::DONE, Outcome::FAILED, Outcome::FAILED_PERMANENT, Outcome::CANCELLED];

    pub fn values() -> &'static [Outcome] {
        Self::ALL
    }

    pub fn name(&self) -> &'static str {
        match self {
            Outcome::DONE => "DONE",
            Outcome::FAILED => "FAILED",
            Outcome::FAILED_PERMANENT => "FAILED_PERMANENT",
            Outcome::CANCELLED => "CANCELLED",
        }
    }

    pub fn from_name(name: &str) -> Option<Outcome> {
        Self::ALL.iter().copied().find(|o| o.name() == name)
    }
}

/// `reason`: in the tools' words, or one of this module's constants for permanent failures; "" when DONE.
/// `files`: the saved files (DONE only). `title`: the last title reported, "" if none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchResult {
    pub outcome: Outcome,
    pub reason: String,
    pub files: Vec<String>,
    pub title: String,
}

impl FetchResult {
    pub fn new(outcome: Outcome, reason: String, files: Vec<String>, title: String) -> FetchResult {
        FetchResult { outcome, reason, files, title }
    }

    fn of(outcome: Outcome, reason: &str, title: &str) -> FetchResult {
        FetchResult::new(outcome, reason.to_string(), Vec::new(), title.to_string())
    }
}

/// Downloads the link (see the module comment for cancelling). Returns DONE when the tool ended well and saved (or
/// already had) at least one file; otherwise a failure whose reason says why. Missing tool → `FAILED_PERMANENT`.
pub fn run(r: &Request, tools: &dyn Tools, l: &mut dyn Listener, cancel: &Cancel) -> FetchResult {
    if cancel.is_cancelled() {
        cancel.reset();
        return FetchResult::of(Outcome::CANCELLED, CANCELLED, "");
    }
    let gallery = r.link.site.engine() == Engine::GALLERY_DL;
    let tool = if gallery { "gallery-dl" } else { "yt-dlp" };
    if (if gallery { tools.gallery_dl() } else { tools.yt_dlp() }).is_none() {
        return FetchResult::of(Outcome::FAILED_PERMANENT, &format!("{tool}{NOT_INSTALLED}"), "");
    }
    let started = CookieCopy::of(r).and_then(|cookies| {
        fs::create_dir_all(&r.out_dir)?;
        let argv = command(r, tools, cookies.file());
        let spawned = processes::spawn_merged(processes::command(&argv, &tools.environment()))?;
        Ok((cookies, spawned))
    });
    match started {
        Ok((_cookies, (child, pipe))) => {
            // _cookies lives until the tool is done with it
            let mut out = FetchOutput::new(gallery);
            let w = processes::watch(child, pipe, r.limit, cancel, |p| out.read(p, &mut *l));
            follow(r, l, cancel, &out, w.stop, processes::exit_code(w.status))
        }
        Err(e) => {
            l.line(&format!("ERROR {e}"));
            FetchResult::of(Outcome::FAILED, &e.to_string(), "")
        }
    }
}

/// What the finished (or stopped) run comes to.
fn follow(
    r: &Request,
    l: &mut dyn Listener,
    cancel: &Cancel,
    out: &FetchOutput,
    stop: Option<Stop>,
    exit: i32,
) -> FetchResult {
    match stop {
        Some(Stop::TimedOut) => {
            leftovers::delete_partials(&out.destinations, out.fragments, l);
            return FetchResult::of(Outcome::FAILED, TIMED_OUT, &out.title);
        }
        Some(Stop::Cancelled) => {
            cancel.reset();
            leftovers::delete_partials(&out.destinations, out.fragments, l);
            return FetchResult::of(Outcome::CANCELLED, CANCELLED, &out.title);
        }
        None => {}
    }
    if let Some(e) = &out.error {
        l.line(&format!("ERROR {e}"));
        return FetchResult::of(Outcome::FAILED, &e.to_string(), &out.title);
    }
    if exit == 0 && !out.files.is_empty() {
        return FetchResult::new(Outcome::DONE, String::new(), out.files.clone(), out.title.clone());
    }
    failure(r, exit, out, l)
}

/// Why the run failed: the tool's words classified, then what only the request and the disk can tell.
fn failure(r: &Request, exit: i32, out: &FetchOutput, l: &mut dyn Listener) -> FetchResult {
    let all: Vec<&str> = out.all.iter().map(String::as_str).collect();
    let failed = failure::classify(r.link.site, exit, &out.tail, &all.join("\n"), &out.title);
    // X shows a sensitive post's video only to a logged-in account: to a guest the post has "no video"
    if r.link.site == Site::X && r.cookies.is_none() && failed.reason == NO_VIDEO {
        return FetchResult::of(Outcome::FAILED_PERMANENT, LOGIN_NEEDED, &out.title);
    }
    // a failure worth retrying, with the disk (nearly) full: retrying would only fill it again
    if failed.outcome == Outcome::FAILED && leftovers::low_on_space_in(&r.out_dir, &out.worked_on()) {
        l.log(&format!("Little free space in {}: the failure counts as a full disk", r.out_dir.display()));
        return FetchResult::of(Outcome::FAILED_PERMANENT, DISK_FULL, &out.title);
    }
    failed
}

/// "/Users/x/a.mp4", "C:\Users\x\a.mp4" or "\\server\share\a.mp4": a full file path printed by a tool.
pub fn is_absolute_path(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    if s.starts_with('/') || s.starts_with("\\\\") {
        return true;
    }
    let c: Vec<char> = s.chars().take(3).collect();
    // Character.isLetter(s.charAt(0)): a char outside the BMP is a surrogate there, which is no letter
    c.len() == 3
        && c[0].is_alphabetic()
        && (c[0] as u32) <= 0xFFFF
        && c[1] == ':'
        && (c[2] == '\\' || c[2] == '/')
        && s.encode_utf16().count() > 2
}

// ---------------------------------------------------------------- the rest of the public API, kept by other modules

/// The command line of a download: tool, options, cookie copy (if any), URL.
pub fn command(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    commands::download(r, tools, cookies_copy)
}

/// The video height yt-dlp would download for this request today (same format choice as `run`), asking the site
/// without downloading anything. 0 when unknown: gallery-dl sites, no yt-dlp, a failure or no answer within the
/// limit (60 s when the request has none). Blocking; Err when cancelled (Java: `InterruptedException`).
pub fn planned_height(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<u32, Cancelled> {
    media::planned_height(r, tools, cancel)
}

/// When the site published the video, "YYYYMMDD", asked without downloading (with the request's cookies: private
/// videos answer nothing without them). None when it can't be known: gallery-dl site, no yt-dlp, the site doesn't
/// say, the video is gone, no network. Blocking (45 s when the request has no limit); Err when cancelled.
pub fn published_date(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<Option<String>, Cancelled> {
    media::published_date(r, tools, cancel)
}

/// The command line of `published_date`: only the upload date, nothing downloaded.
pub fn published_date_command(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    commands::published_date(r, tools, cookies_copy)
}

/// A video's publication date and author, each None when the site doesn't say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    pub published: Option<String>,
    pub author: Option<String>,
}

/// Publication date and author, asked without downloading (with the request's cookies). Ok(None) = no answer (no
/// yt-dlp, gallery-dl site, video gone, no network, past the limit: 45 s when the request has none); Details with
/// None fields = the site answered without them. Err when cancelled.
pub fn details(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<Option<Details>, Cancelled> {
    media::details(r, tools, cancel)
}

/// The command line of `details`: one line "date TAB author", nothing downloaded.
pub fn details_command(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    commands::details(r, tools, cookies_copy)
}

/// The author as yt-dlp printed it, or None when it gave none (blank, "NA").
pub fn author(text: Option<&str>) -> Option<String> {
    let t = jre::strip(text.unwrap_or(""));
    (!t.is_empty() && t != "NA").then(|| t.to_string())
}

static UPLOAD_DATE: LazyLock<Regex> = LazyLock::new(|| jre::full(r"(19|20)\d{2}(0[1-9]|1[0-2])(0[1-9]|[12]\d|3[01])"));

/// "20261220" when the text is a plausible yt-dlp `upload_date`, else None ("NA", empty, noise; None = Java's null).
pub fn upload_date(text: Option<&str>) -> Option<String> {
    let t = jre::strip(text.unwrap_or(""));
    UPLOAD_DATE.is_match(t).then(|| t.to_string())
}

/// The command line of `planned_height`: the download's format choice, printing only the height.
pub fn planned_height_command(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    commands::planned_height(r, tools, cookies_copy)
}

/// Height in pixels of a video file's first video stream, read with ffprobe (next to ffmpeg). 0 when unknown:
/// no ffmpeg, no file, not a video. Blocking (at most 20 s).
pub fn video_height(file: &Path, ffmpeg: Option<&str>) -> u32 {
    media::video_height(file, ffmpeg)
}

/// Converts a file to mp4 H.264 + AAC with ffmpeg unless it already is mp4 (or ffmpeg is None): GIFs and webm
/// become mp4 and the original is removed. Returns the final path (the same one when nothing was done). Err with
/// ffmpeg's error output when the conversion failed; `ErrorKind::Interrupted` when cancelled (ffmpeg is killed and its
/// half-written output deleted).
pub fn to_playable_mp4(file: &Path, ffmpeg: Option<&str>, cancel: &Cancel) -> std::io::Result<PathBuf> {
    media::to_playable_mp4(file, ffmpeg, cancel)
}

/// A file the tools leave only while working, so one found when nothing runs is a leftover: "x.mp4.part",
/// "x.mp4.ytdl", "x.mp4.part-Frag12", "x.mp4.part-Frag12.part", "x.temp.mp4" (yt-dlp's fixup), "x.mp4.part.ytdl".
/// Finished videos and yt-dlp's per-format intermediates ("x.f137.mp4") are never counted: those may be wanted.
pub fn is_leftover(file_name: &str) -> bool {
    leftovers::is_leftover(file_name)
}

/// The temporary cookie copies `run` writes ("instatray-cookies-123.txt"), deleted when a run ends.
pub fn is_cookie_copy(file_name: &str) -> bool {
    leftovers::is_cookie_copy(file_name)
}

/// A failure with this little space left is the disk's (`usable_bytes` < 0 = unknown: false).
pub fn low_on_space(usable_bytes: i64, biggest_file: i64) -> bool {
    leftovers::low_on_space(usable_bytes, biggest_file)
}

/// `low_on_space` for a folder and the files a run worked on (their sizes); false when the space can't be read.
pub fn low_on_space_in(out_dir: &Path, files: &[String]) -> bool {
    leftovers::low_on_space_in(out_dir, files)
}

/// Bytes this user may still write in the folder (Java's `getUsableSpace`); None when it can't be read.
pub fn usable_space(dir: &Path) -> Option<i64> {
    leftovers::usable_space(dir)
}
