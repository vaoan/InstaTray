//! The downloads window's thumbnails ("thumbnail", PROTOCOL.md): the picture of a row's video, the system's own
//! (macOS Quick Look, as Finder shows it; else, and on Windows, a frame ffmpeg picks), cut to the rows' size
//! (`replies::THUMB_W` × `THUMB_H`). Made in a child process, one at a time, only when the window asks (it asks only
//! while it shows), and kept as files in the state folder: the back holds none of them in memory, so with the window
//! closed nothing changes.

use crate::files;
use crate::platform;
use crate::proc;
use crate::replies::{THUMB_H, THUMB_W};
use crate::toolsetup::ffmpeg_reading;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Quick Look's picture: big enough to cut 2x rows from a tall video.
const QUICK_LOOK_PX: u32 = 256;
/// The longest a picture may take (Quick Look waits forever on a broken video).
const LIMIT: Duration = Duration::from_secs(10);
/// Pictures kept: the list keeps 200 rows; older ones go first.
const KEEP: usize = 400;

pub struct Thumbs {
    dir: PathBuf,
    /// Ask the system first (the tests use ffmpeg only).
    quick_look: bool,
    /// One picture at a time (and the cache folder with it).
    making: Mutex<()>,
}

impl Thumbs {
    /// Pictures kept in `dir` (made when the first one is).
    pub fn new(dir: PathBuf) -> Thumbs {
        Thumbs { dir, quick_look: true, making: Mutex::new(()) }
    }

    /// The picture of `video` as PNG, from the cache or made now (blocking: up to a few seconds); None when none can
    /// be made (remembered too, until the file changes).
    pub fn of(&self, video: &Path, ffmpeg: Option<&str>, env: &[(String, String)]) -> Option<Vec<u8>> {
        let meta = std::fs::metadata(video).ok().filter(std::fs::Metadata::is_file)?;
        let cached = self.dir.join(format!("{:016x}.png", cache_key(video, &meta)));
        let _one = self.making.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Ok(png) = std::fs::read(&cached) {
            return Some(png).filter(|p| !p.is_empty()); // empty: none could be made
        }
        let png = self.make(video, ffmpeg, env);
        if std::fs::create_dir_all(&self.dir).is_ok() {
            let _ = files::write_atomically(&cached, png.as_deref().unwrap_or_default());
            self.prune();
        }
        png
    }

