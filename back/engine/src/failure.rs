//! Why a download that ended without files failed, from the tool's output, and whether retrying could help.

use crate::engine::Engine;
use crate::fetch::{self, FetchResult, Outcome};
use crate::jre;
use crate::site::Site;

/// How yt-dlp starts an error line.
const ERROR: &str = "ERROR: ";

/// `exit`: the tool's exit code; `tail`: the last output line; `all`: the output (the last lines of it).
pub(crate) fn classify(site: Site, exit: i32, tail: &str, all: &str, title: &str) -> FetchResult {
    let gallery = site.engine() == Engine::GALLERY_DL;
    let reason = if any_in(all, &["No space left on device", "Errno 28", "not enough space on the disk"]) {
        fetch::DISK_FULL // first: the failing path may name "cookies", which reads as a login problem
    } else if gallery && exit == 0 {
        fetch::NO_VIDEO_IN_POST
    } else if site == Site::PIXIV && any_in(all, &["refresh-token", "401", "Unauthorized", "OAuth"]) {
        fetch::PIXIV_LOGIN
    } else if gallery && any_in(all, &["403", "401", "login", "Forbidden", "cookies"]) {
        fetch::LOGIN_NEEDED
    } else if all.contains("anti-bot challenge") {
        fetch::ANTI_BOT // retrying never helps
    } else if all.contains("challenge solving failed")
        && any_in(all, &["Requested format is not available", "Only images are available"])
    {
        // YouTube without yt-dlp's challenge solver (yt-dlp-ejs) or a JS runtime: only storyboards are offered
        fetch::JS_SOLVER
    } else if site == Site::EMBED && any_in(all, &["HTTP Error 403", "Forbidden"]) {
        fetch::PAGE_ONLY // the server refuses anything but its own player: no workaround
    } else if site == Site::EMBED && (tail.contains("Unsupported URL") || all.contains("404")) {
        fetch::NO_VIDEO_ON_PAGE
    } else if any_in(all, &["404", "NotFound", "not found"]) || any_in(all, GONE) {
        fetch::NOT_FOUND
    } else if exit == 0 || tail.contains("is_live") {
        fetch::LIVE
    } else if any_in(tail, &["There is no video", "No video could be found"]) {
        fetch::NO_VIDEO
    } else if only_photos(all) {
        fetch::NO_VIDEO_IN_POST
    } else if any_in(tail, &["login", "cookies", "Sign in"]) && !tail.contains("rate-limit") {
        fetch::LOGIN_NEEDED
    } else {
        // network, rate limits, server errors: worth retrying
        let said = tail.strip_prefix(ERROR).unwrap_or(tail);
        return FetchResult::new(Outcome::FAILED, said.to_string(), Vec::new(), title.to_string());
    };
    FetchResult::new(Outcome::FAILED_PERMANENT, reason.to_string(), Vec::new(), title.to_string())
}

/// What a site says of a video that isn't there (never was, or taken down): asking again gets the same answer.
/// YouTube's sentences; "unavailable" alone would also take "Service Unavailable" and blocks that do pass.
const GONE: &[&str] =
    &["This video is unavailable", "This video has been removed", "This video is no longer available"];

fn any_in(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text.contains(w))
}

/// Every error says the item has no video: a post of photos only. A carousel's items fail one by one and its last
/// line is the playlist's end, so the last line alone looked like a failure worth retrying.
fn only_photos(all: &str) -> bool {
    let errors: Vec<&str> = jre::lines(all).into_iter().filter(|l| l.starts_with(ERROR)).collect();
    !errors.is_empty() && errors.iter().all(|l| l.contains("No video formats found"))
}
