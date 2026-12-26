//! A supported link found in some text. `key` identifies the video for history checks (site prefix + id: "yt:ID",
//! "ig:ID"…); catch-all keys carry the library's name for the site: "ytdl:Niconico:sm9" (extractor + id),
//! "gdl:artstation:URL" (category + URL) or "embed:host:hash". `url` is the clean URL handed to the tool.

use crate::site::Site;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    pub site: Site,
    pub key: String,
    pub url: String,
}

impl Link {
    pub fn new(site: Site, key: String, url: String) -> Link {
        Link { site, key, url }
    }

    /// For catch-alls: the extractor / category in the key, capitalized ("Niconico", "Artstation"); else None.
    pub fn library_name(&self) -> Option<String> {
        if !self.site.is_catch_all() {
            return None;
        }
        let name = self.key.split(':').nth(1).filter(|n| !n.is_empty())?;
        let mut chars = name.chars();
        let first = chars.next()?;
        // gallery-dl categories are lower-case; Character.toUpperCase maps one char to one char
        let upper: String = first.to_uppercase().collect();
        // (charAt(0) of a char outside the BMP is a lone surrogate, which it leaves alone)
        let first = if upper.chars().count() == 1 && (first as u32) <= 0xFFFF { upper } else { first.to_string() };
        Some(first + chars.as_str())
    }

    /// What to show as the site: the extractor/category name for catch-alls, otherwise the site's label.
    pub fn label(&self) -> String {
        self.library_name().unwrap_or_else(|| self.site.label().to_string())
    }
}
