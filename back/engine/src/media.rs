//! Questions about a video that need a tool but download nothing, and the conversion to mp4.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, LazyLock, Mutex};
use std::thread;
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
use crate::util::lock;

/// How long `planned_height` waits when the request has no limit.
const PLANNED_HEIGHT_LIMIT: Duration = Duration::from_secs(60);
/// How long `details` waits when the request has no limit.
const DETAILS_LIMIT: Duration = Duration::from_secs(45);
/// How long ffprobe may take to read a file's height.
const FFPROBE_LIMIT: Duration = Duration::from_secs(20);
/// How long a finished command's output may still take to be read to its end: a child it left running (yt-dlp's
/// ffmpeg, a plugin's helper) may hold the pipe open long after it exited.
const OUTPUT_DRAIN: Duration = Duration::from_secs(2);

/// See `fetch::planned_height`.
pub(crate) fn planned_height(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<u32, Cancelled> {
    let out = ask(r, tools, cancel, commands::planned_height, PLANNED_HEIGHT_LIMIT)?;
    Ok(out.map_or(0, |out| last_number(&out)))
}

/// See `fetch::details`.
pub(crate) fn details(r: &Request, tools: &dyn Tools, cancel: &Cancel) -> Result<Option<fetch::Details>, Cancelled> {
    let out = ask(r, tools, cancel, commands::details, DETAILS_LIMIT)?;
    Ok(out.and_then(|out| last_answer(&out, details_line)))
}

/// "date TAB author" with a date or yt-dlp's "NA" before the tab; None for anything else (noise).
fn details_line(line: &str) -> Option<fetch::Details> {
    let (date, author) = line.split_once('\t')?;
    let date = jre::strip(date);
    let published = fetch::upload_date(date);
    (published.is_some() || date == "NA").then(|| fetch::Details { published, author: fetch::author(author) })
}

/// The answer read from the last line that gives one (None for the others), or None when none does.
fn last_answer<T>(output: &str, read: impl Fn(&str) -> Option<T>) -> Option<T> {
    jre::split_r(output).into_iter().rev().find_map(read)
}

/// A command line of `commands` asking yt-dlp something without downloading.
type Question = fn(&Request, &dyn Tools, Option<&Path>) -> Vec<String>;

/// yt-dlp's output to a question (with the request's cookies, within its limit or `default_limit`), or None when it
/// can't be asked or the run failed: gallery-dl sites, no yt-dlp, no cookie copy, the tool not starting.
fn ask(
    r: &Request,
    tools: &dyn Tools,
    cancel: &Cancel,
    question: Question,
    default_limit: Duration,
) -> Result<Option<String>, Cancelled> {
    if r.link.site.engine() == Engine::GALLERY_DL || tools.yt_dlp().is_none() {
        return Ok(None);
    }
    let Ok(cookies) = CookieCopy::of(r) else { return Ok(None) };
    let cmd = question(r, tools, cookies.file());
    match run_quietly(&cmd, &tools.environment(), r.limit.unwrap_or(default_limit), cancel) {
        Ok(out) => Ok(Some(out)),
        Err(Quiet::Cancelled) => Err(Cancelled),
        Err(Quiet::Io) => Ok(None),
    }
}

/// See `fetch::video_height`.
pub(crate) fn video_height(file: &Path, ffmpeg: Option<&str>, cancel: &Cancel) -> Result<u32, Cancelled> {
    let Some(ffmpeg) = ffmpeg else { return Ok(0) };
    if !file.is_file() {
        return Ok(0);
    }
    let ffprobe = ffprobe_for(Path::new(ffmpeg));
    if !processes::is_executable(&ffprobe) {
        return Ok(0);
    }
    let (ffprobe, file) = (ffprobe.to_string_lossy(), file.to_string_lossy());
    let cmd =
        [&*ffprobe, "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=height", "-of", "csv=p=0", &file];
    match run_quietly(&cmd, &[], FFPROBE_LIMIT, cancel) {
        Ok(out) => Ok(last_number(&out)),
        Err(Quiet::Cancelled) => Err(Cancelled),
        Err(Quiet::Io) => Ok(0),
    }
}

/// See `fetch::ffprobe_for`.
pub(crate) fn ffprobe_for(ffmpeg: &Path) -> PathBuf {
    let name = ffmpeg.file_name().map_or_else(String::new, |n| n.to_string_lossy().replace("ffmpeg", "ffprobe"));
    ffmpeg.with_file_name(name)
}

/// Why `run_quietly` has no output: cancelled, or the command could not start.
enum Quiet {
    Cancelled,
    Io,
}

/// The output (stdout and stderr) of a short command, or "" when it ran past the limit (it is killed). The output is
/// read on its own thread, which gets `OUTPUT_DRAIN` after the command ended (what it read by then is the answer).
fn run_quietly<S: AsRef<OsStr>>(
    argv: &[S],
    env: &[(String, String)],
    limit: Duration,
    cancel: &Cancel,
) -> Result<String, Quiet> {
    let (child, mut pipe) = processes::spawn_merged(processes::command(argv, env)).map_err(|_| Quiet::Io)?;
    let out = Arc::new(Mutex::new(Vec::new()));
    let (ended, read_to_end) = mpsc::channel();
    let reading = Arc::clone(&out);
    // not joined: it ends when the pipe closes (the reader thread of Java, a daemon)
    thread::Builder::new()
        .name("fetch-query".into())
        .spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                lock(&reading).extend_from_slice(&buf[..n]);
            }
            let _ = ended.send(());
        })
        .map_err(|_| Quiet::Io)?;
    let w = processes::watch(child, io::empty(), Some(limit), cancel, |_| ());
    match w.stop {
        Some(Stop::Cancelled) => Err(Quiet::Cancelled),
        Some(Stop::TimedOut) => Ok(String::new()),
        None => {
            let _ = read_to_end.recv_timeout(OUTPUT_DRAIN);
            // as printed: Java joins readLine's lines with '\n', which reads the same, as its callers split on any
            // break
            Ok(String::from_utf8_lossy(&lock(&out)).into_owned())
        }
    }
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| jre::full(r"\d{1,5}"));

