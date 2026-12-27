//! FetchTest.java: the command lines (name tag) and runs of fake tools (shell scripts in a temp folder).

use std::path::Path;

use crate::fetch::{self, FetchResult, Listener, Outcome, Request};
use crate::leftovers;
use crate::media;
use crate::progress;
use crate::test_support::TempDir;
use crate::{Cancel, Link, Quality, Site, Tools};

type OnLine = Box<dyn FnMut(&str) + Send>;

/// Records what Fetch reports.
#[derive(Default)]
struct Recorder {
    progress: Vec<String>,
    lines: Vec<String>,
    destinations: Vec<String>,
    logs: Vec<String>,
    title: String,
    published: Vec<String>,
    authors: Vec<String>,
    /// Called with every line (the cancel test watches for READY).
    on_line: Option<OnLine>,
}

impl Listener for Recorder {
    fn progress(&mut self, fraction: f64, speed: &str, eta: &str) {
        self.progress.push(format!("{}|{speed}|{eta}", progress::percent(fraction)));
    }

    fn title(&mut self, title: &str) {
        self.title = title.to_string();
    }

    fn published(&mut self, yyyymmdd: &str) {
        self.published.push(yyyymmdd.to_string());
    }

    fn author(&mut self, name: &str) {
        self.authors.push(name.to_string());
    }

    fn line(&mut self, raw: &str) {
        self.lines.push(raw.to_string());
        if let Some(f) = &mut self.on_line {
            f(raw);
        }
    }

    fn destination(&mut self, path: &str) {
        self.destinations.push(path.to_string());
    }

    fn log(&mut self, message: &str) {
        self.logs.push(message.to_string());
    }
}

fn yt() -> Link {
    Link::new(Site::YOUTUBE, "yt:dQw4w9WgXcQ".into(), "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into())
}

fn pixiv() -> Link {
    Link::new(Site::PIXIV, "px:1".into(), "https://www.pixiv.net/artworks/1".into())
}

fn req(link: Link, dir: &Path) -> Request {
    Request::new(link, dir.to_path_buf(), None, None, None, Quality::BEST, 1)
}

/// Tools given as plain values, with their own environment (Java's tests: an anonymous `Tools`).
struct ToolPaths {
    yt_dlp: Option<String>,
    gallery_dl: Option<String>,
    ffmpeg: Option<String>,
    environment: Vec<(String, String)>,
}

impl Tools for ToolPaths {
    fn yt_dlp(&self) -> Option<String> {
        self.yt_dlp.clone()
    }

    fn gallery_dl(&self) -> Option<String> {
        self.gallery_dl.clone()
    }

    fn ffmpeg(&self) -> Option<String> {
        self.ffmpeg.clone()
    }

    fn environment(&self) -> Vec<(String, String)> {
        self.environment.clone()
    }
}

fn tools(yt_dlp: Option<&str>, gallery_dl: Option<&str>, ffmpeg: Option<&str>, env: &[(&str, &str)]) -> ToolPaths {
    ToolPaths {
        yt_dlp: yt_dlp.map(String::from),
        gallery_dl: gallery_dl.map(String::from),
        ffmpeg: ffmpeg.map(String::from),
        environment: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
    }
}

fn after<'a>(cmd: &'a [String], option: &str) -> Option<&'a str> {
    let i = cmd.iter().position(|c| c == option)?;
    cmd.get(i + 1).map(String::as_str)
}

fn run(r: &Request, t: &dyn Tools, rec: &mut Recorder) -> FetchResult {
    fetch::run(r, t, rec, &Cancel::new())
}

