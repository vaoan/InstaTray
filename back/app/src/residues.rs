//! Which files "Limpiar residuos" may delete, and deleting them. Pure: the folders, the running download and the
//! time come in a Context, so the tests check it on a fake tree. The rule is narrow on purpose (user: "que borra lo
//! que debe y nada extra"): only regular files, never through a symbolic link, never a folder; in the videos folder
//! and the app's own per-site subfolders only the names the tools leave while working (`fetch::is_leftover`), and not
//! at all when the videos folder is a general one; in the temporary folder only the app's cookie copies; in the
//! hidden "Ver" folder its links; while a download runs none of its files, no leftover written in the last
//! `RECENT_MS`, no cookie copy newer than its start.

use crate::platform;
use instatray_engine::fetch;
use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

/// A leftover this recent may belong to a download that is starting: it stays while one runs.
const RECENT_MS: i64 = 10 * 60_000;

/// The download in progress as cleaning up needs it: whether one runs, since when, and the files it writes.
#[derive(Default)]
pub struct Running {
    pub active: bool,
    pub started_at: i64,
    pub destinations: Vec<String>,
}

/// Where the download in progress stands (the queue says).
pub trait RunningDownload: Send + Sync {
    fn running(&self) -> Running;
}

pub struct Context {
    videos_dir: PathBuf,
    home: PathBuf,
    site_folders: HashSet<String>,
    tmp_dir: PathBuf,
    play_dir: PathBuf,
    running: Running,
    now: i64,
}

