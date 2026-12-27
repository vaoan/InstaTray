//! The cookie file a tool is given for one run: a temporary copy holding only the link's cookies, deleted when
//! dropped. yt-dlp rewrites the cookie jar on exit, so the original stays intact, and a full-browser export never
//! leaks other sites' sessions.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cookies;
use crate::fetch::Request;

pub(crate) struct CookieCopy {
    file: Option<PathBuf>,
}

impl CookieCopy {
    /// For the request's cookies; without any, a copy with no file.
    pub(crate) fn of(r: &Request) -> io::Result<CookieCopy> {
        let Some(src) = &r.cookies else {
            return Ok(CookieCopy { file: None });
        };
        // owner-only on POSIX; the guard deletes it if writing the copy fails
        let copy = create_temp()?;
        let guard = CookieCopy { file: Some(copy.clone()) };
        cookies::write_domain(src, &copy, &cookies::domains_for(&r.link))?;
        Ok(guard)
    }

    /// None when the request has no cookies.
    pub(crate) fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }
}

impl Drop for CookieCopy {
    fn drop(&mut self) {
        if let Some(f) = &self.file {
            let _ = fs::remove_file(f);
        }
    }
}

/// Names tried before giving up (each one taken already: practically never more than one).
const NAME_ATTEMPTS: u32 = 100;

/// "instatray-cookies-<digits>.txt" in the temp folder, as `Files.createTempFile("instatray-cookies-", ".txt")`
/// names them (so `fetch::is_cookie_copy` knows them), created new and readable by the owner only.
fn create_temp() -> io::Result<PathBuf> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir();
    let mut last = None;
    for _ in 0..NAME_ATTEMPTS {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let seed = nanos ^ (u64::from(std::process::id()) << 32) ^ n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let path = dir.join(format!("instatray-cookies-{}.txt", mix(seed)));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("no temporary file name left")))
}

/// splitmix64: spreads the seed over all digits.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
