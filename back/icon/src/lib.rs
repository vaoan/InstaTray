//! InstaTray's pictures: Liquid Glass tiles (macOS 26 look: continuous-corner squircle, soft light, specular rim)
//! for the menu-bar / notification-area icon, the window's site tiles and the app icon files, plus the rows'
//! thumbnails cut to size (`cover_png`). This crate is the only source of the icons (it was first ported, pixel for
//! pixel, from the app's earlier Java drawing code).
//!
//! Idle: aqua tile with a white download arrow (the project's own icon), or only the arrow as a template image.
//! Busy: the tile takes the color of the site being downloaded, fills bottom→top with its saturated color over a
//! washed-out version, and shows the percent ("45%", small superscript "%") or the pending count ("3", "9+").
//! `Mark::Bare` = the window's site tiles; `sheet` = the README's pictures of every state and palette.
//!
//! `render*` return PNG bytes, `render_rgba` the pixels themselves (straight RGBA, what Slint and Windows icons take),
//! `decode_rgba` turns a PNG back into them. The bin `instatray-icon` writes the app icon files (build.sh).
//! The badge font is read from the system on each badge drawn (never kept in memory): Helvetica Neue Bold on macOS,
//! Segoe UI Bold / Arial Bold on Windows. Without a font the badge is left out.

pub mod sheet;

use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap, Point,
    RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};

/// Menu-bar icon: 22pt at 2x for Retina (src/InstaTrayBar.swift's `Bar.size` = 22 shows it at that size).
pub const TRAY_PX: u32 = 44;

/// Declares `Palette`: each variant with its colors, `values()` (in this order), `name()`, `colors()`. Not the
/// engine's `named_enum!` (nor the shared crate's `channel_enum!`): each variant carries its colours, and this crate
/// depends on no other of ours (the engine only for a test).
macro_rules! palettes {
    ($($variant:ident => $colors:expr,)+) => {
        /// Base colors of the tile, painted as a diagonal gradient (bottom-left → top-right). Same names as the
        /// engine's `Site` (kept out of it: the engine knows no colors).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Palette {
            $($variant,)+
        }

        impl Palette {
            /// Every palette, IDLE first.
            pub fn values() -> &'static [Palette] {
                &[$(Palette::$variant,)+]
            }

            /// The variant's name ("INSTAGRAM", …), the same as `Site::name` for its site.
            pub fn name(self) -> &'static str {
                match self {
                    $(Palette::$variant => stringify!($variant),)+
                }
            }

            fn colors(self) -> &'static [u32] {
                match self {
                    $(Palette::$variant => &$colors,)+
                }
            }
        }
    };
}

palettes! {
    IDLE => [0x9EF0FF, 0x38B6F0, 0x1279CF, 0x0A4596],
    // Weighted toward the yellow/orange and violet/blue ends so it never reads as plain red at 22pt
    INSTAGRAM => [0xFFE27A, 0xFFB238, 0xF56A2C, 0xC1358A, 0x7B3BD0, 0x4C5FE8, 0x3A4FD9],
    // Single flat red: clearly different from the multicolor Instagram tile
    YOUTUBE => [0xFF3B30, 0xEE1C12, 0xD40D06, 0xB00000],
    X => [0xB8C0C8, 0x5C646E, 0x2A2F35, 0x08090B],
    TWITCH => [0xD9C2FF, 0xA970FF, 0x7B3FE4, 0x3E1A8C],
    // Dark tile with a cyan edge bottom-left and a pink edge top-right
    TIKTOK => [0x25F4EE, 0x1B2A30, 0x0B0B0E, 0x2A1018, 0xFE2C55],
    REDDIT => [0xFFC29A, 0xFF8A45, 0xFF4500, 0xB23000],
    FACEBOOK => [0x9CC2FF, 0x4A8CF7, 0x1877F2, 0x0A47A3],
    PINTEREST => [0xFFC7D4, 0xF2668A, 0xD1185A, 0x80093A],
    BLUESKY => [0xDDF0FF, 0x93CCFF, 0x4FA3FF, 0x1E6FE0],
    KICK => [0xD9FFB8, 0x8CF75A, 0x53FC18, 0x2A8F00],
    VIMEO => [0xB5F5EA, 0x4FD6C8, 0x1AA6A6, 0x0A6060],
    DAILYMOTION => [0xA9B3FF, 0x5664E8, 0x2734A8, 0x0E1555],
    RUMBLE => [0xDDEFB0, 0xA3C955, 0x6E9B2A, 0x3A5810],
    STREAMABLE => [0xB0E4FF, 0x4DB5F5, 0x1690D8, 0x0A5A8C],
    IMGUR => [0xB3F5D2, 0x45D894, 0x1BB76E, 0x0A663C],
    // Pearl: almost white glass
    NINEGAG => [0xFFFFFF, 0xE6E6E6, 0xB3B3B3, 0x6E6E6E],
    TUMBLR => [0x9DB0C9, 0x56708F, 0x2C4466, 0x0B1A30],
    LINKEDIN => [0xA6CCF2, 0x4791D9, 0x0A66C2, 0x053A70],
    SNAPCHAT => [0xFFFFC2, 0xFFF870, 0xFFE600, 0xC9A800],
    BILIBILI => [0xFFD6E4, 0xFFA3C0, 0xFB7299, 0xC23D6B],
    NEWGROUNDS => [0xFFD9B0, 0xFF9E45, 0xE86A00, 0x3A2A1A],
    IWARA => [0xB8F0F5, 0x52C3D1, 0x1F8A99, 0x0E3F47],
    PATREON => [0xFFCFC7, 0xFF8A7D, 0xFF424D, 0x9E1F28],
    WEIBO => [0xFFE5A8, 0xFFB52E, 0xE8461E, 0x8F1414],
    PIXIV => [0xC7EBFF, 0x56BCFF, 0x0096FA, 0x00508A],
    FANBOX => [0xFFF2BF, 0xFFD45C, 0xF5A623, 0xA86300],
    FANTIA => [0xFFCCEB, 0xF27ACB, 0xD6219A, 0x6E0C4F],
    DEVIANTART => [0xC2F7D3, 0x4FDB85, 0x05A83E, 0x0A3319],
    MISSKEY => [0xE8FFBA, 0xBDEB5C, 0x86B300, 0x455C00],
    MASTODON => [0xD4C7FF, 0x9478F5, 0x6364FF, 0x2C2780],
    // Bronze: any other site (yt-dlp / gallery-dl catch-alls)
    OTHER => [0xF2DEC4, 0xC9A27A, 0x8C6239, 0x4A2F17],
}