#[test]
fn commands() {
    let tmp = TempDir::new("instatray-fetch-test");
    let dir = tmp.path();
    let t = tools(Some("/bin/yt-dlp"), Some("/bin/gallery-dl"), Some("/bin/ffmpeg"), &[]);
    let plain = fetch::command(&req(yt(), dir), &t, None);
    assert_eq!(plain[0], "/bin/yt-dlp");
    assert_eq!(after(&plain, "-o"), Some(format!("{}/{}", dir.display(), Site::YOUTUBE.template().unwrap()).as_str()));
    assert_eq!(plain[plain.len() - 1], yt().url);
    assert_eq!(plain[plain.len() - 2], "--");
    assert_eq!(after(&plain, "--ffmpeg-location"), Some("/bin/ffmpeg"));
    assert!(!plain.contains(&"--cookies".to_string()), "{plain:?}");
    // a file left by a run that died in its fixup (disk full) gets fixed when the link is retried
    assert_eq!(after(&plain, "--fixup"), Some("force"));
    assert_eq!(after(&plain, "-f"), Some("bv*+ba/b"));
    let capped = fetch::command(&Request { quality: Quality::P720, ..req(yt(), dir) }, &t, None);
    assert_eq!(after(&capped, "-f"), Some("bv*[height<=720]+ba/b[height<=720]/bv*+ba/b"));
    assert_eq!(Quality::parse(""), Quality::BEST, "qualityNullIsBest");
    assert_eq!(Quality::parse("P1080"), Quality::P1080);
    assert!(!plain.contains(&"--concurrent-fragments".to_string()), "oneFragmentByDefault");
    let fast = fetch::command(&Request { fragments: fetch::FAST_FRAGMENTS, ..req(yt(), dir) }, &t, None);
    assert_eq!(after(&fast, "--concurrent-fragments"), Some(fetch::FAST_FRAGMENTS.to_string().as_str()));
    let gallery8 = fetch::command(&Request { fragments: 8, ..req(pixiv(), dir) }, &t, None);
    assert!(!gallery8.contains(&"--concurrent-fragments".to_string()), "gallery-dl has no such option");
    assert_eq!(Quality::parse("8K"), Quality::BEST);
    assert_eq!(Request::new(yt(), dir.to_path_buf(), None, None, None, Quality::BEST, 0).fragments, 1);

    let tagged =
        fetch::command(&Request { name_tag: Some("chat 5%".into()), ..req(yt(), dir) }, &t, Some(Path::new("/c.txt")));
    assert_eq!(
        after(&tagged, "-o"),
        Some(format!("{}/%(title).80B_[%(id)s] [chat 5%%].%(ext)s", dir.display()).as_str())
    );
    assert_eq!(after(&tagged, "--cookies"), Some("/c.txt"));

    let gallery = fetch::command(&Request { name_tag: Some("a/b{c}".into()), ..req(pixiv(), dir) }, &t, None);
    assert_eq!(gallery[0], "/bin/gallery-dl");
    assert_eq!(after(&gallery, "-D"), Some(dir.to_string_lossy().as_ref()));
    assert_eq!(after(&gallery, "-f"), Some("{category}_{id}{num:?_//} [a_b{{c}}].{extension}"));
    assert_eq!(after(&fetch::command(&req(pixiv(), dir), &t, None), "-f"), Some(fetch::GALLERY_DL_FILENAME));
    assert!(!gallery.contains(&"--ffmpeg-location".to_string()), "{gallery:?}");
    assert_eq!(gallery[gallery.len() - 2], "--");
    // A link can never pass for an option, whatever it says (an app may hand over text it didn't write).
    let sneaky =
        fetch::command(&req(Link::new(Site::OTHER, "other:x".into(), "--exec=rm -rf ~".into()), dir), &t, None);
    assert_eq!(sneaky[sneaky.len() - 2], "--");

    let embed =
        fetch::command(&req(Link::new(Site::EMBED, "embed:e.com:1".into(), "https://e.com/v".into()), dir), &t, None);
    assert_eq!(after(&embed, "--playlist-items"), Some(format!("1:{}", fetch::CATCH_ALL_MAX_ITEMS).as_str()));
    assert!(embed.iter().any(|a| a.starts_with("before_dl:FOUND %(extractor_key)s · %(format_id)s · %(protocol)s")));
    let template = after(&plain, "--progress-template").unwrap();
    assert_eq!(
        template,
        "download:PROG %(progress.downloaded_bytes)s %(progress.total_bytes,progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s"
    );
}

