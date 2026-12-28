//! Light and dark Liquid Glass colours. The palettes live here, where they are tested, and go
//! into every window's `Theme` global; Ajustes → Tema ("appearance": system/light/dark) picks one, and with
//! "system" the window follows the system's appearance by itself (winit tells Slint when it switches).

use crate::{Colors, Theme, ThemeMode};
use instatray_shared::prefs::Appearance;
use slint::Color;

/// The colours of one appearance. Plain ones are 0xRRGGBB; the glass shades laid over what is under them are
/// 0xAARRGGBB (their alpha in the top byte), as theme.slint's Glass paints them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    window: u32,
    row: u32,
    text: u32,
    secondary: u32,
    separator: u32,
    accent: u32,
    /// A primary button under the pointer: darker, so white text keeps its contrast.
    accent_hover: u32,
    /// Text on the accent: primary buttons, the chip that is on, a menu's highlight.
    accent_text: u32,
    /// A row's blue button while the row isn't selected: one solid accent per window (Descargar), the rows'
    /// actions in accent text on a soft accent glass; the selected row's turns solid (Enter presses it).
    tint: u32,
    tint_hover: u32,
    tint_text: u32,
    ok: u32,
    bad: u32,
    button: u32,
    button_border: u32,
    button_text: u32,
    /// A chip that is off (ARGB).
    chip_off: u32,
    /// A text field's body (ARGB).
    field: u32,
    /// A text field's edge and an off switch's (ARGB).
    field_rim: u32,
    /// A selected row's tint (ARGB).
    selection: u32,
    /// The keyboard focus ring (ARGB).
    focus: u32,
    /// A progress bar's empty track (ARGB).
    track: u32,
    /// The progress fill's end.
    bar: u32,
    /// The toolbar's frosted gradient, top and bottom (text fields and buttons sit on it).
    chrome: u32,
    chrome_end: u32,
    /// The footer's, top and bottom (its links are grey text).
    footer: u32,
    footer_end: u32,
    /// The body of pop-up menus and tooltips.
    popup: u32,
}

// The accent fills carry white text (primary buttons, the chip that is on, a menu's highlight): a step deeper than
// the system blues (#007AFF / #0A84FF: 4.0 and 3.7 to 1 with white) so they reach WCAG AA's 4.5 (test below).
const ACCENT_LIGHT: u32 = 0x0071E3;
const ACCENT_DARK: u32 = 0x0A6FE0;
/// On dark, the progress fill and the focus ring: a lighter blue than the accent, 3:1 against the dark surfaces.
const BRIGHT_BLUE: u32 = 0x3D9BFF;
const WHITE: u32 = 0xFFFFFF;
const BLACK: u32 = 0x000000;

/// `rgb` at `alpha` (0..255), as 0xAARRGGBB.
const fn with_alpha(rgb: u32, alpha: u32) -> u32 {
    (alpha << 24) | (rgb & 0xFF_FFFF)
}

/// Liquid Glass light: system greys, white rows, accent blue.
const LIGHT: Palette = Palette {
    window: 0xF2F2F7,
    row: WHITE,
    text: 0x1D1D1F,
    secondary: 0x636366,
    separator: 0xE5E5EA,
    accent: ACCENT_LIGHT,
    accent_hover: 0x0066CC,
    accent_text: WHITE,
    tint: 0xE4EEFB,
    tint_hover: 0xD6E6FA,
    tint_text: 0x0060C0,
    ok: 0x1F7A35,
    bad: 0xD70015,
    button: 0xE9E9EE,
    button_border: 0xD1D1D6,
    button_text: 0x1D1D1F,
    chip_off: with_alpha(BLACK, 0x0D),
    field: with_alpha(WHITE, 0xFF),
    field_rim: with_alpha(BLACK, 0x70),
    selection: with_alpha(ACCENT_LIGHT, 30),
    focus: with_alpha(ACCENT_LIGHT, 0xE0),
    track: with_alpha(BLACK, 0x12),
    bar: ACCENT_LIGHT,
    chrome: 0xFDFDFF,
    chrome_end: 0xF4F4F8,
    footer: 0xFAFAFC,
    footer_end: 0xF2F2F6,
    popup: WHITE,
};