impl Palette {
    /// Each site has a palette of the same name (`site_name` = `Site::name`); the catch-alls
    /// (OTHER, `OTHER_GALLERY`, EMBED) and any unknown name share OTHER.
    pub fn for_site(site_name: &str) -> Palette {
        Palette::values()
            .iter()
            .copied()
            .find(|p| *p != Palette::IDLE && p.name() == site_name)
            .unwrap_or(Palette::OTHER)
    }
}

/// What the tile shows in its middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark<'a> {
    /// The white download arrow.
    Arrow,
    /// Text: "45%" = a download's percent (the "%" a small superscript), else a count ("3", "9+").
    Badge(&'a str),
    /// Nothing: the bare tile (the window's site tiles).
    Bare,
}

/// The project icon (idle state).
pub fn render_idle(size: u32) -> Vec<u8> {
    render(size, Palette::IDLE, Mark::Arrow, None)
}

/// One tile of `size` pixels in `palette`'s colors, as PNG bytes.
/// `progress`: 0..1 fills the tile with saturated color from the bottom up over a washed-out version of the same
/// palette; None = no progress (fully saturated).
pub fn render(size: u32, palette: Palette, mark: Mark, progress: Option<f32>) -> Vec<u8> {
    encode(&draw(size.max(1), palette, mark, progress))
}

/// The tile of `render` as (width, height, straight RGBA): no PNG on the way.
pub fn render_rgba(size: u32, palette: Palette, mark: Mark, progress: Option<f32>) -> (u32, u32, Vec<u8>) {
    let pm = draw(size.max(1), palette, mark, progress);
    (pm.width(), pm.height(), straight_rgba(&pm))
}

/// The idle menu-bar icon: only the arrow, flat on nothing, for macOS to tint as a template image (only the alpha
/// counts; drawn black, the usual template color).
pub fn render_tray_arrow(size: u32) -> Vec<u8> {
    encode(&tray_arrow(size.max(1), (0, 0, 0)))
}

/// The bare arrow of `render_tray_arrow` in one color.
fn tray_arrow(size: u32, (r, g, b): (u8, u8, u8)) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("size > 0");
    let s = size as f32;
    let d = s * 1.15; // the glyph spans 0.22–0.85 of d: about 16 of the 22pt, like other menu-bar glyphs
    let f = Frame { x: (s - d) / 2.0, y: (s - d * 0.63) / 2.0 - d * 0.22, d, small: true };
    if let Some(glyph) = arrow_glyph(&f) {
        pm.fill_path(&glyph, &solid(r, g, b, 255), FillRule::Winding, Transform::identity(), None);
    }
    pm
}

/// A PNG back to (width, height, straight RGBA): what Windows needs to build an icon from the PNG the tray was given.
pub fn decode_rgba(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let pm = Pixmap::decode_png(png).ok()?;
    Some((pm.width(), pm.height(), straight_rgba(&pm)))
}

