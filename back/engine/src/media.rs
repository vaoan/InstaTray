//! Questions about a video that need a tool but download nothing, and the conversion to mp4.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use crate::cancel::{Cancel, Cancelled, Stop};
use crate::commands;
use crate::cookie_copy::CookieCopy;
use crate::engine::Engine;
use crate::fetch::{self, Request};
use crate::jre;
use crate::processes;
use crate::tools::Tools;

/// See `fetch::planned_height`.
pub(crate) fn planned_height(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<u32, Cancelled> {
    if r.link.site.engine() == Engine::GALLERY_DL || tools.yt_dlp().is_none() {
        return Ok(0);
    }
    let Ok(cookies) = CookieCopy::of(r) else { return Ok(0) };
    let cmd = commands::planned_height(r, tools, cookies.file());
    let limit = r.limit.unwrap_or(Duration::from_secs(60));
    match run_quietly(&cmd, &tools.environment(), limit, cancel) {
        Ok(out) => Ok(last_number(&out)),
        Err(Quiet::Cancelled) => Err(Cancelled),
        Err(Quiet::Io) => Ok(0),
    }
}

/// See `fetch::details`.
pub(crate) fn details(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<Option<fetch::Details>, Cancelled> {
    if r.link.site.engine() == Engine::GALLERY_DL || tools.yt_dlp().is_none() {
        return Ok(None);
    }
    let Ok(cookies) = CookieCopy::of(r) else {
        return Ok(None);
    };
    let cmd = commands::details(r, tools, cookies.file());
    let limit = r.limit.unwrap_or(Duration::from_secs(45));
    match run_quietly(&cmd, &tools.environment(), limit, cancel) {
        Ok(out) => Ok(jre::split_r(&out).into_iter().rev().find_map(|line| {
            let (date, author) = line.split_once('\t')?;
            let date = jre::strip(date);
            // the answer line: a date or yt-dlp's "NA" before the tab (anything else is noise)
            let published = fetch::upload_date(Some(date));
            (published.is_some() || date == "NA")
                .then(|| fetch::Details { published, author: fetch::author(Some(author)) })
        })),
        Err(Quiet::Cancelled) => Err(Cancelled),
        Err(Quiet::Io) => Ok(None),
    }
}

/// See `fetch::published_date`.
pub(crate) fn published_date(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<Option<String>, Cancelled> {
    if r.link.site.engine() == Engine::GALLERY_DL || tools.yt_dlp().is_none() {
        return Ok(None);
    }
    let Ok(cookies) = CookieCopy::of(r) else {
        return Ok(None);
    };
    let cmd = commands::published_date(r, tools, cookies.file());
    let limit = r.limit.unwrap_or(Duration::from_secs(45));
    match run_quietly(&cmd, &tools.environment(), limit, cancel) {
        Ok(out) => Ok(jre::split_r(&out).into_iter().rev().find_map(|l| fetch::upload_date(Some(l)))),
        Err(Quiet::Cancelled) => Err(Cancelled),
        Err(Quiet::Io) => Ok(None),
    }
}

/// See `fetch::video_height`.
pub(crate) fn video_height(file: &Path, ffmpeg: Option<&str>) -> u32 {
    let Some(ffmpeg) = ffmpeg else { return 0 };
    if !file.is_file() {
        return 0;
    }
    let ff = Path::new(ffmpeg);
    let probe_name = ff.file_name().map(|n| n.to_string_lossy().replace("ffmpeg", "ffprobe")).unwrap_or_default();
    let ffprobe = ff.with_file_name(probe_name);
    if !processes::is_executable(&ffprobe) {
        return 0;
    }
    let cmd: Vec<String> = [
        ffprobe.to_string_lossy().as_ref(),
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=height",
        "-of",
        "csv=p=0",
        file.to_string_lossy().as_ref(),
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    run_quietly(&cmd, &[], Duration::from_secs(20), &Cancel::new()).map_or(0, |out| last_number(&out))
}

pub(crate) enum Quiet {
    Cancelled,
    Io,
}

/// The output (stdout and stderr) of a short command, or "" when it ran past the limit (it is killed).
fn run_quietly(argv: &[String], env: &[(String, String)], limit: Duration, cancel: &Cancel) -> Result<String, Quiet> {
    let (child, pipe) = processes::spawn_merged(processes::command(argv, env)).map_err(|_| Quiet::Io)?;
    let w = processes::watch(child, pipe, Some(limit), cancel, |out| {
        let mut bytes = Vec::new();
        let _ = out.read_to_end(&mut bytes);
        bytes
    });
    match w.stop {
        Some(Stop::Cancelled) => Err(Quiet::Cancelled),
        Some(Stop::TimedOut) => Ok(String::new()),
        None => {
            // Java reads it with readLine and joins the lines with '\n'
            let text = String::from_utf8_lossy(&w.value);
            Ok(jre::lines(&text).iter().fold(String::new(), |mut all, l| {
                all.push_str(l);
                all.push('\n');
                all
            }))
        }
    }
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| jre::full(r"\d{1,5}"));

/// The last line that is a whole number ("720"), 0 when none ("NA", errors).
pub(crate) fn last_number(output: &str) -> u32 {
    let mut found = 0;
    for line in jre::split_r(output) {
        let t = jre::trim(line);
        if NUMBER.is_match(t) {
            found = t.parse().unwrap_or(0);
        }
    }
    found
}

/// See `fetch::to_playable_mp4`.
pub(crate) fn to_playable_mp4(file: &Path, ffmpeg: Option<&str>, cancel: &Cancel) -> io::Result<PathBuf> {
    let name = file.to_string_lossy().to_string();
    let Some(ffmpeg) = ffmpeg else {
        return Ok(file.to_path_buf());
    };
    if name.to_lowercase().ends_with(".mp4") {
        return Ok(file.to_path_buf());
    }
    // name.replaceFirst("\\.[A-Za-z0-9]+$", "") + ".mp4"
    let stem = match name.rfind('.') {
        Some(i) if i + 1 < name.len() && name[i + 1..].bytes().all(|b| b.is_ascii_alphanumeric()) => &name[..i],
        _ => name.as_str(),
    };
    let out = PathBuf::from(format!("{stem}.mp4"));
    let cmd: Vec<String> = [
        ffmpeg,
        "-y",
        "-loglevel",
        "error",
        "-i",
        &name,
        "-c:v",
        "libx264",
        "-pix_fmt",
        "yuv420p",
        "-vf",
        "scale=trunc(iw/2)*2:trunc(ih/2)*2",
        "-c:a",
        "aac",
        "-movflags",
        "+faststart",
        out.to_string_lossy().as_ref(),
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    let (child, pipe) = processes::spawn_merged(processes::command(&cmd, &[]))?;
    let w = processes::watch(child, pipe, None, cancel, |o| {
        let mut bytes = Vec::new();
        let _ = o.read_to_end(&mut bytes);
        bytes
    });
    if w.stop.is_some() {
        let _ = fs::remove_file(&out); // half-written by the stopped ffmpeg
        return Err(io::Error::new(io::ErrorKind::Interrupted, fetch::CANCELLED));
    }
    let err = jre::trim(&String::from_utf8_lossy(&w.value)).to_string();
    if w.status.is_some_and(|s| s.success()) && out.exists() {
        match fs::remove_file(file) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        return Ok(out);
    }
    Err(io::Error::other(err))
}
