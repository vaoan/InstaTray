//! The command lines the tools are run with.

use std::path::Path;

use crate::engine::Engine;
use crate::fetch::{self, Request};
use crate::progress;
use crate::site::Site;
use crate::tools::Tools;

fn s(x: &str) -> String {
    x.to_string()
}

fn path(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

/// The command line of a download: tool, options, cookie copy (if any), URL.
pub(crate) fn download(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    let site = r.link.site;
    let gallery = site.engine() == Engine::GALLERY_DL;
    let tag = r.name_tag.as_deref().map(safe_tag);
    let mut cmd = if gallery { gallery_dl(r, tools, tag.as_deref()) } else { yt_dlp(r, tools, tag.as_deref()) };
    if !gallery {
        cmd.extend(yt_dlp_extras(r, tools));
    }
    if let Some(c) = cookies_copy {
        cmd.extend([s("--cookies"), path(c)]);
    }
    ending_with_url(cmd, r)
}

/// Java's `List.of(tools.galleryDl(), …)` would throw for a missing tool; here it is "" (callers check first).
fn tool(t: Option<String>) -> String {
    t.unwrap_or_default()
}

fn gallery_dl(r: &Request, tools: &dyn Tools, tag: Option<&str>) -> Vec<String> {
    let filename = match tag {
        None => s(fetch::GALLERY_DL_FILENAME),
        Some(t) => with_tag(fetch::GALLERY_DL_FILENAME, ".{extension}", &t.replace('{', "{{").replace('}', "}}")),
    };
    vec![
        tool(tools.gallery_dl()),
        s("--no-colors"),
        // terminal mode prints progress (pipe mode prints none); full paths; progress from the start
        s("-o"),
        s("output.mode=terminal"),
        s("-o"),
        s("output.shorten=false"),
        s("-o"),
        s("downloader.progress=0"),
        s("-D"),
        path(&r.out_dir),
        s("-f"),
        filename,
        s("--filter"),
        s(fetch::GALLERY_DL_FILTER), // video posts only; images are skipped
        s("--ugoira"),
        s("mp4"),
    ]
}

fn yt_dlp(r: &Request, tools: &dyn Tools, tag: Option<&str>) -> Vec<String> {
    let template = r.link.site.template().unwrap_or("");
    let output = match tag {
        None => s(template),
        Some(t) => with_tag(template, ".%(ext)s", &t.replace('%', "%%")),
    };
    vec![
        tool(tools.yt_dlp()),
        // --print implies quiet mode, which hides progress: force it back on
        s("--newline"),
        s("--no-quiet"),
        s("--progress"),
        s("--no-overwrites"),
        s("--restrict-filenames"),
        s("--progress-template"),
        format!(
            "download:{}%(progress.downloaded_bytes)s %(progress.total_bytes,progress.total_bytes_estimate)s \
             %(progress.speed)s %(progress.eta)s",
            progress::PREFIX
        ),
        s("--no-playlist"),
        s("--match-filter"),
        s("!is_live"), // never start recording a live stream
        s("-f"),
        r.quality.yt_dlp_format(), // within the chosen cap, else whatever there is
        // H.264 + AAC first: QuickTime on Apple Silicon cannot play AV1/VP9
        s("-S"),
        s(CODEC_ORDER),
        s("--merge-output-format"),
        s("mp4"),
        // sites that only offer VP8/VP9 webm (e.g. 9GAG) get converted; files already in mp4 are left alone
        s("--recode-video"),
        s("mp4"),
        // also when the file is already there: a run that died fixing it (disk full) left an MPEG-TS
        // in .mp4 that QuickTime can't open; the fixup probes the file first, so a sound one costs a probe
        s("--fixup"),
        s("force"),
        s("-o"),
        format!("{}/{output}", path(&r.out_dir)),
        s("--print"),
        s("after_move:filepath"),
        s("--print"),
        format!("before_dl:{}%(title)s", fetch::TITLE_PREFIX),
        s("--print"),
        format!("before_dl:{}%(upload_date)s", fetch::PUBLISHED_PREFIX),
        s("--print"),
        format!("before_dl:{}{}", fetch::AUTHOR_PREFIX, fetch::AUTHOR_FIELDS),
        s("--no-simulate"),
    ]
}

/// The yt-dlp options that depend on the tools at hand, the request and the kind of site.
fn yt_dlp_extras(r: &Request, tools: &dyn Tools) -> Vec<String> {
    let site = r.link.site;
    let mut extras = Vec::new();
    if let Some(ff) = tools.ffmpeg() {
        extras.extend([s("--ffmpeg-location"), ff]);
    }
    // HLS/DASH pieces in parallel; a video that is one file is unaffected
    if r.fragments > 1 {
        extras.extend([s("--concurrent-fragments"), r.fragments.to_string()]);
    }
    // a catch-all extractor may hand back a list (album, episode with parts): cap it
    if catch_all(site) {
        extras.extend([s("--playlist-items"), format!("1:{}", fetch::CATCH_ALL_MAX_ITEMS)]);
    }
    // what the Generic extractor found: extractor, format, protocol, size
    if site == Site::EMBED {
        extras.extend([
            s("--print"),
            format!(
                "before_dl:{}%(extractor_key)s · %(format_id)s · %(protocol)s · %(resolution)s · \
                 %(filesize,filesize_approx)s · %(url).120s",
                fetch::FOUND_PREFIX
            ),
        ]);
    }
    extras
}

fn catch_all(site: Site) -> bool {
    site == Site::OTHER || site == Site::EMBED
}

/// Options end with "--": whatever the link says, the tool can't take it for one (both tools accept it).
fn ending_with_url(mut cmd: Vec<String>, r: &Request) -> Vec<String> {
    cmd.push(s("--"));
    cmd.push(r.link.url.clone());
    cmd
}

/// The same sort in the download and in the question about its height, or the answer would be another format.
const CODEC_ORDER: &str = "vcodec:h264,res,acodec:aac";

/// The command line of `fetch::planned_height`: the download's format choice, printing only the height.
pub(crate) fn planned_height(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    let mut cmd = vec![
        tool(tools.yt_dlp()),
        s("--no-warnings"),
        s("--no-playlist"),
        s("-f"),
        r.quality.yt_dlp_format(),
        s("-S"),
        s(CODEC_ORDER),
        s("--print"),
        s("%(height)s"),
    ];
    if catch_all(r.link.site) {
        cmd.extend([s("--playlist-items"), s("1")]);
    }
    if let Some(c) = cookies_copy {
        cmd.extend([s("--cookies"), path(c)]);
    }
    ending_with_url(cmd, r)
}

/// The command line of `fetch::details`: "date TAB author" on one line, nothing downloaded.
pub(crate) fn details(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    let mut cmd = vec![
        tool(tools.yt_dlp()),
        s("--no-warnings"),
        s("--no-playlist"),
        s("--skip-download"),
        s("--print"),
        format!("%(upload_date)s\t{}", fetch::AUTHOR_FIELDS),
    ];
    if catch_all(r.link.site) {
        cmd.extend([s("--playlist-items"), s("1")]);
    }
    if let Some(c) = cookies_copy {
        cmd.extend([s("--cookies"), path(c)]);
    }
    ending_with_url(cmd, r)
}

/// The command line of `fetch::published_date`: only the upload date, nothing downloaded.
pub(crate) fn published_date(r: &Request, tools: &dyn Tools, cookies_copy: Option<&Path>) -> Vec<String> {
    let mut cmd = vec![
        tool(tools.yt_dlp()),
        s("--no-warnings"),
        s("--no-playlist"),
        s("--skip-download"),
        s("--print"),
        s("%(upload_date)s"),
    ];
    if catch_all(r.link.site) {
        cmd.extend([s("--playlist-items"), s("1")]);
    }
    if let Some(c) = cookies_copy {
        cmd.extend([s("--cookies"), path(c)]);
    }
    ending_with_url(cmd, r)
}

/// "name.%(ext)s" → "name [tag].%(ext)s".
fn with_tag(template: &str, extension: &str, tag: &str) -> String {
    match template.strip_suffix(extension) {
        Some(stem) => format!("{stem} [{tag}]{extension}"),
        None => format!("{template} [{tag}]"),
    }
}

/// The tag with characters file names can't hold (on any system) replaced by "_".
pub(crate) fn safe_tag(tag: &str) -> String {
    tag.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c < ' ' || c == '\x7F' { '_' } else { c }).collect()
}
