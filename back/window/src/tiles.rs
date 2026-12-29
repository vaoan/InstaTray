//! The sites' Liquid Glass tiles in the rows and the notice card, and the app's icon: drawn by the icon crate (the
//! same pixels as the menu bar's), made once per site and kept (a few dozen KB each). Also the videos' pictures the
//! back sends ("thumbnail"), made into images (36 KB each; the downloads window keeps only the shown rows').

use instatray_engine::Site;
use instatray_icon::{Mark, Palette};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;

/// 28 pt at 2x; the bare tile (no arrow).
const TILE_PX: u32 = 56;
/// The app's icon: 64 pt at 2x (the yes/no sheet shows it at 52 pt).
const APP_ICON_PX: u32 = 128;

fn image(size: u32, palette: Palette, mark: Mark) -> Image {
    let (w, h, rgba) = instatray_icon::render_rgba(size, palette, mark, None);
    rgba_image(w, h, &rgba)
}

/// Straight RGBA pixels, `w` × `h`, as an image.
fn rgba_image(w: u32, h: u32, rgba: &[u8]) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba, w, h))
}

thread_local! {
    static TILES: RefCell<HashMap<&'static str, Image>> = RefCell::new(HashMap::new());
}

/// The site's tile (an Image is cheap to clone: it shares the pixels).
pub fn tile(site: Site) -> Image {
    TILES.with(|t| {
        t.borrow_mut()
            .entry(site.name())
            .or_insert_with(|| image(TILE_PX, Palette::for_site(site.name()), Mark::Bare))
            .clone()
    })
}

/// A video's picture (PNG, as the back sent it); None when it isn't one.
pub fn picture(png: &[u8]) -> Option<Image> {
    let (w, h, rgba) = instatray_icon::decode_rgba(png)?;
    Some(rgba_image(w, h, &rgba))
}

/// The app's icon (the idle tile with its arrow), for the window and the yes/no sheet.
pub fn app_icon() -> Image {
    image(APP_ICON_PX, Palette::IDLE, Mark::Arrow)
}