/// A picture (PNG) scaled to cover `width` × `height` and cut to it around its centre, as PNG: a video's thumbnail made
/// the size the window's rows show. None when `png` is not a picture.
pub fn cover_png(png: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let src = Pixmap::decode_png(png).ok()?;
    let mut out = Pixmap::new(width.max(1), height.max(1))?;
    let scale = (out.width() as f32 / src.width() as f32).max(out.height() as f32 / src.height() as f32);
    let x = (out.width() as f32 - src.width() as f32 * scale) / 2.0;
    let y = (out.height() as f32 - src.height() as f32 * scale) / 2.0;
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    out.draw_pixmap(0, 0, src.as_ref(), &paint, Transform::from_row(scale, 0.0, 0.0, scale, x, y), None);
    out.encode_png().ok()
}

/// The pixels, not premultiplied.
fn straight_rgba(pm: &Pixmap) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(pm.data().len());
    for p in pm.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    rgba
}

fn encode(pm: &Pixmap) -> Vec<u8> {
    pm.encode_png().unwrap_or_default()
}

/// Where the tile sits in a picture of `size` pixels.
struct Frame {
    x: f32,
    y: f32,
    d: f32,
    small: bool,
}

impl Frame {
    fn new(size: u32) -> Frame {
        let s = size as f32;
        let small = size < 64;
        let pad = if small { s * 0.05 } else { s * 0.09 };
        Frame { x: pad, y: if small { pad } else { pad * 0.8 }, d: s - pad * 2.0, small }
    }
}

/// How far a glyph's shadow drops below it, as a part of the tile's side.
const SHADOW_DROP: f32 = 0.025;

fn draw(size: u32, palette: Palette, mark: Mark, progress: Option<f32>) -> Pixmap {
    let mut pm = Pixmap::new(size, size).expect("size > 0");
    let f = Frame::new(size);
    let tile = squircle(f.x, f.y, f.d);
    // the light is clipped without antialiasing: its edge stays inside the rim
    let mut hard_clip = Mask::new(size, size).expect("size > 0");
    hard_clip.fill_path(&tile, FillRule::Winding, false, Transform::identity());

    if !f.small {
        drop_shadow(&mut pm, &f);
    }
    draw_body(&mut pm, &f, &tile, &hard_clip, palette, progress);
    draw_light(&mut pm, &f, &tile, &hard_clip);
    if mark == Mark::Arrow {
        draw_arrow(&mut pm, &f);
    }
    draw_rim(&mut pm, &f);
    // Count goes on top so it stays readable in the menu bar
    if let Mark::Badge(text) = mark {
        draw_badge(&mut pm, text, &f);
    }
    pm
}

/// The palette as a diagonal gradient (bottom-left -> top-right); with progress, washed out above the fill level,
/// with a bright meniscus line at the level.
fn draw_body(pm: &mut Pixmap, f: &Frame, tile: &Path, hard_clip: &Mask, palette: Palette, progress: Option<f32>) {
    let id = Transform::identity();
    let (x, y, d) = (f.x, f.y, f.d);
    let cs: Vec<Color> = palette.colors().iter().map(|&c| rgb(c)).collect();
    let from = Point::from_xy(x, y + d);
    let to = Point::from_xy(x + d, y);
    let Some(progress) = progress else {
        pm.fill_path(tile, &paint(linear(from, to, &cs)), FillRule::Winding, id, None);
        return;
    };
    let p = progress.clamp(0.0, 1.0);
    let washed: Vec<Color> = palette.colors().iter().map(|&c| wash_out(c)).collect();
    pm.fill_path(tile, &paint(linear(from, to, &washed)), FillRule::Winding, id, None);

    let level = y + d * (1.0 - p);
    // tile ∩ rectangle below the level: the rectangle filled through the tile's (antialiased) coverage
    let mut tile_mask = Mask::new(pm.width(), pm.height()).expect("size > 0");
    tile_mask.fill_path(tile, FillRule::Winding, true, id);
    if let Some(r) = Rect::from_xywh(x, level, d, d * p + 1.0) {
        pm.fill_rect(r, &paint(linear(from, to, &cs)), id, Some(&tile_mask));
    }

    if p > 0.01 && p < 0.99 {
        let mut pb = PathBuilder::new();
        pb.move_to(x, level);
        pb.line_to(x + d, level);
        if let Some(line) = pb.finish() {
            let stroke = Stroke { width: (d * 0.03).max(1.0), line_cap: LineCap::Square, ..Stroke::default() };
            pm.stroke_path(&line, &solid(255, 255, 255, 210), &stroke, id, Some(hard_clip));
        }
    }
}

