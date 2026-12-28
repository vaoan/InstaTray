//! Writing the app's own files (settings.properties, jobs.tsv, the thumbnails) so a crash or a full disk mid-write never leaves
//! half a file: the text goes to a temporary file next to it, which then takes its name.

use std::io;
use std::path::Path;

/// Writes `text` (or bytes) into `path` whole or not at all.
pub fn write_atomically(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let r = std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, path));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_the_file_whole() {
        let dir = crate::testkit::temp_dir("files");
        let f = dir.join("a.tsv");
        write_atomically(&f, "one\n").unwrap();
        write_atomically(&f, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "two\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file left");
        assert!(write_atomically(&dir.join("no").join("such.tsv"), "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
