//! What a download leaves on disk when it does not end well: recognising it, deleting it, and telling a full disk.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

use crate::fetch::Listener;
use crate::jre;

/// Removes what a stopped download left behind (.part, .ytdl, unmerged streams), and the fragment files of a
/// download with concurrent fragments ("dest.part-Frag7", "dest.part-Frag7.part"), by exact name: macOS privacy
/// (TCC) may not let the app list the folder, but files can be removed by exact path. Left behind, fragments were
/// reused by the next run, even one at another quality, which mixed resolutions in one file.
pub(crate) fn delete_partials(destinations: &[String], fragments: u32, l: &mut dyn Listener) {
    for d in destinations {
        for candidate in [d.clone(), format!("{d}.part"), format!("{d}.ytdl"), format!("{d}.part.ytdl")] {
            match fs::remove_file(&candidate) {
                Ok(()) => l.log(&format!("Deleted partial {candidate}")),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => l.log(&format!("ERROR deleting {candidate}: {e}")),
            }
        }
        let mut deleted = 0;
        for i in 1..=fragments {
            for frag in [format!("{d}.part-Frag{i}"), format!("{d}.part-Frag{i}.part")] {
                if fs::remove_file(&frag).is_ok() {
                    deleted += 1;
                }
            }
        }
        if deleted > 0 {
            l.log(&format!("Deleted {deleted} fragment files of {d}"));
        }
    }
}

static LEFTOVER: LazyLock<Regex> =
    LazyLock::new(|| jre::re(r"(\.part|\.ytdl|\.part-Frag\d+(\.part)?|\.temp\.[A-Za-z0-9]{2,4})$"));

/// See `fetch::is_leftover`.
pub(crate) fn is_leftover(file_name: &str) -> bool {
    LEFTOVER.is_match(file_name)
}

static COOKIE_COPY: LazyLock<Regex> = LazyLock::new(|| jre::full(r"instatray-cookies-\d+\.txt"));

/// See `fetch::is_cookie_copy`.
pub(crate) fn is_cookie_copy(file_name: &str) -> bool {
    COOKIE_COPY.is_match(file_name)
}

/// Free space below this is "the disk is full" for a failure that doesn't say why.
pub(crate) const MIN_FREE_BYTES: i64 = 512 * 1024 * 1024;

/// A failure with this little space left is the disk's: a run needs room for its biggest file again (a fixup or a
/// merge writes a new copy), and ffmpeg's "Conversion failed!" doesn't always say it ran out.
pub(crate) fn low_on_space(usable_bytes: i64, biggest_file: i64) -> bool {
    usable_bytes >= 0 && usable_bytes < MIN_FREE_BYTES.max(biggest_file)
}

/// `low_on_space` for the output folder and the files the run worked on; false when the space can't be read.
pub(crate) fn low_on_space_in(out_dir: &Path, destinations: &[String]) -> bool {
    let mut biggest = 0i64;
    for d in destinations {
        for f in [d.clone(), format!("{d}.part")] {
            if let Ok(m) = fs::metadata(&f) {
                if m.is_file() {
                    biggest = biggest.max(m.len() as i64);
                }
            }
        }
    }
    match usable_space(out_dir) {
        Some(space) => low_on_space(space, biggest),
        None => false,
    }
}

/// `Files.getFileStore(dir).getUsableSpace()`: bytes this user may still write there.
#[cfg(unix)]
pub(crate) fn usable_space(dir: &Path) -> Option<i64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: statvfs fills the struct it is given; zeroed is a valid starting value for it
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &raw mut st) } != 0 {
        return None;
    }
    #[allow(clippy::unnecessary_cast)] // the field types differ between systems
    let bytes = u64::from(st.f_bavail).saturating_mul(st.f_frsize as u64);
    Some(bytes.min(i64::MAX as u64) as i64)
}

#[cfg(windows)]
pub(crate) fn usable_space(dir: &Path) -> Option<i64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, available: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    if !dir.is_dir() {
        return None;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let (mut available, mut total, mut free) = (0u64, 0u64, 0u64);
    // SAFETY: a NUL-terminated wide path and three valid out-pointers
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &raw mut available, &raw mut total, &raw mut free) };
    (ok != 0).then(|| available.min(i64::MAX as u64) as i64)
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn usable_space(_dir: &Path) -> Option<i64> {
    None
}
