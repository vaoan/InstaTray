//! The clock (the shared crate's time.rs, re-exported) plus the back's two stamps: the log's and the one
//! settings.properties starts with.

pub use instatray_shared::time::*;

use jiff::ZonedDateTime;

/// "2026-12-26 03:54:00", local time (the log's stamp).
pub fn local_stamp() -> String {
    ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// The comment line Java's Properties.store writes ("Sat Dec 26 02:50:08 GMT-05:00 2026"); only informative.
pub fn properties_stamp() -> String {
    ZonedDateTime::now().strftime("%a %b %d %H:%M:%S GMT%:z %Y").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_have_their_shape() {
        let log = local_stamp();
        assert_eq!(log.len(), 19, "{log}");
        assert_eq!((&log[4..5], &log[10..11], &log[13..14]), ("-", " ", ":"));
        let props = properties_stamp(); // "Sat Dec 26 02:50:08 GMT-05:00 2026"
        assert_eq!(props.len(), 34, "{props}");
        assert!(props[20..23].eq("GMT") && matches!(&props[23..24], "+" | "-") && &props[26..27] == ":", "{props}");
    }
}