/// A failure with the disk (nearly) full is `DISK_FULL` even when the tool doesn't say so.
#[test]
fn low_space() {
    let gb: i64 = 1024 * 1024 * 1024;
    assert!(leftovers::low_on_space(100 * 1024 * 1024, 0), "lowSpaceTiny");
    assert!(leftovers::low_on_space(2 * gb, 4 * gb), "a 4 GB file needs 4 GB to be fixed");
    assert!(!leftovers::low_on_space(10 * gb, 4 * gb), "enoughSpace");
    assert!(!leftovers::low_on_space(-1, 4 * gb), "unknownSpace");
    let tmp = TempDir::new("instatray-space");
    assert!(leftovers::usable_space(tmp.path()).is_some_and(|s| s > 0));
    assert_eq!(leftovers::usable_space(&tmp.path().join("nope")), None);
}

/// What a cleanup may delete: only what the tools leave while working.
#[test]
fn leftovers() {
    for yes in
        ["a [x].mp4.part", "a.mp4.ytdl", "a.mp4.part-Frag12", "a.mp4.part-Frag3.part", "a.temp.mp4", "a.mp4.part.ytdl"]
    {
        assert!(fetch::is_leftover(yes), "leftover {yes}");
    }
    for no in ["a.mp4", "a.f137.mp4", "party.mp4", "a.part.mp4", "temp.mp4", "a.ytdl.mp4"] {
        assert!(!fetch::is_leftover(no), "notLeftover {no}");
    }
    assert!(fetch::is_cookie_copy("instatray-cookies-9575153311296723921.txt"));
    assert!(!fetch::is_cookie_copy("instatray-cookies-test123") && !fetch::is_cookie_copy("x.com_cookies.txt"));
}

#[test]
fn published_dates() {
    assert_eq!(fetch::upload_date(Some(" 20261220\n")).as_deref(), Some("20261220"));
    for no in [
        Some("NA"),
        Some(""),
        Some("2026122"),
        Some("20261320"),
        Some("20261232"),
        Some("18991231"),
        Some("abc20261220"),
        None,
    ] {
        assert_eq!(fetch::upload_date(no), None, "notUploadDate {no:?}");
    }
    assert_eq!(fetch::author(Some(" horse dentist\n")).as_deref(), Some("horse dentist"));
    for no in [Some("NA"), Some(""), Some("  "), None] {
        assert_eq!(fetch::author(no), None, "noAuthor {no:?}");
    }
    let l = Link::new(Site::YOUTUBE, "yt:abc".into(), "https://youtu.be/abc".into());
    let details =
        fetch::details_command(&req(l.clone(), Path::new("/tmp")), &tools(Some("yt-dlp"), None, None, &[]), None);
    assert!(
        details.contains(&"--skip-download".to_string())
            && !details.contains(&"--no-simulate".to_string())
            && details.contains(&format!("%(upload_date)s\t{}", fetch::AUTHOR_FIELDS))
            && details[details.len() - 1] == l.url,
        "{details:?}"
    );
}

#[test]
fn query_commands() {
    assert_eq!(media::last_number("[youtube] x: Downloading\n1080\n720\n"), 720);
    assert_eq!(media::last_number("NA\nERROR: nope\n"), 0);
    let tmp = TempDir::new("instatray-fetch-queries");
    let fake = tools(Some("/bin/yt-dlp"), None, None, &[]);
    let cmd = fetch::planned_height_command(&Request { quality: Quality::P480, ..req(yt(), tmp.path()) }, &fake, None);
    assert_eq!(after(&cmd, "-f"), Some(Quality::P480.yt_dlp_format().as_str()));
    assert_eq!(after(&cmd, "--print"), Some("%(height)s"));
    assert!(!cmd.contains(&"--no-simulate".to_string()), "{cmd:?}");
    assert_eq!(cmd[cmd.len() - 2], "--");
    assert_eq!(fetch::planned_height(&req(pixiv(), tmp.path()), &fake, &Cancel::new()), Ok(0), "plannedGallery");
    assert_eq!(fetch::video_height(&tmp.path().join("v.mp4"), None, &Cancel::new()), Ok(0), "videoHeightNoFfmpeg");
    assert_eq!(fetch::ffprobe_for(Path::new("/opt/x/ffmpeg")), Path::new("/opt/x/ffprobe"));
    assert_eq!(fetch::ffprobe_for(Path::new("ffmpeg.exe")), Path::new("ffprobe.exe"));
}

