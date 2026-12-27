//! Which downloader handles a site.

#[expect(non_camel_case_types, reason = "SCREAMING names, as Java's enum")]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Engine {
    YT_DLP,
    GALLERY_DL,
}

impl Engine {
    /// Every engine, in Java order.
    pub const ALL: &'static [Engine] = &[Engine::YT_DLP, Engine::GALLERY_DL];

    /// The Java constant's name ("`YT_DLP`").
    pub fn name(&self) -> &'static str {
        match self {
            Engine::YT_DLP => "YT_DLP",
            Engine::GALLERY_DL => "GALLERY_DL",
        }
    }
}