/// Liquid Glass dark: near-black greys, the brighter dark-mode accent.
const DARK: Palette = Palette {
    window: 0x1A1A1C,
    row: 0x1C1C1E,
    text: 0xF5F5F7,
    // a step lighter than the system's #98989F: the placeholder on the toolbar's field reaches 4.5:1
    secondary: 0xA5A5AC,
    separator: 0x2C2C2E,
    accent: ACCENT_DARK,
    accent_hover: 0x0062D1,
    accent_text: WHITE,
    tint: 0x1B3556,
    tint_hover: 0x21416A,
    tint_text: 0x7DBBFF,
    ok: 0x32D74B,
    bad: 0xFF6961,
    button: 0x2C2C2E,
    button_border: 0x3A3A3C,
    button_text: 0xF5F5F7,
    chip_off: with_alpha(WHITE, 0x14),
    field: with_alpha(WHITE, 0x12),
    field_rim: with_alpha(WHITE, 0x5C),
    selection: with_alpha(ACCENT_DARK, 56),
    focus: with_alpha(BRIGHT_BLUE, 0xE0),
    track: with_alpha(WHITE, 0x1A),
    bar: BRIGHT_BLUE,
    chrome: 0x262629,
    chrome_end: 0x1F1F22,
    footer: 0x262629,
    footer_end: 0x202023,
    popup: 0x2C2C2E,
};

/// An opaque colour.
fn c(rgb: u32) -> Color {
    Color::from_argb_encoded(0xFF00_0000 | rgb)
}

/// A glass shade, with its own alpha.
fn glass(argb: u32) -> Color {
    Color::from_argb_encoded(argb)
}

fn colors(p: &Palette) -> Colors {
    Colors {
        window: c(p.window),
        row: c(p.row),
        text: c(p.text),
        secondary: c(p.secondary),
        separator: c(p.separator),
        accent: c(p.accent),
        accent_hover: c(p.accent_hover),
        accent_text: c(p.accent_text),
        tint: c(p.tint),
        tint_hover: c(p.tint_hover),
        tint_text: c(p.tint_text),
        ok: c(p.ok),
        bad: c(p.bad),
        button: c(p.button),
        button_border: c(p.button_border),
        button_text: c(p.button_text),
        chip_off: glass(p.chip_off),
        field: glass(p.field),
        field_rim: glass(p.field_rim),
        selection: glass(p.selection),
        focus: glass(p.focus),
        track: glass(p.track),
        bar: c(p.bar),
        chrome: c(p.chrome),
        chrome_end: c(p.chrome_end),
        footer: c(p.footer),
        footer_end: c(p.footer_end),
        popup: c(p.popup),
    }
}

/// The `mode` of the Theme global (theme.slint picks the palette from it and the system's appearance).
pub fn mode(a: Appearance) -> ThemeMode {
    match a {
        Appearance::System => ThemeMode::System,
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    }
}