#[test]
fn missing_tool() {
    let tmp = TempDir::new("instatray-fetch-missing");
    let missing = run(&req(yt(), tmp.path()), &tools(None, None, None, &[]), &mut Recorder::default());
    assert_eq!(
        missing,
        FetchResult::new(Outcome::FAILED_PERMANENT, format!("yt-dlp{}", fetch::NOT_INSTALLED), vec![], String::new())
    );
    let gallery =
        run(&req(pixiv(), tmp.path()), &tools(Some("/bin/yt-dlp"), None, None, &[]), &mut Recorder::default());
    assert_eq!(gallery.reason, "gallery-dl is not installed");
}

#[test]
fn cancelled_before_start() {
    let tmp = TempDir::new("instatray-fetch-pre");
    let cancel = Cancel::new();
    cancel.cancel();
    let r = fetch::run(
        &req(yt(), tmp.path()),
        &tools(Some("/bin/false"), None, None, &[]),
        &mut Recorder::default(),
        &cancel,
    );
    assert_eq!(r.outcome, Outcome::CANCELLED);
    assert!(!cancel.is_cancelled(), "the request is consumed");
}

#[test]
fn partials_deleted_by_exact_name() {
    let tmp = TempDir::new("instatray-partials");
    let d = tmp.path().join("v.mp4").to_string_lossy().to_string();
    for f in [format!("{d}.part"), format!("{d}.part-Frag2"), format!("{d}.part-Frag2.part"), format!("{d}.ytdl")] {
        std::fs::write(f, "x").unwrap();
    }
    let mut rec = Recorder::default();
    leftovers::delete_partials(std::slice::from_ref(&d), 2, &mut rec);
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    assert!(rec.logs.contains(&format!("Deleted partial {d}.part")), "{:?}", rec.logs);
    assert!(rec.logs.contains(&format!("Deleted 2 fragment files of {d}")), "{:?}", rec.logs);
}

#[cfg(unix)]
mod fake_tools {
    use super::*;
    use crate::processes;
    use crate::test_support::script;
    use std::sync::mpsc;
    use std::time::Duration;

    fn s(p: &Path) -> String {
        p.to_string_lossy().to_string()
    }

    #[test]
    fn done() {
        let tmp = TempDir::new("instatray-fetch-done");
        let out = tmp.path().join("done");
        let tool = script(
            tmp.path(),
            "yt-dlp-done",
            r#"f="$FAKE_OUT/clip [tag].mp4"
echo "TITLE Fake clip"
echo "PUBLISHED 20261220"
echo "AUTHOR  horse dentist "
echo "[download] Destination: $f"
echo "PROG 512 1024 2048 3"
printf video > "$f"
echo "$f"
"#,
        );
        let mut rec = Recorder::default();
        let res = run(
            &Request { name_tag: Some("tag".into()), ..req(yt(), &out) },
            &tools(Some(&s(&tool)), None, None, &[("FAKE_OUT", &s(&out))]),
            &mut rec,
        );
        let file = s(&out.join("clip [tag].mp4"));
        assert_eq!(res.outcome, Outcome::DONE, "{res:?} {:?}", rec.lines);
        assert_eq!(res.files, vec![file.clone()]);
        assert_eq!(res.title, "Fake clip");
        assert_eq!(rec.progress, vec!["50|2 KB/s|0:03"]);
        assert_eq!(rec.destinations, vec![file.clone()]);
        assert_eq!(rec.published, vec!["20261220"]);
        assert_eq!(rec.authors, vec!["horse dentist"]);
        assert!(rec.lines.contains(&file) && !rec.lines.iter().any(|l| l.starts_with("PROG")), "{:?}", rec.lines);
    }

