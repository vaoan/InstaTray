//! Reading the tools' progress lines. yt-dlp prints `PREFIX` lines through the progress template that
//! `fetch::command` gives it ("PROG downloaded total speed eta"); gallery-dl in terminal mode prints
//! " 45%  1.20MB 300.00kB/s". One `Progress` follows one yt-dlp run (it needs the earlier lines to weigh video and
//! audio parts).

use std::sync::LazyLock;

use regex::Regex;

use crate::jre;

/// yt-dlp progress-template lines: "PROG `downloaded_bytes` `total_bytes` speed eta".
pub const PREFIX: &str = "PROG ";
/// yt-dlp's line for each file it starts writing: "[download] Destination: /path".
pub(crate) const DESTINATION: &str = "[download] Destination:";
/// Shares of the bar for the two files of a "video+audio" format: the video is by far the larger one.
const VIDEO_SHARE: f64 = 0.9;
const AUDIO_SHARE: f64 = 0.1;
/// Bytes in a kibibyte and a mebibyte (what "KB/s" and "MB/s" count).
const KIB: f64 = 1024.0;
const MIB: f64 = KIB * KIB;

/// One reading: fraction 0..1 or -1 while unknown; speed and eta formatted for people, "" when unknown.
#[derive(Clone, Debug, PartialEq)]
pub struct Update {
    pub fraction: f64,
    pub speed: String,
    pub eta: String,
}

impl Update {
    pub fn new(fraction: f64, speed: String, eta: String) -> Update {
        Update { fraction, speed, eta }
    }
}

/// gallery-dl terminal-mode progress: " 45%  1.20MB 300.00kB/s".
static GALLERY_DL_PERCENT: LazyLock<Regex> = LazyLock::new(|| jre::re(r"^\s*(\d{1,3})%\s+\S+\s+([\d.]+[kMG]?B/s)?"));
static FORMATS: LazyLock<Regex> = LazyLock::new(|| jre::re(r"Downloading \d+ format\(s\): (\S+)"));

#[derive(Clone, Debug)]
pub struct Progress {
    parts: u32,
    part: i32,
    /// Highest fraction of the current file: with fragments downloaded in parallel the readings arrive out of order.
    best: f64,
}

impl Default for Progress {
    fn default() -> Self {
        Progress { parts: 1, part: -1, best: -1.0 }
    }
}

/// Java's `trim().split("\\s+")`.
fn fields(data: &str) -> Vec<&str> {
    let t = jre::trim(data);
    if t.is_empty() {
        return vec![""];
    }
    t.split([' ', '\t', '\n', '\x0B', '\x0C', '\r']).filter(|f| !f.is_empty()).collect()
}

/// `Double.parseDouble` for what yt-dlp prints (numbers, or "NA").
fn parse_double(s: &str) -> Option<f64> {
    let t = jre::trim(s);
    let t = t.strip_suffix(['d', 'D', 'f', 'F']).unwrap_or(t);
    if t.is_empty() || t.chars().any(|c| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E')) {
        // Java takes "NaN" and "Infinity" spelled so; Rust's parser also takes "inf", "nan"…: only Java's words
        return match t {
            "NaN" | "+NaN" | "-NaN" => Some(f64::NAN),
            "Infinity" | "+Infinity" => Some(f64::INFINITY),
            "-Infinity" => Some(f64::NEG_INFINITY),
            _ => None,
        };
    }
    t.parse().ok()
}

impl Progress {
    pub fn new() -> Progress {
        Progress::default()
    }

    /// Turns yt-dlp's per-file byte progress into one overall fraction. A "video+audio" format downloads two files
    /// back to back (`on_line` counts them); the video gets 90% of the bar since it is by far the larger one.
    /// Returns -1 while the size is unknown ("NA").
    pub fn update(&mut self, data: &str) -> f64 {
        self.fraction(&fields(data))
    }

    /// `update` for a line already split into its fields.
    fn fraction(&mut self, f: &[&str]) -> f64 {
        if f.len() < 2 {
            return -1.0;
        }
        let (Some(done), Some(total)) = (parse_double(f[0]), parse_double(f[1])) else {
            return -1.0; // "NA" while the size is unknown
        };
        if total <= 0.0 {
            return -1.0;
        }
        let frac = java_math(1.0, done / total, f64::min);
        let idx = self.part.max(0);
        let overall = if self.parts == 2 {
            if idx == 0 {
                frac * VIDEO_SHARE
            } else {
                VIDEO_SHARE + frac * AUDIO_SHARE
            }
        } else {
            frac
        };
        self.best = java_math(self.best, overall, f64::max); // never backwards (concurrent fragments report out of order)
        self.best
    }

    /// Every other yt-dlp output line: notices how many parts the format has and when the next one starts.
    pub fn on_line(&mut self, line: &str) {
        if let Some(m) = FORMATS.captures(line) {
            self.parts = if m[1].contains('+') { 2 } else { 1 };
        }
        if line.starts_with(DESTINATION) {
            self.part += 1;
            if self.parts == 1 {
                self.best = -1.0; // the next item of a list starts from zero; a video's audio part continues
            }
        }
    }