/// Sets up a window's Theme global: both palettes, the choice, the fixed-width font.
pub fn install(theme: &Theme, appearance: Appearance) {
    theme.set_light_colors(colors(&LIGHT));
    theme.set_dark_colors(colors(&DARK));
    theme.set_mode(mode(appearance));
    theme.set_mono_family(if cfg!(windows) { "Consolas" } else { "Menlo" }.into());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f64 {
        let ch = |shift: u32| {
            let v = f64::from((rgb >> shift) & 0xFF) / 255.0;
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn dark_is_dark() {
        assert!(luminance(DARK.window) < luminance(LIGHT.window));
    }

    /// A glass shade (0xAARRGGBB) over `bg`, as the window paints it.
    fn over(argb: u32, bg: u32) -> u32 {
        let alpha = argb >> 24;
        let mix = |sh: u32| {
            let (f, b) = ((argb >> sh) & 0xFF, (bg >> sh) & 0xFF);
            ((f * alpha + b * (255 - alpha) + 127) / 255) << sh
        };
        mix(16) | mix(8) | mix(0)
    }

    /// WCAG 2.1 AA: 4.5:1 for text, 3:1 for the parts that show a control (1.4.11). The glass shades are the
    /// palettes' own, the ones theme.slint's Glass paints.
    #[test]
    fn wcag_aa_contrast() {
        let mut bad = Vec::new();
        let mut need = |what: &str, fg: u32, bg: u32, min: f64| {
            let c = contrast(fg, bg);
            if c < min {
                bad.push(format!("{what}: {c:.2} < {min} ({fg:06X} on {bg:06X})"));
            }
        };
        for (name, p) in [("light", LIGHT), ("dark", DARK)] {
            let selection = over(p.selection, p.row);
            for (surface, bg) in [("row", p.row), ("window", p.window), ("selected row", selection)] {
                need(&format!("{name} text on {surface}"), p.text, bg, 4.5);
                need(&format!("{name} grey text on {surface}"), p.secondary, bg, 4.5);
                need(&format!("{name} green on {surface}"), p.ok, bg, 4.5);
                need(&format!("{name} red on {surface}"), p.bad, bg, 4.5);
            }
            // the bar over the list (chips, Descargar, the notice, search and menus), at both ends of its gradient
            for (end, bar) in [("top", p.chrome), ("bottom", p.chrome_end)] {
                let (chip_off, field) = (over(p.chip_off, bar), over(p.field, bar));
                need(&format!("{name} text on the bar's {end}"), p.text, bar, 4.5);
                need(&format!("{name} grey text on the bar's {end}"), p.secondary, bar, 4.5);
                need(&format!("{name} chip text on the bar's {end}"), p.text, chip_off, 4.5);
                need(&format!("{name} chip count on the bar's {end}"), p.secondary, chip_off, 4.5);
                need(&format!("{name} placeholder on the bar's {end}"), p.secondary, field, 4.5);
                need(&format!("{name} field edge on the bar's {end}"), over(p.field_rim, field), field, 3.0);
                need(&format!("{name} focus ring on the bar's {end}"), over(p.focus, bar), bar, 3.0);
            }
            need(&format!("{name} white on accent"), p.accent_text, p.accent, 4.5);
            need(&format!("{name} white on accent hover"), p.accent_text, p.accent_hover, 4.5);
            need(&format!("{name} accent text on tint"), p.tint_text, p.tint, 4.5);
            need(&format!("{name} accent text on tint hover"), p.tint_text, p.tint_hover, 4.5);
            need(&format!("{name} button text"), p.button_text, p.row, 4.5);
            let field = over(p.field, p.row);
            need(&format!("{name} placeholder on a card"), p.secondary, field, 4.5);
            need(&format!("{name} field / off switch edge"), over(p.field_rim, field), field, 3.0);
            need(&format!("{name} focus ring on rows"), over(p.focus, p.row), p.row, 3.0);
            need(&format!("{name} progress"), p.bar, over(p.track, p.row), 3.0);
            // the footer's grey links, menus and tooltips
            for (end, bg) in [("top", p.footer), ("bottom", p.footer_end)] {
                need(&format!("{name} text on the footer's {end}"), p.text, bg, 4.5);
                need(&format!("{name} grey text on the footer's {end}"), p.secondary, bg, 4.5);
            }
            need(&format!("{name} text on a menu or tooltip"), p.text, p.popup, 4.5);
        }
        assert!(bad.is_empty(), "\n  {}", bad.join("\n  "));
    }

    #[test]
    fn choices() {
        assert_eq!(Appearance::parse("dark"), Appearance::Dark);
        assert_eq!(Appearance::parse(""), Appearance::System);
        assert_eq!(
            (mode(Appearance::System), mode(Appearance::Light), mode(Appearance::Dark)),
            (ThemeMode::System, ThemeMode::Light, ThemeMode::Dark)
        );
    }
}