    #[test]
    fn gallery_done() {
        let tmp = TempDir::new("instatray-fetch-gallery");
        let out = tmp.path().join("gallery");
        std::fs::create_dir_all(&out).unwrap();
        let tool = script(
            tmp.path(),
            "gallery-dl-done",
            r#"f="$FAKE_OUT/pixiv_1.mp4"
echo "  $f"
printf ' 45%%  1.20MB 300.00kB/s\r'
printf video > "$f"
echo "✔ $f"
"#,
        );
        let mut rec = Recorder::default();
        let res = run(&req(pixiv(), &out), &tools(None, Some(&s(&tool)), None, &[("FAKE_OUT", &s(&out))]), &mut rec);
        assert_eq!(res.outcome, Outcome::DONE, "{res:?}");
        assert_eq!(res.files, vec![s(&out.join("pixiv_1.mp4"))]);
        assert_eq!(rec.title, "pixiv_1.mp4");
        assert_eq!(rec.progress, vec!["45|300.00 KB/s|"]);
    }

    fn failing(tmp: &TempDir) -> String {
        s(&script(tmp.path(), "yt-dlp-fail", "echo \"$FAKE_MSG\"\nexit 1\n"))
    }

    fn fail_with(link: Link, dir: &Path, tool: &str, msg: &str) -> FetchResult {
        run(&req(link, dir), &tools(Some(tool), None, None, &[("FAKE_MSG", msg)]), &mut Recorder::default())
    }

    #[test]
    fn failures() {
        let tmp = TempDir::new("instatray-fetch-failures");
        let dir = tmp.path();
        let tool = failing(&tmp);
        let not_found = fail_with(yt(), dir, &tool, "ERROR: [youtube] x: HTTP Error 404: Not Found");
        assert_eq!(not_found.outcome, Outcome::FAILED_PERMANENT);
        assert_eq!(not_found.reason, fetch::NOT_FOUND);
        let transient = fail_with(yt(), dir, &tool, "ERROR: HTTP Error 503: Service Unavailable");
        assert_eq!(
            transient,
            FetchResult::new(Outcome::FAILED, "HTTP Error 503: Service Unavailable".into(), vec![], String::new())
        );
        // A post of photos only (an Instagram carousel): each item fails on its own and the last line is the
        // playlist's end, so the last line alone read as a failure worth retrying, tried again for days.
        let carousel =
            Link::new(Site::INSTAGRAM, "ig:DWFGzEJjko4".into(), "https://www.instagram.com/p/DWFGzEJjko4/".into());
        let photos = fail_with(
            carousel,
            dir,
            &tool,
            "[download] Downloading item 1 of 2
ERROR: [Instagram] DWE5R9ljl9R: No video formats found!; please report this issue on  https://github.com/yt-dlp/yt-dlp/issues?q=
[download] Downloading item 2 of 2
ERROR: [Instagram] DWE5R9lDrj5: No video formats found!; please report this issue on  https://github.com/yt-dlp/yt-dlp/issues?q=
[download] Finished downloading playlist: Post by superherodex",
        );
        assert_eq!(photos.outcome, Outcome::FAILED_PERMANENT);
        assert_eq!(photos.reason, fetch::NO_VIDEO_IN_POST);
        // yt-dlp from pip without its solver scripts: YouTube offers only storyboards; retrying never helps
        let solver = fail_with(
            yt(),
            dir,
            &tool,
            "WARNING: [youtube] x: n challenge solving failed: Some formats may be missing.
WARNING: Only images are available for download. use --list-formats to see them
ERROR: [youtube] x: Requested format is not available. Use --list-formats for a list of available formats",
        );
        assert_eq!(solver, FetchResult::new(Outcome::FAILED_PERMANENT, fetch::JS_SOLVER.into(), vec![], String::new()));
        // A full disk while yt-dlp saves its cookie jar: the path names "cookies", which read as "sign in again".
        let disk_full = fail_with(
            yt(),
            dir,
            &tool,
            "ERROR: Postprocessing: Conversion failed!
    self.cookiejar.save()
OSError: [Errno 28] No space left on device: '/tmp/cookies-session.txt'",
        );
        assert_eq!(disk_full.outcome, Outcome::FAILED_PERMANENT);
        assert_eq!(disk_full.reason, fetch::DISK_FULL);
        // the tool can't start: FAILED with the system's words, said as a line too
        let mut rec = Recorder::default();
        let unstartable = run(&req(yt(), dir), &tools(Some(&s(&dir.join("nope"))), None, None, &[]), &mut rec);
        assert_eq!(unstartable.outcome, Outcome::FAILED);
        assert!(rec.lines.iter().any(|l| l.starts_with("ERROR ")), "{:?}", rec.lines);
    }

