//! What one run's output said: files, announced destinations, title, last line, the last lines.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::fetch::{self, Listener};
use crate::jre;
use crate::progress::{self, Progress, Update};

/// "[download] /x.mp4 has already been downloaded" or "[FixupM3u8] Fixing … of \"/x.mp4\"".
static MENTIONED_FILE: LazyLock<Regex> =
    LazyLock::new(|| jre::re(r#"^\[download\] (.+) has already been downloaded$|^\[Fixup\w*\] .* of "(.+)"$"#));
static TOTAL_FRAGMENTS: LazyLock<Regex> = LazyLock::new(|| jre::re(r"^\[\w+\] Total fragments: (\d{1,6})"));
const DESTINATION: &str = "[download] Destination: ";
const MAX_LINES: usize = 400;

pub(crate) struct FetchOutput {
    gallery: bool,
    progress: Progress,
    pub(crate) files: Vec<String>,
    pub(crate) destinations: Vec<String>,
    pub(crate) all: VecDeque<String>,
    /// Files the run worked on without announcing them (already there, being fixed): sizes only, never deleted.
    pub(crate) mentioned: Vec<String>,
    /// "[hlsnative] Total fragments: N": with concurrent fragments each one is its own ".part-FragK" file.
    pub(crate) fragments: u32,
    pub(crate) title: String,
    pub(crate) tail: String,
    pub(crate) error: Option<io::Error>,
}

impl FetchOutput {
    pub(crate) fn new(gallery: bool) -> FetchOutput {
        FetchOutput {
            gallery,
            progress: Progress::new(),
            files: Vec::new(),
            destinations: Vec::new(),
            all: VecDeque::new(),
            mentioned: Vec::new(),
            fragments: 0,
            title: String::new(),
            tail: String::new(),
            error: None,
        }
    }

    pub(crate) fn read(&mut self, out: &mut dyn Read, l: &mut dyn Listener) {
        let mut r = BufReader::new(out);
        // gallery-dl redraws its progress with "\r", so the output is split on "\r" as well as "\n"
        loop {
            match read_segment(&mut r) {
                Ok(Some(line)) => {
                    if !jre::is_blank(&line) {
                        self.take(&line, l);
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    self.error = Some(e); // ignored when the run was stopped: killing the tool may end the read so
                    break;
                }
            }
        }
    }

    fn take(&mut self, line: &str, l: &mut dyn Listener) {
        if self.gallery && self.gallery_dl(line, l) {
            return;
        }
        if self.announcement(line, l) || self.yt_dlp_progress(line, l) {
            return;
        }
        self.progress.on_line(line);
        self.notes(line, l);
        self.remember(line);
        l.line(line);
        self.saved(line);
        self.tail = line.to_string();
    }

    /// gallery-dl's own lines: progress (true: nothing else to read in it), a file starting, a file saved.
    fn gallery_dl(&mut self, line: &str, l: &mut dyn Listener) -> bool {
        if let Some(u) = progress::gallery_dl(line) {
            report(&u, l);
            return true;
        }
        let trimmed = jre::strip(line);
        if line.starts_with("  ") && fetch::is_absolute_path(trimmed) {
            // file about to be written
            self.announce(trimmed, l);
            self.title = Path::new(trimmed)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| trimmed.to_string());
            l.title(&self.title);
        }
        if let Some(saved) = trimmed.strip_prefix("✔ ").or_else(|| trimmed.strip_prefix("* ")) {
            self.add_if_there(saved);
        }
        false
    }

    /// The lines the command line asked yt-dlp to print: the title, and what the Generic extractor found.
    fn announcement(&mut self, line: &str, l: &mut dyn Listener) -> bool {
        if let Some(t) = line.strip_prefix(fetch::TITLE_PREFIX) {
            self.title = jre::strip(t).to_string();
            l.title(&self.title);
            return true;
        }
        if let Some(d) = line.strip_prefix(fetch::PUBLISHED_PREFIX) {
            if let Some(date) = fetch::upload_date(Some(d)) {
                l.published(&date);
            }
            return true;
        }
        if let Some(a) = line.strip_prefix(fetch::AUTHOR_PREFIX) {
            if let Some(author) = fetch::author(Some(a)) {
                l.author(&author);
            }
            return true;
        }
        if line.starts_with(fetch::FOUND_PREFIX) {
            self.remember(line);
            l.line(line);
            return true;
        }
        false
    }

    fn yt_dlp_progress(&mut self, line: &str, l: &mut dyn Listener) -> bool {
        match self.progress.yt_dlp(line) {
            Some(u) => {
                report(&u, l);
                true
            }
            None => false,
        }
    }

    /// What a line tells about the files on disk: fragments, files touched, the next destination.
    fn notes(&mut self, line: &str, l: &mut dyn Listener) {
        if let Some(n) = TOTAL_FRAGMENTS.captures(line).and_then(|c| c[1].parse::<u32>().ok()) {
            self.fragments = self.fragments.max(n);
        }
        if let Some(c) = MENTIONED_FILE.captures(line) {
            if let Some(f) = c.get(1).or_else(|| c.get(2)) {
                self.mentioned.push(f.as_str().to_string());
            }
        }
        if let Some(d) = line.strip_prefix(DESTINATION) {
            self.announce(jre::trim(d), l);
        }
    }

    /// A finished file: yt-dlp prints its path alone on a line; gallery-dl marks the ones it already has with "# ".
    fn saved(&mut self, line: &str) {
        self.add_if_there(line);
        if self.gallery {
            if let Some(p) = line.strip_prefix("# ") {
                self.add_if_there(p);
            }
        }
    }

    fn add_if_there(&mut self, path: &str) {
        if fetch::is_absolute_path(path) && Path::new(path).exists() {
            self.files.push(path.to_string());
        }
    }

    /// Every file the run wrote or touched (announced, already there, being fixed): for sizes only.
    pub(crate) fn worked_on(&self) -> Vec<String> {
        self.destinations.iter().chain(self.mentioned.iter()).cloned().collect()
    }

    fn announce(&mut self, path: &str, l: &mut dyn Listener) {
        self.destinations.push(path.to_string());
        l.destination(path);
    }

    fn remember(&mut self, line: &str) {
        if self.all.len() >= MAX_LINES {
            self.all.pop_front();
        }
        self.all.push_back(line.to_string());
    }
}

fn report(u: &Update, l: &mut dyn Listener) {
    l.progress(u.fraction, &u.speed, &u.eta);
}

/// Next piece of output ending in "\n" or "\r"; None at end of stream. (UTF-8 never has these bytes inside a
/// character, so splitting the bytes first and decoding each piece is the same as decoding first.)
pub(crate) fn read_segment(r: &mut dyn BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let buf = match r.fill_buf() {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if buf.is_empty() {
            return Ok((!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned()));
        }
        match buf.iter().position(|&b| b == b'\n' || b == b'\r') {
            Some(i) => {
                bytes.extend_from_slice(&buf[..i]);
                r.consume(i + 1);
                return Ok(Some(String::from_utf8_lossy(&bytes).into_owned()));
            }
            None => {
                let n = buf.len();
                bytes.extend_from_slice(buf);
                r.consume(n);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments() {
        let mut r = io::Cursor::new(" 10%\r 20%\nlast".as_bytes());
        let got: Vec<Option<String>> = (0..3).map(|_| read_segment(&mut r).unwrap()).collect();
        assert_eq!(got, vec![Some(" 10%".into()), Some(" 20%".into()), Some("last".into())]);
        assert_eq!(read_segment(&mut r).unwrap(), None);
    }
}
