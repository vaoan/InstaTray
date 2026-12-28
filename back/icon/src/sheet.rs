//! The repository's pictures of the icons (`icon-states.png`, `icon-palettes.png`): every state, and every site's
//! palette, large and at menu-bar size. Made by `instatray-icon sheet DIR`.

use tiny_skia::{FillRule, Pixmap, PixmapPaint, Rect, Transform};

use super::{draw, encode, font, solid, tray_arrow, Mark, Palette, TRAY_PX};

/// Light grey page, dark menu bar.
const PAGE: (u8, u8, u8) = (236, 236, 236);
const BAR: (u8, u8, u8) = (44, 44, 44);
/// Size of the large tiles.
const BIG: u32 = 200;

/// The states, large on the page and at menu-bar size on a dark bar under them: the idle arrow (a template image,
/// white on the bar as macOS tints it), the idle tile, a download's percent and the pending count.
pub fn states() -> Vec<u8> {
    let cases: [(Palette, Mark, Option<f32>); 6] = [
        (Palette::IDLE, Mark::Arrow, None),
        (Palette::INSTAGRAM, Mark::Badge("7%"), Some(0.07)),
        (Palette::YOUTUBE, Mark::Badge("45%"), Some(0.45)),
        (Palette::YOUTUBE, Mark::Badge("3"), Some(0.45)),
        (Palette::X, Mark::Badge("99%"), Some(0.99)),
        (Palette::TWITCH, Mark::Badge("9+"), Some(0.6)),
    ];
    let col = 235;
    let (bar_top, bar_h) = (260, 56);
    let mut pm = page(col * (cases.len() as u32 + 1), bar_top + bar_h + 40);
    let width = pm.width();
    fill(&mut pm, 0, bar_top, width, bar_h, BAR);
    let small_y = bar_top + (bar_h - TRAY_PX) / 2;
    // the idle menu-bar icon: only the arrow
    let center = col / 2;
    paste(&mut pm, &tray_arrow(BIG, (40, 40, 40)), center - BIG / 2, 30);
    paste(&mut pm, &tray_arrow(TRAY_PX, (255, 255, 255)), center - TRAY_PX / 2, small_y);
    for (i, &(palette, mark, progress)) in cases.iter().enumerate() {
        let center = col * (i as u32 + 1) + col / 2;
        paste(&mut pm, &draw(BIG, palette, mark, progress), center - BIG / 2, 30);
        paste(&mut pm, &draw(TRAY_PX, palette, mark, progress), center - TRAY_PX / 2, small_y);
    }
    encode(&pm)
}

/// Every palette: a large tile at 45 % and the menu-bar tile with a count, over its name.
pub fn palettes() -> Vec<u8> {
    let (cols, cell_w, cell_h) = (7u32, 150, 135);
    let all = Palette::values();
    let rows = (all.len() as u32).div_ceil(cols);
    let mut pm = page(cols * cell_w, rows * cell_h);
    let cell = |i: usize| (i as u32 % cols * cell_w, i as u32 / cols * cell_h);
    for (i, &p) in all.iter().enumerate() {
        let (x, y) = cell(i);
        let (badge, count) =
            if p == Palette::IDLE { (Mark::Arrow, Mark::Arrow) } else { (Mark::Badge("45%"), Mark::Badge("3")) };
        paste(&mut pm, &draw(80, p, badge, Some(0.45)), x + 10, y + 10);
        fill(&mut pm, x + 95, y + 25, 52, 52, BAR);
        paste(&mut pm, &draw(TRAY_PX, p, count, None), x + 99, y + 29);
    }
    // the names, under the tiles
    font::with_face(|face| {
        for (i, &p) in all.iter().enumerate() {
            let (x, y) = cell(i);
            if let Some(name) = font::outline(face, p.name(), 13.0) {
                let t = Transform::from_translate(x as f32 + 10.0, y as f32 + 118.0);
                pm.fill_path(&name, &solid(60, 60, 60, 255), FillRule::Winding, t, None);
            }
        }
    });
    encode(&pm)
}

fn page(w: u32, h: u32) -> Pixmap {
    let mut pm = Pixmap::new(w, h).expect("size > 0");
    fill(&mut pm, 0, 0, w, h, PAGE);
    pm
}

fn fill(pm: &mut Pixmap, x: u32, y: u32, w: u32, h: u32, (r, g, b): (u8, u8, u8)) {
    if let Some(rect) = Rect::from_xywh(x as f32, y as f32, w as f32, h as f32) {
        pm.fill_rect(rect, &solid(r, g, b, 255), Transform::identity(), None);
    }
}

fn paste(pm: &mut Pixmap, tile: &Pixmap, x: u32, y: u32) {
    pm.draw_pixmap(x as i32, y as i32, tile.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

#[cfg(test)]
mod tests {
    #[test]
    fn sheets_render() {
        for png in [super::states(), super::palettes()] {
            let pm = tiny_skia::Pixmap::decode_png(&png).expect("a PNG");
            assert!(pm.width() > 1000 && pm.height() > 300);
        }
    }
}