    /// X hides a sensitive post's video from guests: without cookies "no video" means "log in".
    #[test]
    fn x_guest() {
        let tmp = TempDir::new("instatray-fetch-x");
        let dir = tmp.path();
        let tool = failing(&tmp);
        let x = Link::new(Site::X, "x:1".into(), "https://x.com/a/status/1".into());
        let t = tools(
            Some(&tool),
            None,
            None,
            &[("FAKE_MSG", "ERROR: [twitter] 1: No video could be found in this tweet")],
        );
        assert_eq!(run(&req(x.clone(), dir), &t, &mut Recorder::default()).reason, fetch::LOGIN_NEEDED);
        let cookies = dir.join("x.com_cookies.txt");
        std::fs::write(&cookies, "# Netscape HTTP Cookie File\n.x.com\tTRUE\t/\tTRUE\t0\tauth_token\tabc\n").unwrap();
        let logged_in = Request { cookies: Some(cookies), ..req(x, dir) };
        assert_eq!(run(&logged_in, &t, &mut Recorder::default()).reason, fetch::NO_VIDEO);
    }

    /// The tool gets a filtered copy of the cookies, deleted when the run ends; the original is untouched.
    #[test]
    fn cookie_copy_deleted() {
        let tmp = TempDir::new("instatray-fetch-cookies");
        let dir = tmp.path();
        let tool = script(
            dir,
            "yt-dlp-cookies",
            r#"while [ "$1" != "--cookies" ]; do shift; done
echo "COPY $2"
cat "$2"
exit 1
"#,
        );
        let cookies = dir.join("cookies.txt");
        let original = "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tSID\tyt\n.vimeo.com\tTRUE\t/\tTRUE\t0\tv\tvi\n";
        std::fs::write(&cookies, original).unwrap();
        let mut rec = Recorder::default();
        run(
            &Request { cookies: Some(cookies.clone()), ..req(yt(), dir) },
            &tools(Some(&s(&tool)), None, None, &[]),
            &mut rec,
        );
        let copy = rec.lines.iter().find_map(|l| l.strip_prefix("COPY ")).expect("the copy's path").to_string();
        assert!(fetch::is_cookie_copy(Path::new(&copy).file_name().unwrap().to_str().unwrap()), "{copy}");
        assert!(!Path::new(&copy).exists(), "the copy is deleted");
        assert!(rec.lines.iter().any(|l| l.starts_with(".youtube.com")), "{:?}", rec.lines);
        assert!(!rec.lines.iter().any(|l| l.starts_with(".vimeo.com")), "only the site's cookies");
        assert_eq!(std::fs::read_to_string(&cookies).unwrap(), original);
    }