/// The last line that is a whole number ("720"), 0 when none ("NA", errors).
pub(crate) fn last_number(output: &str) -> u32 {
    last_answer(output, |line| {
        let t = jre::trim(line);
        if NUMBER.is_match(t) {
            t.parse().ok()
        } else {
            None
        }
    })
    .unwrap_or(0)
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
    let out_name = format!("{stem}.mp4");
    let cmd = [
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
        &out_name,
    ];
    let out = PathBuf::from(&out_name);
    let (child, pipe) = processes::spawn_merged(processes::command(&cmd, &[]))?;
    let w = processes::watch(child, pipe, None, cancel, processes::read_all);
    if w.stop.is_some() {
        let _ = fs::remove_file(&out); // half-written by the stopped ffmpeg
        return Err(io::Error::new(io::ErrorKind::Interrupted, fetch::CANCELLED));
    }
    if w.status.is_some_and(|s| s.success()) && out.exists() {
        jre::delete_if_exists(file)?;
        return Ok(out);
    }
    Err(io::Error::other(jre::trim(&String::from_utf8_lossy(&w.value))))
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_child_left_holding_the_output_does_not_hold_the_answer() {
        // sh ends at once; the sleep it leaves behind keeps the pipe open for 8 s (Java's reader.join(OUTPUT_DRAIN_MS))
        let started = Instant::now();
        let out = run_quietly(&["sh", "-c", "echo 720; sleep 8 &"], &[], Duration::from_secs(30), &Cancel::new());
        assert_eq!(out.ok().as_deref(), Some("720\n"));
        let took = started.elapsed();
        assert!(took >= OUTPUT_DRAIN && took < OUTPUT_DRAIN + Duration::from_secs(3), "took {took:?}");
    }

    #[test]
    fn a_short_command_is_read_to_its_end() {
        let started = Instant::now();
        let out = run_quietly(&["sh", "-c", "echo 1080; echo 720"], &[], Duration::from_secs(30), &Cancel::new());
        assert_eq!(out.ok().map(|o| last_number(&o)), Some(720));
        assert!(started.elapsed() < OUTPUT_DRAIN, "no wait when the output ends with the command");
    }
}
