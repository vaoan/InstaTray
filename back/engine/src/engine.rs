//! Which downloader handles a site.

#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Engine {
    YT_DLP,
    GALLERY_DL,
}

impl Engine {
    /// Every engine, in Java order.
    pub const ALL: &'static [Engine] = &[Engine::YT_DLP, Engine::GALLERY_DL];

    pub fn values() -> &'static [Engine] {
        Self::ALL
    }

    /// The Java constant's name ("`YT_DLP`").
    pub fn name(&self) -> &'static str {
        match self {
            Engine::YT_DLP => "YT_DLP",
            Engine::GALLERY_DL => "GALLERY_DL",
        }
    }

    /// The engine with this exact name, as `Engine.valueOf` (None where Java throws).
    pub fn from_name(name: &str) -> Option<Engine> {
        Self::ALL.iter().copied().find(|e| e.name() == name)
    }
}
