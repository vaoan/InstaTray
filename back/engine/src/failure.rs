//! Why a download that ended without files failed, from the tool's output, and whether retrying could help.

use crate::engine::Engine;
use crate::fetch::{self, FetchResult, Outcome};
use crate::jre;
use crate::site::Site;

/// `exit`: the tool's exit code; `tail`: the last output line; `all`: the output (the last lines of it).
pub(crate) fn classify(site: Site, exit: i32, tail: &str, all: &str, title: &str) -> FetchResult {
    let gallery = site.engine() == Engine::GALLERY_DL;
    let has = |s: &str| all.contains(s);
    let reason = if has("No space left on device") || has("Errno 28") || has("not enough space on the disk") {
        fetch::DISK_FULL // first: the failing path may name "cookies", which reads as a login problem
    } else if gallery && exit == 0 {
        fetch::NO_VIDEO_IN_POST
    } else if site == Site::PIXIV && (has("refresh-token") || has("401") || has("Unauthorized") || has("OAuth")) {
        fetch::PIXIV_LOGIN
    } else if gallery && (has("403") || has("401") || has("login") || has("Forbidden") || has("cookies")) {
        fetch::LOGIN_NEEDED
    } else if has("anti-bot challenge") {
        fetch::ANTI_BOT // retrying never helps
    } else if has("challenge solving failed")
        && (has("Requested format is not available") || has("Only images are available"))
    {
        // YouTube without yt-dlp's challenge solver (yt-dlp-ejs) or a JS runtime: only storyboards are offered
        fetch::JS_SOLVER
    } else if site == Site::EMBED && (has("HTTP Error 403") || has("Forbidden")) {
        fetch::PAGE_ONLY // the server refuses anything but its own player: no workaround
    } else if site == Site::EMBED && (tail.contains("Unsupported URL") || has("404")) {
        fetch::NO_VIDEO_ON_PAGE
    } else if has("404") || has("NotFound") || has("not found") {
        fetch::NOT_FOUND
    } else if exit == 0 || tail.contains("is_live") {
        fetch::LIVE
    } else if tail.contains("There is no video") || tail.contains("No video could be found") {
        fetch::NO_VIDEO
    } else if only_photos(all) {
        fetch::NO_VIDEO_IN_POST
    } else if (tail.contains("login") || tail.contains("cookies") || tail.contains("Sign in"))
        && !tail.contains("rate-limit")
    {
        fetch::LOGIN_NEEDED
    } else {
        // network, rate limits, server errors: worth retrying
        let reason = tail.strip_prefix("ERROR: ").unwrap_or(tail);
        return FetchResult::new(Outcome::FAILED, reason.to_string(), Vec::new(), title.to_string());
    };
    FetchResult::new(Outcome::FAILED_PERMANENT, reason.to_string(), Vec::new(), title.to_string())
}

/// Every error says the item has no video: a post of photos only. A carousel's items fail one by one and its last
/// line is the playlist's end, so the last line alone looked like a failure worth retrying.
fn only_photos(all: &str) -> bool {
    let errors: Vec<&str> = jre::lines(all).into_iter().filter(|l| l.starts_with("ERROR: ")).collect();
    !errors.is_empty() && errors.iter().all(|l| l.contains("No video formats found"))
}