/// Liquid Glass light: a soft wash from the top-left, a little depth at the bottom.
fn draw_light(pm: &mut Pixmap, f: &Frame, tile: &Path, hard_clip: &Mask) {
    let id = Transform::identity();
    let (x, y, d) = (f.x, f.y, f.d);
    if let Some(sh) = RadialGradient::new(
        Point::from_xy(x + d * 0.25, y),
        0.0,
        Point::from_xy(x + d * 0.25, y),
        d * 0.95,
        vec![
            GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 95)),
            GradientStop::new(1.0, Color::from_rgba8(255, 255, 255, 0)),
        ],
        SpreadMode::Pad,
        id,
    ) {
        pm.fill_path(tile, &paint(sh), FillRule::Winding, id, Some(hard_clip));
    }
    if let Some(sh) = LinearGradient::new(
        Point::from_xy(0.0, y + d * 0.55),
        Point::from_xy(0.0, y + d),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 0)),
            GradientStop::new(1.0, Color::from_rgba8(0, 0, 30, 60)),
        ],
        SpreadMode::Pad,
        id,
    ) {
        pm.fill_path(tile, &paint(sh), FillRule::Winding, id, Some(hard_clip));
    }
}

/// Rim: one even white all around, so no side looks lighter or wider than the other.
fn draw_rim(pm: &mut Pixmap, f: &Frame) {
    let rim_w = (f.d * if f.small { 0.045 } else { 0.022 }).max(1.0);
    let inset = rim_w / 2.0;
    let rim = squircle(f.x + inset, f.y + inset, f.d - inset * 2.0);
    let stroke = Stroke { width: rim_w, miter_limit: 10.0, line_cap: LineCap::Square, ..Stroke::default() };
    pm.stroke_path(&rim, &solid(255, 255, 255, 190), &stroke, Transform::identity(), None);
}

/// Apple-style continuous-corner tile: a superellipse |x|^5 + |y|^5 = 1.
fn squircle(x: f32, y: f32, d: f32) -> Path {
    let mut pb = PathBuilder::new();
    let r = f64::from(d) / 2.0;
    let (cx, cy, n) = (f64::from(x) + r, f64::from(y) + r, 5.0f64);
    for i in 0..=160 {
        let t = 2.0 * std::f64::consts::PI * f64::from(i) / 160.0;
        let (c, sn) = (t.cos(), t.sin());
        let px = cx + r * signum(c) * c.abs().powf(2.0 / n);
        let py = cy + r * signum(sn) * sn.abs().powf(2.0 / n);
        if i == 0 {
            pb.move_to(px as f32, py as f32);
        } else {
            pb.line_to(px as f32, py as f32);
        }
    }
    pb.close();
    pb.finish().expect("squircle has area")
}