    /// Quick Look's picture, else ffmpeg's, cut to the rows' size.
    fn make(&self, video: &Path, ffmpeg: Option<&str>, env: &[(String, String)]) -> Option<Vec<u8>> {
        let work = self.dir.join("making");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).ok()?;
        let quick_look = || {
            if !self.quick_look {
                return None;
            }
            let cmd = platform::quick_look_command(platform::WINDOWS, video, &work, QUICK_LOOK_PX)?;
            run(&cmd, &[], &work.join(format!("{}.png", crate::names::file_name(video))))
        };
        let frame = || run(&ffmpeg_command(ffmpeg?, video, &work.join("frame.png")), env, &work.join("frame.png"));
        let raw = quick_look().or_else(frame);
        let _ = std::fs::remove_dir_all(&work);
        instatray_icon::cover_png(&raw?, THUMB_W, THUMB_H)
    }

    /// The oldest pictures go when there are more than `KEEP`.
    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return };
        let mut pngs: Vec<(std::time::SystemTime, PathBuf)> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        if pngs.len() <= KEEP {
            return;
        }
        pngs.sort();
        for (_, p) in &pngs[..pngs.len() - KEEP] {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// The same file, unchanged, has the same picture: its path, size and time. FNV-1a, whose value never changes
/// (std's hasher may change between Rust versions, and every picture of the cache would be made again).
fn cache_key(video: &Path, meta: &std::fs::Metadata) -> u64 {
    let modified = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let nanos = modified.map_or(0, |d| d.as_nanos());
    let path = video.to_string_lossy();
    fnv1a(path.as_bytes().iter().chain(&[0]).chain(&meta.len().to_le_bytes()).chain(&nanos.to_le_bytes()))
}

/// The 64-bit FNV-1a hash of the bytes.
fn fnv1a<'a>(bytes: impl Iterator<Item = &'a u8>) -> u64 {
    bytes.fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// A frame ffmpeg finds representative (its `thumbnail` filter: among the first ones, not a black one).
fn ffmpeg_command(ffmpeg: &str, video: &Path, out: &Path) -> Vec<String> {
    let mut cmd = ffmpeg_reading(ffmpeg, video);
    cmd.extend(proc::strings(&["-vf", "thumbnail", "-frames:v", "1"]));
    cmd.push(out.to_string_lossy().into_owned());
    cmd
}

/// Runs the command (time-limited) and reads the picture it was to write.
fn run(cmd: &[String], env: &[(String, String)], out: &Path) -> Option<Vec<u8>> {
    proc::run_lines(cmd, env, Some(LIMIT), &mut |_| {}).ok()?;
    std::fs::read(out).ok().filter(|p| !p.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::temp_dir;

    fn thumbs(dir: &Path) -> Thumbs {
        Thumbs { dir: dir.join("thumbs"), quick_look: false, making: Mutex::new(()) }
    }

    #[test]
    fn commands() {
        let cmd = ffmpeg_command("/b/ffmpeg", Path::new("/v/a b.mp4"), Path::new("/t/frame.png"));
        assert_eq!(cmd[7..], proc::strings(&["/v/a b.mp4", "-vf", "thumbnail", "-frames:v", "1", "/t/frame.png"]));
    }

    #[test]
    fn the_cache_key_is_stable() {
        let dir = temp_dir("thumbs-key");
        let video = dir.join("v.mp4");
        std::fs::write(&video, "video").unwrap();
        let meta = std::fs::metadata(&video).unwrap();
        assert_eq!(cache_key(&video, &meta), cache_key(&video, &meta));
        assert_ne!(cache_key(&video, &meta), cache_key(&dir.join("w.mp4"), &meta));
        // FNV-1a's published test values: the same keys with any Rust
        assert_eq!(fnv1a(b"".iter()), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a".iter()), 0xaf63_dc4c_8601_ec8c);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn made_once_by_ffmpeg_then_kept() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("thumbs");
        let video = dir.join("v.mp4");
        std::fs::write(&video, "video").unwrap();
        // a fake ffmpeg that writes a 32×32 picture (a tile) where it was told and counts its runs
        let picture = dir.join("picture.png");
        std::fs::write(
            &picture,
            instatray_icon::render(32, instatray_icon::Palette::IDLE, instatray_icon::Mark::Bare, None),
        )
        .unwrap();
        let ffmpeg = dir.join("ffmpeg");
        let runs = dir.join("runs");
        std::fs::write(
            &ffmpeg,
            format!(
                "#!/bin/sh\necho x >> '{}'\nfor a; do last=\"$a\"; done\ncp '{}' \"$last\"\n",
                runs.display(),
                picture.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&ffmpeg, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = thumbs(&dir);
        let ffmpeg = ffmpeg.to_string_lossy().into_owned();
        let png = t.of(&video, Some(&ffmpeg), &[]).unwrap();
        let (w, h, _) = instatray_icon::decode_rgba(&png).unwrap();
        assert_eq!((w, h), (THUMB_W, THUMB_H));
        assert_eq!(t.of(&video, Some(&ffmpeg), &[]), Some(png.clone()));
        assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 1, "the second came from the cache");
        assert!(!dir.join("thumbs/making").exists());
        // the file changed: made again
        std::fs::write(&video, "another video").unwrap();
        assert!(t.of(&video, Some(&ffmpeg), &[]).is_some());
        assert_eq!(std::fs::read_to_string(&runs).unwrap().lines().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn none_without_a_file_or_a_picture_and_remembered() {
        let dir = temp_dir("thumbs-none");
        let t = thumbs(&dir);
        assert_eq!(t.of(&dir.join("gone.mp4"), None, &[]), None);
        let video = dir.join("v.mp4");
        std::fs::write(&video, "video").unwrap();
        assert_eq!(t.of(&video, None, &[]), None); // no ffmpeg
        let kept: Vec<_> = std::fs::read_dir(dir.join("thumbs")).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(std::fs::metadata(kept[0].path()).unwrap().len(), 0, "none, remembered");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_newest() {
        let dir = temp_dir("thumbs-prune");
        let t = thumbs(&dir);
        std::fs::create_dir_all(&t.dir).unwrap();
        for i in 0..KEEP + 3 {
            std::fs::write(t.dir.join(format!("{i:04}.png")), "").unwrap();
        }
        std::fs::write(t.dir.join("other.txt"), "").unwrap();
        t.prune();
        let left = std::fs::read_dir(&t.dir).unwrap().count();
        assert_eq!(left, KEEP + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