    /// Cancelling while the tool runs kills it (and its child) and deletes the partial file and its fragments.
    #[test]
    fn cancel() {
        let tmp = TempDir::new("instatray-fetch-cancel");
        let out = tmp.path().join("cancel");
        std::fs::create_dir_all(&out).unwrap();
        let tool = script(
            tmp.path(),
            "yt-dlp-sleep",
            r#"f="$FAKE_OUT/long.mp4"
echo "[hlsnative] Total fragments: 3"
echo "[download] Destination: $f"
printf x > "$f.part"
printf x > "$f.part-Frag1"
printf x > "$f.part-Frag3.part"
sleep 1000 &
echo "CHILD $!"
echo "PID $$"
echo READY
wait
"#,
        );
        let (tx, rx) = mpsc::channel::<String>();
        let cancel = Cancel::new();
        let caller = {
            let cancel = cancel.clone();
            let t = tools(Some(&s(&tool)), None, None, &[("FAKE_OUT", &s(&out))]);
            let r = req(yt(), &out);
            std::thread::spawn(move || {
                let mut rec = Recorder {
                    on_line: Some(Box::new(move |l: &str| {
                        let _ = tx.send(l.to_string());
                    })),
                    ..Recorder::default()
                };
                let res = fetch::run(&r, &t, &mut rec, &cancel);
                (res, cancel.is_cancelled())
            })
        };
        let mut pids = Vec::new();
        for line in &rx {
            if let Some(p) = line.strip_prefix("CHILD ").or_else(|| line.strip_prefix("PID ")) {
                pids.push(p.parse::<i32>().unwrap());
            }
            if line == "READY" {
                break;
            }
        }
        assert!(out.join("long.mp4.part").exists(), "partialWritten");
        cancel.cancel();
        let (res, still_cancelled) = caller.join().unwrap();
        assert_eq!(res.outcome, Outcome::CANCELLED);
        assert_eq!(res.reason, fetch::CANCELLED);
        assert!(!still_cancelled, "the request is consumed");
        assert!(!out.join("long.mp4.part").exists(), "partialDeleted");
        // concurrent fragments: left behind, the next run (maybe at another quality) reused them
        assert!(!out.join("long.mp4.part-Frag1").exists() && !out.join("long.mp4.part-Frag3.part").exists());
        assert_eq!(pids.len(), 2, "bothPidsSeen");
        assert!(pids.iter().all(|&p| !processes::is_alive(p)), "toolAndChildKilled {pids:?}");
    }

    /// A zero time limit stops a tool that would never end by itself.
    #[test]
    fn timeout() {
        let tmp = TempDir::new("instatray-fetch-timeout");
        let tool = script(tmp.path(), "yt-dlp-forever", "exec sleep 1000\n");
        let r = Request { limit: Some(Duration::ZERO), ..req(yt(), tmp.path()) };
        let res = run(&r, &tools(Some(&s(&tool)), None, None, &[]), &mut Recorder::default());
        assert_eq!(res.outcome, Outcome::FAILED);
        assert_eq!(res.reason, fetch::TIMED_OUT);
    }

