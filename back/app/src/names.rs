//! How the back words a download in its status lines and notifications: the shared crate's names.rs
//! (site names, paths, sizes; re-exported) plus what only the back says.

pub use instatray_shared::names::*;

use instatray_engine::{links, Link};

/// "YouTube dQw4w9WgXcQ": a download in status lines and notifications.
pub fn job_name(link: &Link) -> String {
    format!("{} {}", label(link), links::short_key(&link.key))
}

/// Where the user should export cookies from, as shown in messages.
pub fn cookie_source(link: &Link) -> String {
    if link.site.is_catch_all() {
        links::base_domain(&links::host(&link.url))
    } else {
        display(link.site)
    }
}

/// The text on one line with no tabs (a field of jobs.tsv or of the menu-bar helper's protocol).
pub fn one_line(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_engine::Site;

    #[test]
    fn back_texts() {
        assert_eq!(one_line("a\tb\r\nc"), "a b  c");
        let yt = Link::new(Site::YOUTUBE, "yt:abc".into(), "https://www.youtube.com/watch?v=abc".into());
        let other = Link::new(Site::OTHER, "ytdl:Vimeo:123".into(), "https://vimeo.com/123".into());
        assert_eq!(job_name(&yt), "YouTube abc");
        assert_eq!(cookie_source(&yt), "YouTube");
        assert_eq!(cookie_source(&other), "vimeo.com");
    }
}
