//! Which downloader handles a site.

named_enum! {
    #[expect(non_camel_case_types, reason = "SCREAMING names, as Java's enum")]
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
    pub enum Engine {
        YT_DLP,
        GALLERY_DL,
    }
}