/// Absolute and without "." / ".." (Java's `toAbsolutePath().normalize()`: no symbolic links resolved).
fn normalize(p: &Path) -> PathBuf {
    let abs = if p.is_absolute() { p.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(p) };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

impl Context {
    pub fn new(
        videos_dir: &Path,
        home: &Path,
        site_folders: HashSet<String>,
        tmp_dir: &Path,
        play_dir: &Path,
        mut running: Running,
        now: i64,
    ) -> Context {
        // written like the paths they are compared with: on Windows a tool may announce "C:/Videos\a.mp4", and
        // with another separator the running download's own partial files counted as leftovers
        for d in &mut running.destinations {
            *d = normalize(Path::new(d.as_str())).to_string_lossy().into_owned();
        }
        Context {
            videos_dir: normalize(videos_dir),
            home: normalize(home),
            site_folders,
            tmp_dir: normalize(tmp_dir),
            play_dir: normalize(play_dir),
            running,
            now,
        }
    }

    /// The videos folder may be searched: not a general folder other apps write into too.
    fn videos_dir_searchable(&self) -> bool {
        let v = &self.videos_dir;
        if v.parent().is_none() || *v == self.home || self.home.starts_with(v) {
            return false;
        }
        !platform::SHARED_HOME_FOLDERS.iter().any(|g| *v == self.home.join(g))
    }
}

/// Found files, the space deleting them frees, and whether the videos folder was left out or unreadable.
pub struct Found {
    pub files: Vec<PathBuf>,
    pub bytes: u64,
    pub videos_skipped: bool,
}

fn is_dir_no_follow(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

pub fn find(c: &Context) -> Found {
    let mut found = Vec::new();
    let mut skipped = !c.videos_dir_searchable();
    if !skipped {
        let mut dirs = vec![c.videos_dir.clone()];
        let mut sites: Vec<&String> = c.site_folders.iter().collect();
        sites.sort();
        dirs.extend(sites.into_iter().map(|s| c.videos_dir.join(s)));
        for dir in dirs {
            if is_dir_no_follow(&dir) && add_from(&dir, c, &mut found).is_err() {
                skipped = true; // macOS may refuse to list ~/Documents to this app
            }
        }
    }
    for dir in [&c.tmp_dir, &c.play_dir] {
        if is_dir_no_follow(dir) {
            let _ = add_from(dir, c, &mut found); // nothing found there
        }
    }
    let bytes = found.iter().map(|p| freed_by(p)).sum();
    Found { files: found, bytes, videos_skipped: skipped }
}

fn add_from(dir: &Path, c: &Context, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = normalize(&e?.path());
        if is_residue(&p, c) {
            found.push(p);
        }
    }
    Ok(())
}

/// Whether this exact path is a leftover that may be deleted now.
fn is_residue(path: &Path, c: &Context) -> bool {
    let p = normalize(path);
    // no folders, no symbolic links
    if !std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let (Some(parent), Some(name)) = (p.parent(), p.file_name().map(|n| n.to_string_lossy().into_owned())) else {
        return false;
    };
    if parent == c.play_dir {
        return true; // "Ver" links: the hidden folder is the app's own
    }
    if parent == c.tmp_dir {
        return fetch::is_cookie_copy(&name) && (!c.running.active || modified(&p) < c.running.started_at);
    }
    if !c.videos_dir_searchable() || !fetch::is_leftover(&name) {
        return false;
    }
    let in_videos = parent == c.videos_dir
        || parent.parent() == Some(c.videos_dir.as_path())
            && parent.file_name().is_some_and(|f| c.site_folders.contains(f.to_string_lossy().as_ref()));
    if !in_videos {
        return false;
    }
    if !c.running.active {
        return true;
    }
    let s = p.to_string_lossy();
    if c.running.destinations.iter().any(|d| s.starts_with(d.as_str())) {
        return false;
    }
    c.now - modified(&p) > RECENT_MS
}

/// Deletes those still leftovers by now (a list from find; anything else is refused). Returns (count, bytes).
pub fn delete(files: &[PathBuf], c: &Context, log: &dyn Fn(&str)) -> (u64, u64) {
    let (mut n, mut freed) = (0, 0);
    for p in files {
        if !is_residue(p, c) {
            log(&format!("Not a leftover (kept) {}", p.display()));
            continue;
        }
        let size = freed_by(p);
        match std::fs::remove_file(p) {
            Ok(()) => {
                n += 1;
                freed += size;
                log(&format!("Deleted residue {}", p.display()));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log(&format!("ERROR deleting residue {}: {e}", p.display())),
        }
    }
    (n, freed)
}

/// Space deleting the file frees: its size, nothing for a hard link whose video is still elsewhere. Only macOS and
/// Linux say how many names a file has; on Windows every file counts its size (no "Ver" links are made there).
fn freed_by(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if platform::link_count(&m) > 1 {
        return 0;
    }
    m.len()
}

/// Unknown: treated as just written.
fn modified(p: &Path) -> i64 {
    std::fs::symlink_metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(i64::MAX, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tree(PathBuf);
    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tree(name: &str) -> Tree {
        Tree(normalize(&crate::testkit::temp_dir(&format!("residue-{name}"))))
    }

    fn touch(p: &Path) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"12345").unwrap();
    }

    fn ctx(root: &Path, running: bool, busy: Vec<String>, now: i64) -> Context {
        let home = root.join("home");
        Context::new(
            &home.join("Videos"),
            &home,
            ["YouTube".to_string()].into_iter().collect(),
            &root.join("tmp"),
            &home.join("Movies/.InstaTray-play"),
            Running { active: running, started_at: 0, destinations: busy },
            now,
        )
    }

    #[test]
    fn finds_only_leftovers_where_the_app_writes() {
        let t = tree("find");
        let home = t.0.join("home");
        let videos = home.join("Videos");
        touch(&videos.join("a.mp4.part"));
        touch(&videos.join("a.mp4"));
        touch(&videos.join("YouTube/b.mp4.ytdl"));
        touch(&videos.join("Other/c.mp4.part")); // not one of the app's subfolders
        touch(&videos.join("YouTube/deeper/d.mp4.part"));
        touch(&home.join("Movies/.InstaTray-play/x.mp4"));
        touch(&t.0.join("tmp/unrelated.txt"));
        let c = ctx(&t.0, false, vec![], crate::time::now_ms());
        let f = find(&c);
        let mut names: Vec<String> =
            f.files.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["a.mp4.part", "b.mp4.ytdl", "x.mp4"]);
        assert_eq!(f.bytes, 15);
        assert!(!f.videos_skipped);
        let (n, bytes) = delete(&f.files, &c, &|_| {});
        assert_eq!((n, bytes), (3, 15));
        assert!(videos.join("a.mp4").is_file());
    }

    #[test]
    fn general_folders_are_not_searched() {
        let t = tree("general");
        let home = t.0.join("home");
        for v in [home.clone(), home.join("Downloads"), home.join("Documents"), PathBuf::from("/")] {
            let c = Context::new(&v, &home, HashSet::new(), &t.0.join("tmp"), &t.0.join("play"), Running::default(), 0);
            assert!(!c.videos_dir_searchable(), "{}", v.display());
        }
        let c = ctx(&t.0, false, vec![], 0);
        assert!(c.videos_dir_searchable());
    }

    #[test]
    fn while_downloading_the_running_files_and_recent_ones_stay() {
        let t = tree("running");
        let videos = t.0.join("home/Videos");
        let busy = videos.join("now.mp4");
        touch(&videos.join("now.mp4.part"));
        touch(&videos.join("recent.mp4.part"));
        let now = crate::time::now_ms();
        let c = ctx(&t.0, true, vec![busy.to_string_lossy().into_owned()], now);
        assert!(!is_residue(&videos.join("now.mp4.part"), &c));
        assert!(!is_residue(&videos.join("recent.mp4.part"), &c));
        let later = ctx(&t.0, true, vec![busy.to_string_lossy().into_owned()], now + RECENT_MS + 60_000);
        assert!(is_residue(&videos.join("recent.mp4.part"), &later));
        assert!(!is_residue(&videos.join("now.mp4.part"), &later));
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_and_hard_links() {
        let t = tree("links");
        let videos = t.0.join("home/Videos");
        let outside = t.0.join("precious.mp4.part");
        touch(&outside);
        std::fs::create_dir_all(&videos).unwrap();
        std::os::unix::fs::symlink(&outside, videos.join("trap.mp4.part")).unwrap();
        let c = ctx(&t.0, false, vec![], 0);
        assert!(!is_residue(&videos.join("trap.mp4.part"), &c));
        let play = t.0.join("home/Movies/.InstaTray-play");
        std::fs::create_dir_all(&play).unwrap();
        std::fs::hard_link(&outside, play.join("p.mp4")).unwrap();
        assert_eq!(freed_by(&play.join("p.mp4")), 0);
    }
}