    /// A yt-dlp `PREFIX` line (with the prefix), or None if it isn't one.
    pub fn yt_dlp(&mut self, line: &str) -> Option<Update> {
        let data = line.strip_prefix(PREFIX)?;
        let pf = fields(data);
        let speed = match pf.get(2) {
            Some(s) if *s != "NA" => format_speed(parse_or(s, 0.0)),
            _ => String::new(),
        };
        let eta = match pf.get(3) {
            Some(s) if *s != "NA" => format_eta(parse_or(s, 0.0) as i64),
            _ => String::new(),
        };
        Some(Update::new(self.fraction(&pf), speed, eta))
    }
}

/// `Math.min` / `Math.max` (`pick` = `f64::min` / `f64::max`): NaN wins, where Rust's would drop it.
fn java_math(a: f64, b: f64, pick: fn(f64, f64) -> f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        pick(a, b)
    }
}

/// A gallery-dl progress line, or None if it isn't one. The percentage stays below 100 until the file is saved.
pub fn gallery_dl(line: &str) -> Option<Update> {
    let gp = GALLERY_DL_PERCENT.captures(line)?;
    let speed = gp.get(2).map_or_else(String::new, |s| s.as_str().replace("kB/s", " KB/s").replace("MB/s", " MB/s"));
    let pct = gp[1].parse::<u32>().unwrap_or(0).min(99);
    Some(Update::new(f64::from(pct) / 100.0, speed, String::new()))
}

/// Whole percent for a fraction, never 100 before the download ends; -1 for an unknown fraction.
pub fn percent(fraction: f64) -> i32 {
    if fraction < 0.0 {
        return -1;
    }
    // (int) Math.min(99, Math.round(fraction * 100)); Math.round of NaN is 0
    let x = fraction * 100.0;
    let rounded = if x.is_nan() {
        0
    } else {
        let f = x.floor();
        (if x - f >= 0.5 { f + 1.0 } else { f }) as i64
    };
    rounded.min(99) as i32
}

pub fn format_speed(bytes_per_sec: f64) -> String {
    if bytes_per_sec >= MIB {
        format!("{} MB/s", jre::format_fixed(bytes_per_sec / MIB, 1))
    } else if bytes_per_sec >= KIB {
        format!("{} KB/s", jre::format_fixed(bytes_per_sec / KIB, 0))
    } else {
        format!("{} B/s", jre::format_fixed(bytes_per_sec, 0))
    }
}

pub fn format_eta(seconds: i64) -> String {
    let (h, m, sec) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

fn parse_or(s: &str, fallback: f64) -> f64 {
    parse_double(s).unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use super::*;

    // ProgressTest.java
    #[test]
    fn progress_test() {
        let mut p = Progress::new();
        let u = p.yt_dlp("PROG 512 1024 2097152 75").unwrap();
        assert_eq!(u.fraction, 0.5);
        assert_eq!(u.speed, "2.0 MB/s");
        assert_eq!(u.eta, "1:15");
        assert_eq!(p.yt_dlp("PROG 10 NA NA NA").unwrap().fraction, -1.0);
        assert_eq!(p.yt_dlp("PROG 10 NA NA NA").unwrap().speed, "");
        assert_eq!(p.yt_dlp("[download] Destination: /tmp/a.mp4"), None);

        // concurrent fragments report out of order: the bar never goes back
        let mut frag = Progress::new();
        frag.on_line("[info] abc: Downloading 1 format(s): 480p");
        frag.on_line("[download] Destination: /v/a.mp4");
        frag.update("50 100");
        assert_eq!(percent(frag.update("40 100")), 50, "neverBackwards");
        assert_eq!(percent(frag.update("60 100")), 60, "forwardsAgain");
        frag.on_line("[download] Destination: /v/b.mp4"); // the next item of a list
        assert_eq!(percent(frag.update("10 100")), 10, "nextItemFromZero");
        let mut two = Progress::new();
        two.on_line("[info] abc: Downloading 1 format(s): 137+140");
        two.on_line("[download] Destination: /v/a.f137.mp4");
        assert_eq!(percent(two.update("50 100")), 45, "videoPartWeighs90");
        two.on_line("[download] Destination: /v/a.f140.m4a");
        assert_eq!(percent(two.update("50 100")), 95, "audioPartLast10");
        assert_eq!(percent(two.update("100 100")), 99, "never100BeforeEnd");

        let g = gallery_dl(" 45%  1.20MB 300.00kB/s").unwrap();
        assert_eq!(percent(g.fraction), 45);
        assert_eq!(g.speed, "300.00 KB/s");
        assert_eq!(percent(gallery_dl("100%  3.0MB 1.0MB/s").unwrap().fraction), 99);
        assert_eq!(gallery_dl("  /v/pixiv_1.mp4"), None);
        assert_eq!(percent(-1.0), -1);
        assert_eq!(format_eta(3661), "1:01:01");
    }

    #[test]
    fn speeds_round_like_java() {
        assert_eq!(format_speed(2560.0), "3 KB/s"); // 2.5 → 3 (half-up)
        assert_eq!(format_speed(512.0), "512 B/s");
        assert_eq!(format_speed(1.5 * MIB + 1.0), "1.5 MB/s");
        assert_eq!(fields(""), vec![""]);
        assert_eq!(Progress::new().update(""), -1.0);
    }
}