    /// plannedHeight / details / videoHeight: what yt-dlp would download, and what a file is.
    #[test]
    fn queries() {
        let tmp = TempDir::new("instatray-fetch-q");
        let dir = tmp.path();
        let yt_tool = script(dir, "yt-dlp-height", "echo 'WARNING: x'\necho 480\n");
        let t = tools(Some(&s(&yt_tool)), None, None, &[]);
        assert_eq!(
            fetch::planned_height(&Request { quality: Quality::P480, ..req(yt(), dir) }, &t, &Cancel::new()),
            Ok(480)
        );
        let details = |body: &str, name: &str| {
            let t = script(dir, name, body);
            fetch::details(&req(yt(), dir), &tools(Some(&s(&t)), None, None, &[]), &Cancel::new()).unwrap()
        };
        let both = fetch::Details { published: Some("20261220".into()), author: Some("horse dentist".into()) };
        assert_eq!(
            details("echo 'WARNING: x\ty'\nprintf '20261220\\thorse dentist\\n'\n", "yt-dlp-details"),
            Some(both)
        );
        let none = fetch::Details { published: None, author: None };
        assert_eq!(details("printf 'NA\\tNA\\n'\n", "yt-dlp-details-na"), Some(none));
        assert_eq!(details("echo 'ERROR: gone'\nexit 1\n", "yt-dlp-details-err"), None);
        assert_eq!(fetch::details(&req(pixiv(), dir), &t, &Cancel::new()), Ok(None));
        // a question past its limit is unknown, not an error
        let slow = script(dir, "yt-dlp-slow", "exec sleep 1000\n");
        let quick = Request { limit: Some(Duration::from_millis(100)), ..req(yt(), dir) };
        assert_eq!(fetch::planned_height(&quick, &tools(Some(&s(&slow)), None, None, &[]), &Cancel::new()), Ok(0));
        let cancelled = Cancel::new();
        cancelled.cancel();
        assert_eq!(
            fetch::planned_height(&req(yt(), dir), &tools(Some(&s(&slow)), None, None, &[]), &cancelled),
            Err(crate::Cancelled)
        );
        // ffprobe is looked up next to ffmpeg
        let ffmpeg = script(dir, "ffmpeg", "exit 0\n");
        script(dir, "ffprobe", "echo 1080\n");
        let video = dir.join("v.mp4");
        std::fs::write(&video, "x").unwrap();
        let c = Cancel::new();
        assert_eq!(fetch::video_height(&video, Some(&s(&ffmpeg)), &c), Ok(1080));
        assert_eq!(fetch::video_height(&dir.join("gone.mp4"), Some(&s(&ffmpeg)), &c), Ok(0));
        assert_eq!(fetch::video_height(&video, None, &c), Ok(0));
        script(dir, "ffprobe", "exec sleep 1000\n");
        assert_eq!(fetch::video_height(&video, Some(&s(&ffmpeg)), &cancelled), Err(crate::Cancelled));
    }

    /// gallery-dl's gifs and webm become mp4 (the original goes); a failing ffmpeg says why.
    #[test]
    fn playable_mp4() {
        let tmp = TempDir::new("instatray-fetch-mp4");
        let dir = tmp.path();
        let ok = script(dir, "ffmpeg-ok", "for a; do last=$a; done\nprintf mp4 > \"$last\"\n");
        let gif = dir.join("a.gif");
        std::fs::write(&gif, "gif").unwrap();
        let out = fetch::to_playable_mp4(&gif, Some(&s(&ok)), &Cancel::new()).unwrap();
        assert_eq!(out, dir.join("a.mp4"));
        assert!(out.exists() && !gif.exists());
        assert_eq!(fetch::to_playable_mp4(&out, Some(&s(&ok)), &Cancel::new()).unwrap(), out, "already mp4");
        let bad = script(dir, "ffmpeg-bad", "echo 'Invalid data found' >&2\nexit 1\n");
        let webm = dir.join("b.webm");
        std::fs::write(&webm, "w").unwrap();
        let err = fetch::to_playable_mp4(&webm, Some(&s(&bad)), &Cancel::new()).unwrap_err();
        assert_eq!(err.to_string(), "Invalid data found");
        assert_eq!(fetch::to_playable_mp4(&webm, None, &Cancel::new()).unwrap(), webm);
    }

    /// A cancel while ffmpeg converts kills it and deletes its half-written output; the original stays.
    #[test]
    fn playable_mp4_cancelled() {
        let tmp = TempDir::new("instatray-fetch-mp4-cancel");
        let dir = tmp.path();
        let slow = script(dir, "ffmpeg-slow", "for a; do last=$a; done\nprintf half > \"$last\"\nexec sleep 1000\n");
        let gif = dir.join("a.gif");
        std::fs::write(&gif, "gif").unwrap();
        let cancel = Cancel::new();
        let out = dir.join("a.mp4");
        let err = std::thread::scope(|sc| {
            sc.spawn(|| {
                while !out.exists() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                cancel.cancel();
            });
            fetch::to_playable_mp4(&gif, Some(&s(&slow)), &cancel).unwrap_err()
        });
        assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
        assert!(!out.exists() && gif.exists());
    }
}