/// The sign, with 0 staying 0 (unlike `f64::signum`): the squircle's points at the axes stay on them.
fn signum(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// A soft oval shadow under the tile (large sizes only).
fn drop_shadow(pm: &mut Pixmap, f: &Frame) {
    let (sw, sh) = (f.d * 0.80, f.d * 0.14);
    let (cx, cy) = (pm.width() as f32 / 2.0, f.y + f.d + sh * 0.15);
    let Some(shader) = RadialGradient::new(
        Point::from_xy(cx, cy),
        0.0,
        Point::from_xy(cx, cy),
        sw / 2.0,
        vec![
            GradientStop::new(0.0, Color::from_rgba8(0, 0, 0, 90)),
            GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) else {
        return;
    };
    let Some(circle) = PathBuilder::from_circle(cx, cy, sw / 2.0) else { return };
    // squash vertically around the center: shape and gradient together
    let t = Transform::from_translate(cx, cy).pre_scale(1.0, sh / sw).pre_translate(-cx, -cy);
    pm.fill_path(&circle, &paint(shader), FillRule::Winding, t, None);
}

/// White download arrow dropping into a tray line, with a soft glassy shadow.
fn draw_arrow(pm: &mut Pixmap, f: &Frame) {
    let Some(glyph) = arrow_glyph(f) else { return };
    let (y, d) = (f.y, f.d);
    pm.fill_path(&glyph, &solid(0, 20, 60, 110), FillRule::Winding, shadow_drop(d), None);
    if let Some(sh) = LinearGradient::new(
        Point::from_xy(0.0, y + d * 0.22),
        Point::from_xy(0.0, y + d * 0.85),
        vec![
            GradientStop::new(0.0, Color::from_rgba8(255, 255, 255, 255)),
            GradientStop::new(1.0, Color::from_rgba8(215, 240, 255, 255)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        pm.fill_path(&glyph, &paint(sh), FillRule::Winding, Transform::identity(), None);
    }
}

fn arrow_glyph(f: &Frame) -> Option<Path> {
    let (x, y, d, small) = (f.x, f.y, f.d, f.small);
    let cx = x + d / 2.0;
    let shaft = d * 0.13;
    let head_w = d * 0.42;
    let mut pb = PathBuilder::new();
    pb.move_to(cx - shaft / 2.0, y + d * 0.22);
    pb.line_to(cx + shaft / 2.0, y + d * 0.22);
    pb.line_to(cx + shaft / 2.0, y + d * 0.47);
    pb.line_to(cx + head_w / 2.0, y + d * 0.47);
    pb.line_to(cx, y + d * 0.70);
    pb.line_to(cx - head_w / 2.0, y + d * 0.47);
    pb.line_to(cx - shaft / 2.0, y + d * 0.47);
    pb.close();
    // tray: a stadium (round rectangle whose corner arcs are as tall as it)
    let tray_w = d * 0.50;
    let tray_h = d * if small { 0.09 } else { 0.07 };
    push_stadium(&mut pb, cx - tray_w / 2.0, y + d * 0.76, tray_w, tray_h);
    pb.finish()
}

/// A round rectangle whose corners have radius h/2, each a quarter circle drawn as one cubic (the usual 0.5523 one).
fn push_stadium(pb: &mut PathBuilder, x: f32, y: f32, w: f32, h: f32) {
    let r = h / 2.0;
    let k = r * 0.552_284_8;
    let (l, t, rt, b) = (x, y, x + w, y + h);
    pb.move_to(l + r, t);
    pb.line_to(rt - r, t);
    pb.cubic_to(rt - r + k, t, rt, t + r - k, rt, t + r);
    pb.cubic_to(rt, t + r + k, rt - r + k, b, rt - r, b);
    pb.line_to(l + r, b);
    pb.cubic_to(l + r - k, b, l, t + r + k, l, t + r);
    pb.cubic_to(l, t + r - k, l + r - k, t, l + r, t);
    pb.close();
}

/// Bold white number with a soft shadow and thin outline, centered in the tile. A trailing "%" (download progress)
/// is a small superscript next to the number, so the digits keep their full size and the queue count ("3") never
/// looks like a percentage ("45%").
fn draw_badge(pm: &mut Pixmap, text: &str, f: &Frame) {
    font::with_face(|face| draw_badge_in(pm, face, text, f));
}

fn draw_badge_in(pm: &mut Pixmap, face: &skrifa::FontRef, text: &str, f: &Frame) {
    let (x, y, d) = (f.x, f.y, f.d);
    let percent = text.ends_with('%');
    let digits = if percent { &text[..text.len() - 1] } else { text };
    let font_size = d * if digits.chars().count() >= 2 { 0.56 } else { 0.68 };

    let Some(num) = font::outline(face, digits, font_size.round()) else { return };
    let Some(b) = num.compute_tight_bounds() else { return };
    let (cx, cy) = (x + d / 2.0, y + d / 2.0);
    let (bcx, bcy) = (b.left() + b.width() / 2.0, b.top() + b.height() / 2.0);

    let mut shape = PathBuilder::new();
    if percent {
        let Some(pc) = font::outline(face, "%", font_size * 0.46) else { return };
        let Some(pb) = pc.compute_tight_bounds() else { return };
        let gap = d * 0.025;
        let group_w = b.width() + gap + pb.width();
        let left = cx - group_w / 2.0;
        let nx = left - b.left();
        let ny = cy - bcy;
        push_moved(&mut shape, &num, nx, ny);
        // superscript: "%" top aligned with the top of the digits
        let px = left + b.width() + gap - pb.left();
        let py = ny + b.top() - pb.top();
        push_moved(&mut shape, &pc, px, py);
    } else {
        push_moved(&mut shape, &num, cx - bcx, cy - bcy);
    }
    let Some(shape) = shape.finish() else { return };

    // soft drop shadow plus a thin outline: enough contrast on the washed-out part at 22pt
    let id = Transform::identity();
    pm.fill_path(&shape, &solid(0, 0, 30, 90), FillRule::Winding, shadow_drop(d), None);
    let stroke = Stroke {
        width: (d * 0.04).max(1.0),
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    pm.stroke_path(&shape, &solid(0, 0, 30, 110), &stroke, id, None);
    pm.fill_path(&shape, &solid(255, 255, 255, 255), FillRule::Winding, id, None);
}

/// The shadow under a glyph of a tile of side `d`.
fn shadow_drop(d: f32) -> Transform {
    Transform::from_translate(0.0, d * SHADOW_DROP)
}

fn push_moved(pb: &mut PathBuilder, path: &Path, dx: f32, dy: f32) {
    if let Some(p) = path.clone().transform(Transform::from_translate(dx, dy)) {
        pb.push_path(&p);
    }
}

mod font {
    use skrifa::attribute::{Stretch, Style, Weight};
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::pen::PathStyle;
    use skrifa::outline::{DrawSettings, OutlinePen};
    use skrifa::raw::{FileRef, TableProvider};
    use skrifa::{FontRef, MetadataProvider};
    use tiny_skia::{Path, PathBuilder};

    /// Bold sans faces to try, in order (path, preferred face in a collection).
    #[cfg(target_os = "macos")]
    const CANDIDATES: &[&str] = &[
        // the badge's face since the first version (Helvetica Neue Bold)
        "/System/Library/Fonts/HelveticaNeue.ttc",
        "/System/Library/Fonts/Helvetica.ttc",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
    ];
    #[cfg(target_os = "windows")]
    const CANDIDATES: &[&str] = &[r"C:\Windows\Fonts\segoeuib.ttf", r"C:\Windows\Fonts\arialbd.ttf"];
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    ];

    /// Runs `draw` with the bold face of the first font file that holds one (read now, dropped afterwards); None
    /// when there is no such font.
    pub(super) fn with_face<R>(draw: impl FnOnce(&FontRef) -> R) -> Option<R> {
        let (data, index) = load()?;
        let face = FileRef::new(&data).ok()?.fonts().nth(index)?.ok()?;
        Some(draw(&face))
    }

    /// The first font file that holds a usable face, with the index of that face in it.
    fn load() -> Option<(Vec<u8>, usize)> {
        CANDIDATES.iter().filter_map(|p| std::fs::read(p).ok()).find_map(|data| {
            let index = bold_index(&data)?;
            Some((data, index))
        })
    }

    /// The plain bold face of a collection (Helvetica Neue's index 1: weight 700, upright, normal width), else the
    /// first face (a single-face file is already the bold one); None when the file holds no face.
    fn bold_index(data: &[u8]) -> Option<usize> {
        let faces: Vec<Option<FontRef>> = FileRef::new(data).ok()?.fonts().map(Result::ok).collect();
        let bold = faces.iter().position(|f| {
            f.as_ref().is_some_and(|f| {
                let a = f.attributes();
                a.weight == Weight::BOLD && a.style == Style::Normal && a.stretch == Stretch::NORMAL
            })
        });
        bold.or_else(|| faces.iter().position(Option::is_some))
    }

    /// The text's outline at `size` px per em, baseline at y = 0: one glyph after another with advances rounded to
    /// whole pixels (as the first version's text layout did, fractional metrics off), no kerning.
    pub(super) fn outline(face: &FontRef, text: &str, size: f32) -> Option<Path> {
        let scale = size / f32::from(face.head().ok()?.units_per_em());
        let (charmap, outlines) = (face.charmap(), face.outline_glyphs());
        let metrics = face.glyph_metrics(Size::unscaled(), LocationRef::default());
        // in font units, unhinted; a contour that starts off the curve is read as HarfBuzz (and ttf-parser) do
        let settings =
            || DrawSettings::unhinted(Size::unscaled(), LocationRef::default()).with_path_style(PathStyle::HarfBuzz);
        let mut sink = Sink { pb: PathBuilder::new(), scale, x: 0.0 };
        for ch in text.chars() {
            let gid = charmap.map(ch)?;
            if let Some(glyph) = outlines.get(gid) {
                let _ = glyph.draw(settings(), &mut sink);
            }
            let adv = metrics.advance_width(gid).unwrap_or(0.0) * scale;
            sink.x += adv.round();
        }
        sink.pb.finish()
    }

    struct Sink {
        pb: PathBuilder,
        scale: f32,
        x: f32,
    }

    impl Sink {
        fn p(&self, x: f32, y: f32) -> (f32, f32) {
            (self.x + x * self.scale, -y * self.scale)
        }
    }

    impl OutlinePen for Sink {
        fn move_to(&mut self, x: f32, y: f32) {
            let (x, y) = self.p(x, y);
            self.pb.move_to(x, y);
        }
        fn line_to(&mut self, x: f32, y: f32) {
            let (x, y) = self.p(x, y);
            self.pb.line_to(x, y);
        }
        fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
            let (x1, y1) = self.p(x1, y1);
            let (x, y) = self.p(x, y);
            self.pb.quad_to(x1, y1, x, y);
        }
        fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
            let (x1, y1) = self.p(x1, y1);
            let (x2, y2) = self.p(x2, y2);
            let (x, y) = self.p(x, y);
            self.pb.cubic_to(x1, y1, x2, y2, x, y);
        }
        fn close(&mut self) {
            self.pb.close();
        }
    }
}

/// 0xRRGGBB → (r, g, b).
fn channels(c: u32) -> (u8, u8, u8) {
    ((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn rgb(c: u32) -> Color {
    let (r, g, b) = channels(c);
    Color::from_rgba8(r, g, b, 255)
}

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

fn paint(shader: Shader<'static>) -> Paint<'static> {
    Paint { shader, anti_alias: true, ..Paint::default() }
}

/// Evenly spaced stops.
fn linear(from: Point, to: Point, cs: &[Color]) -> Shader<'static> {
    let n = cs.len().max(2) - 1;
    let stops = cs.iter().enumerate().map(|(i, &c)| GradientStop::new(i as f32 / n as f32, c)).collect();
    LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity()).unwrap_or(Shader::SolidColor(cs[0]))
}

/// Desaturated, lighter version of a color for the "empty" part of the tile (in HSB, with `java.awt.Color`'s
/// conversions exactly, so the colors stayed what they were).
fn wash_out(c: u32) -> Color {
    let (r, g, b) = channels(c);
    let (h, s, b) = rgb_to_hsb(r, g, b);
    let (r, g, bl) = hsb_to_rgb(h, s * 0.22, (b * 0.55 + 0.30).min(1.0));
    Color::from_rgba8(r, g, bl, 255)
}

/// java.awt.Color.RGBtoHSB
fn rgb_to_hsb(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let cmax = r.max(g).max(b);
    let cmin = r.min(g).min(b);
    let brightness = cmax as f32 / 255.0;
    let saturation = if cmax != 0 { (cmax - cmin) as f32 / cmax as f32 } else { 0.0 };
    let mut hue = 0.0;
    if saturation != 0.0 {
        let span = (cmax - cmin) as f32;
        let rc = (cmax - r) as f32 / span;
        let gc = (cmax - g) as f32 / span;
        let bc = (cmax - b) as f32 / span;
        hue = if r == cmax {
            bc - gc
        } else if g == cmax {
            2.0 + rc - bc
        } else {
            4.0 + gc - rc
        };
        hue /= 6.0;
        if hue < 0.0 {
            hue += 1.0;
        }
    }
    (hue, saturation, brightness)
}

/// java.awt.Color.HSBtoRGB
fn hsb_to_rgb(hue: f32, saturation: f32, brightness: f32) -> (u8, u8, u8) {
    let to = |v: f32| (v * 255.0 + 0.5) as i32 as u8;
    if saturation == 0.0 {
        let v = to(brightness);
        return (v, v, v);
    }
    let h = (hue - hue.floor()) * 6.0;
    let f = h - h.floor();
    let p = brightness * (1.0 - saturation);
    let q = brightness * (1.0 - saturation * f);
    let t = brightness * (1.0 - saturation * (1.0 - f));
    let (r, g, b) = match h as i32 {
        0 => (brightness, t, p),
        1 => (q, brightness, p),
        2 => (p, brightness, t),
        3 => (p, q, brightness),
        4 => (t, p, brightness),
        _ => (brightness, p, q),
    };
    (to(r), to(g), to(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> Pixmap {
        Pixmap::decode_png(png).expect("valid PNG")
    }

    fn opaque_pixels(pm: &Pixmap) -> usize {
        pm.pixels().iter().filter(|p| p.alpha() > 0).count()
    }

    #[test]
    fn cover_fills_the_frame_from_the_middle() {
        // a tall picture: left half red, right half blue, top quarter green
        let mut tall = Pixmap::new(90, 160).unwrap();
        tall.fill(Color::from_rgba8(255, 0, 0, 255));
        tall.fill_rect(
            Rect::from_xywh(45.0, 0.0, 45.0, 160.0).unwrap(),
            &solid(0, 0, 255, 255),
            Transform::identity(),
            None,
        );
        tall.fill_rect(
            Rect::from_xywh(0.0, 0.0, 90.0, 40.0).unwrap(),
            &solid(0, 255, 0, 255),
            Transform::identity(),
            None,
        );
        let (w, h, rgba) = decode_rgba(&cover_png(&tall.encode_png().unwrap(), 128, 72).unwrap()).unwrap();
        assert_eq!((w, h), (128, 72));
        let px = |x: u32, y: u32| &rgba[((y * w + x) * 4) as usize..][..4];
        // the middle band only: no green (cut off above), red then blue, fully opaque
        assert_eq!(px(10, 36), [255, 0, 0, 255]);
        assert_eq!(px(117, 36), [0, 0, 255, 255]);
        assert!(rgba.chunks(4).all(|p| p[1] < 40 && p[3] == 255));
        assert!(cover_png(b"not a picture", 128, 72).is_none());
    }

    #[test]
    fn tray_arrow_is_a_bare_centered_glyph() {
        // macOS tints it as a template, so only its shape may be there
        let s = TRAY_PX;
        let (w, h, rgba) = decode_rgba(&render_tray_arrow(s)).unwrap();
        assert_eq!((w, h), (s, s));
        let alpha = |x: u32, y: u32| rgba[((y * s + x) * 4 + 3) as usize];
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (s, 0, s, 0);
        for y in 0..s {
            for x in 0..s {
                if alpha(x, y) == 0 {
                    continue;
                }
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        assert!(alpha(0, 0) == 0 && alpha(s - 1, s / 2) == 0, "edges not transparent");
        assert!((min_x as i32 - (s - 1 - max_x) as i32).abs() <= 1, "{min_x},{max_x}");
        assert!((min_y as i32 - (s - 1 - max_y) as i32).abs() <= 1, "{min_y},{max_y}");
        assert!((28..=36).contains(&(max_y - min_y)), "height {}", max_y - min_y);
        let tile = decode_rgba(&render_idle(s)).unwrap().2;
        assert_eq!(tile[((s / 8 * s + s / 2) * 4 + 3) as usize], 255, "the idle tile keeps its tile");
    }

    #[test]
    fn every_case_renders_at_its_size() {
        let cases: Vec<(Palette, Mark, Option<f32>)> = vec![
            (Palette::IDLE, Mark::Arrow, None),
            (Palette::INSTAGRAM, Mark::Badge("45%"), Some(0.0)),
            (Palette::INSTAGRAM, Mark::Badge("45%"), Some(0.45)),
            (Palette::INSTAGRAM, Mark::Badge("45%"), Some(1.0)),
            (Palette::YOUTUBE, Mark::Badge("45%"), Some(0.45)),
            (Palette::YOUTUBE, Mark::Badge("3"), Some(0.45)),
            (Palette::TWITCH, Mark::Badge("9+"), Some(0.6)),
            (Palette::TIKTOK, Mark::Arrow, None),
            (Palette::TIKTOK, Mark::Bare, None),
        ];
        for size in [TRAY_PX, TRAY_PX * 4, 16] {
            for &(p, mark, progress) in &cases {
                let png = render(size, p, mark, progress);
                let pm = decode(&png);
                assert_eq!((pm.width(), pm.height()), (size, size), "{p:?} {mark:?}");
                assert!(opaque_pixels(&pm) > (size * size / 2) as usize, "{p:?} {mark:?} at {size}");
                assert_eq!(render_rgba(size, p, mark, progress), decode_rgba(&png).unwrap(), "{p:?} {mark:?}");
            }
        }
        let idle = decode(&render_idle(TRAY_PX));
        assert_eq!(idle.width(), TRAY_PX);
        let arrow = decode(&render_tray_arrow(TRAY_PX));
        assert_eq!(arrow.width(), TRAY_PX);
        let n = opaque_pixels(&arrow);
        assert!(n > 100 && n < (TRAY_PX * TRAY_PX / 2) as usize, "arrow covers {n} px");
        // template: only black + alpha
        assert!(arrow.pixels().iter().all(|p| p.red() == 0 && p.green() == 0 && p.blue() == 0));
    }

    #[test]
    fn palettes_look_different() {
        let idle = render(TRAY_PX, Palette::IDLE, Mark::Arrow, None);
        let ig = render(TRAY_PX, Palette::INSTAGRAM, Mark::Arrow, None);
        let yt = render(TRAY_PX, Palette::YOUTUBE, Mark::Arrow, None);
        assert_ne!(idle, ig);
        assert_ne!(idle, yt);
        assert_ne!(ig, yt);
        assert_eq!(render_idle(TRAY_PX), idle);
    }

    #[test]
    fn badge_and_progress_change_the_icon() {
        let a = render(TRAY_PX, Palette::YOUTUBE, Mark::Badge("3"), Some(0.45));
        let b = render(TRAY_PX, Palette::YOUTUBE, Mark::Badge("45%"), Some(0.45));
        let c = render(TRAY_PX, Palette::YOUTUBE, Mark::Badge("45%"), Some(0.9));
        let arrow = render(TRAY_PX, Palette::YOUTUBE, Mark::Arrow, Some(0.45));
        let bare = render(TRAY_PX, Palette::YOUTUBE, Mark::Bare, Some(0.45));
        assert_ne!(a, b);
        assert_ne!(b, c);
        assert_ne!(arrow, bare);
        if font::with_face(|_| ()).is_some() {
            assert_ne!(a, arrow);
            assert_ne!(a, bare);
        }
    }

    #[test]
    fn sites_map_to_their_palette() {
        assert_eq!(Palette::for_site("INSTAGRAM"), Palette::INSTAGRAM);
        assert_eq!(Palette::for_site("TIKTOK"), Palette::TIKTOK);
        assert_eq!(Palette::for_site("X"), Palette::X);
        for catch_all in ["OTHER", "OTHER_GALLERY", "EMBED", "NOPE", "IDLE", ""] {
            assert_eq!(Palette::for_site(catch_all), Palette::OTHER, "{catch_all}");
        }
        for &p in Palette::values() {
            if p != Palette::IDLE {
                assert_eq!(Palette::for_site(p.name()), p);
            }
        }
    }

    #[test]
    fn every_named_site_has_its_palette() {
        // for_site matches by name: a site added to the engine without a Palette of the same name would draw bronze
        for site in instatray_engine::Site::named() {
            assert_eq!(Palette::for_site(site.name()).name(), site.name(), "no Palette for {site:?}");
        }
    }

    #[test]
    fn wash_out_matches_java() {
        // values printed by the JDK: Color.getHSBColor(h, s * 0.22f, min(1, b * 0.55f + 0.30f))
        for (c, java) in [(0xFF3B30, 0xD9B4B2u32), (0x9EF0FF, 0xC7D6D9), (0x08090B, 0x4E4F53)] {
            let w = wash_out(c).to_color_u8();
            assert_eq!(u32::from(w.red()) << 16 | u32::from(w.green()) << 8 | u32::from(w.blue()), java, "{c:06X}");
        }
    }
}
