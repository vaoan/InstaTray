//! The sites' Liquid Glass tiles in the rows and the notice card, and the app's icon: drawn by the icon crate (the
//! same pixels as the menu bar's), made once per site and kept (a few dozen KB each).

use instatray_engine::Site;
use instatray_icon::Palette;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;

/// 28 pt at 2x, as the Java front drew them; no arrow (badge ""), like AeroIcon.render(56, palette, "").
const TILE_PX: u32 = 56;

fn image(png: &[u8]) -> Image {
    match instatray_icon::decode_rgba(png) {
        Some((w, h, rgba)) => Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&rgba, w, h)),
        None => Image::default(),
    }
}

thread_local! {
    static TILES: RefCell<HashMap<&'static str, Image>> = RefCell::new(HashMap::new());
}

/// The site's tile (an Image is cheap to clone: it shares the pixels).
pub fn tile(site: Site) -> Image {
    TILES.with(|t| {
        t.borrow_mut()
            .entry(site.name())
            .or_insert_with(|| image(&instatray_icon::render(TILE_PX, Palette::for_site(site.name()), Some(""), -1.0)))
            .clone()
    })
}

/// The app's icon (the idle tile with its arrow), for the window and the yes/no sheet.
pub fn app_icon(px: u32) -> Image {
    image(&instatray_icon::render_idle(px))
}
