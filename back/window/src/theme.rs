//! Light and dark Liquid Glass colours (port of Theme.java). The palettes live here, where they are tested, and go
//! into every window's `Theme` global; Ajustes → Tema ("appearance": system/light/dark) picks one, and with
//! "system" the window follows the system's appearance by itself (winit tells Slint when it switches).

use crate::{Colors, Grid, Theme};
use instatray::prefs::Appearance;
use slint::Color;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub window: u32,
    pub row: u32,
    pub row_selected: u32,
    pub text: u32,
    pub secondary: u32,
    pub separator: u32,
    pub accent: u32,
    /// A primary button under the pointer: darker, so white text keeps its contrast.
    pub accent_hover: u32,
    pub accent_text: u32,
    pub ok: u32,
    pub bad: u32,
    pub button: u32,
    pub button_border: u32,
    pub button_text: u32,
    pub chip: u32,
    pub chip_on: u32,
    pub chip_on_text: u32,
    pub track: u32,
    pub footer: u32,
}

// The accent fills carry white text (primary buttons, the chip that is on, a menu's highlight): a step deeper than
// the system blues (#007AFF / #0A84FF: 4.0 and 3.7 to 1 with white) so they reach WCAG AA's 4.5 (test below).
pub const ACCENT_LIGHT: u32 = 0x0071E3;
pub const ACCENT_DARK: u32 = 0x0A6FE0;

/// Liquid Glass light: system greys, white rows, accent blue.
pub const LIGHT: Palette = Palette {
    window: 0xF2F2F7,
    row: 0xFFFFFF,
    row_selected: 0xE5F0FF,
    text: 0x1D1D1F,
    secondary: 0x636366,
    separator: 0xE5E5EA,
    accent: ACCENT_LIGHT,
    accent_hover: 0x0066CC,
    accent_text: 0xFFFFFF,
    ok: 0x1F7A35,
    bad: 0xD70015,
    button: 0xE9E9EE,
    button_border: 0xD1D1D6,
    button_text: 0x1D1D1F,
    chip: 0xEDEDF2,
    chip_on: ACCENT_LIGHT,
    chip_on_text: 0xFFFFFF,
    track: 0xE5E5EA,
    footer: 0xF7F7FA,
};

/// Liquid Glass dark: near-black greys, the brighter dark-mode accent.
pub const DARK: Palette = Palette {
    window: 0x1A1A1C,
    row: 0x1C1C1E,
    row_selected: 0x0A2A4F,
    text: 0xF5F5F7,
    secondary: 0x98989F,
    separator: 0x2C2C2E,
    accent: ACCENT_DARK,
    accent_hover: 0x0062D1,
    accent_text: 0xFFFFFF,
    ok: 0x32D74B,
    bad: 0xFF6961,
    button: 0x2C2C2E,
    button_border: 0x3A3A3C,
    button_text: 0xF5F5F7,
    chip: 0x2C2C2E,
    chip_on: ACCENT_DARK,
    chip_on_text: 0xFFFFFF,
    track: 0x2C2C2E,
    footer: 0x1C1C1E,
};

fn c(rgb: u32) -> Color {
    Color::from_argb_encoded(0xFF00_0000 | rgb)
}

fn colors(p: &Palette) -> Colors {
    Colors {
        window: c(p.window),
        row: c(p.row),
        row_selected: c(p.row_selected),
        text: c(p.text),
        secondary: c(p.secondary),
        separator: c(p.separator),
        accent: c(p.accent),
        accent_hover: c(p.accent_hover),
        accent_text: c(p.accent_text),
        ok: c(p.ok),
        bad: c(p.bad),
        button: c(p.button),
        button_border: c(p.button_border),
        button_text: c(p.button_text),
        chip: c(p.chip),
        chip_on: c(p.chip_on),
        chip_on_text: c(p.chip_on_text),
        track: c(p.track),
        footer: c(p.footer),
    }
}

/// The `mode` of the Theme global: 0 the system's, 1 light, 2 dark.
pub fn mode(a: Appearance) -> i32 {
    match a {
        Appearance::System => 0,
        Appearance::Light => 1,
        Appearance::Dark => 2,
    }
}

/// Whether a choice paints dark, given the system's appearance.
pub fn is_dark(a: Appearance, system_dark: bool) -> bool {
    match a {
        Appearance::System => system_dark,
        Appearance::Light => false,
        Appearance::Dark => true,
    }
}

/// Sets up a window's globals: both palettes, the choice, the fixed-width font and the rows' button grid.
pub fn install(theme: &Theme, grid: &Grid, appearance: Appearance) {
    theme.set_light_colors(colors(&LIGHT));
    theme.set_dark_colors(colors(&DARK));
    theme.set_mode(mode(appearance));
    theme.set_mono_family(if cfg!(windows) { "Consolas" } else { "Menlo" }.into());
    crate::view::install_grid(grid);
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
    fn palettes_read_well() {
        for p in [LIGHT, DARK] {
            assert!(contrast(p.text, p.row) >= 7.0, "text contrast");
            assert!(contrast(p.secondary, p.row) >= 3.0, "secondary contrast");
            assert!(contrast(p.accent_text, p.accent) >= 3.0, "accent text contrast");
        }
        assert!(luminance(DARK.window) < luminance(LIGHT.window), "dark is dark");
    }

    /// `fg` at `alpha` (0..255) over `bg`, as the glass surfaces are painted.
    fn over(fg: u32, alpha: u32, bg: u32) -> u32 {
        let mix = |sh: u32| {
            let (f, b) = ((fg >> sh) & 0xFF, (bg >> sh) & 0xFF);
            ((f * alpha + b * (255 - alpha) + 127) / 255) << sh
        };
        mix(16) | mix(8) | mix(0)
    }

    /// WCAG 2.1 AA: 4.5:1 for text, 3:1 for the parts that show a control (1.4.11). The glass shades below are
    /// theme.slint's Glass (band, chip-off, selection, field rim, focus ring): keep them in step.
    #[test]
    fn wcag_aa_contrast() {
        let mut bad = Vec::new();
        let mut need = |what: &str, fg: u32, bg: u32, min: f64| {
            let c = contrast(fg, bg);
            if c < min {
                bad.push(format!("{what}: {c:.2} < {min} ({fg:06X} on {bg:06X})"));
            }
        };
        for (name, p, dark) in [("light", LIGHT, false), ("dark", DARK, true)] {
            let (white, black) = (0xFFFFFF, 0x000000);
            let band = if dark { 0x1A1A1C } else { 0xF2F2F7 };
            let chip_off = if dark { over(white, 0x14, band) } else { over(black, 0x0d, band) };
            let field = if dark { over(white, 0x12, band) } else { white };
            let selection = over(p.accent, if dark { 56 } else { 30 }, p.row);
            let focus = if dark { over(0x3D9BFF, 0xE0, p.row) } else { over(0x0071E3, 0xE0, p.row) };
            let rim = if dark { over(white, 0x5c, field) } else { over(black, 0x70, field) };
            for (surface, bg) in [("row", p.row), ("window", p.window), ("band", band), ("selected row", selection)] {
                need(&format!("{name} text on {surface}"), p.text, bg, 4.5);
                need(&format!("{name} grey text on {surface}"), p.secondary, bg, 4.5);
                need(&format!("{name} green on {surface}"), p.ok, bg, 4.5);
                need(&format!("{name} red on {surface}"), p.bad, bg, 4.5);
            }
            need(&format!("{name} chip text"), p.text, chip_off, 4.5);
            need(&format!("{name} chip count"), p.secondary, chip_off, 4.5);
            need(&format!("{name} placeholder"), p.secondary, field, 4.5);
            need(&format!("{name} white on accent"), p.accent_text, p.accent, 4.5);
            need(&format!("{name} white on accent hover"), p.accent_text, p.accent_hover, 4.5);
            need(&format!("{name} chip on"), p.chip_on_text, p.chip_on, 4.5);
            need(&format!("{name} button text"), p.button_text, p.row, 4.5);
            need(&format!("{name} field / off switch edge"), rim, field, 3.0);
            need(&format!("{name} focus ring on rows"), focus, p.row, 3.0);
            need(
                &format!("{name} focus ring on band"),
                if dark { over(0x3D9BFF, 0xE0, band) } else { over(0x0071E3, 0xE0, band) },
                band,
                3.0,
            );
            need(
                &format!("{name} progress"),
                if dark { 0x3D9BFF } else { p.accent },
                over(if dark { white } else { black }, if dark { 0x1a } else { 0x12 }, p.row),
                3.0,
            );
        }
        assert!(bad.is_empty(), "\n  {}", bad.join("\n  "));
    }

    #[test]
    fn choices() {
        assert!(is_dark(Appearance::Dark, false) && !is_dark(Appearance::Light, true));
        assert!(is_dark(Appearance::System, true) && !is_dark(Appearance::System, false));
        assert_eq!(Appearance::parse("dark"), Appearance::Dark);
        assert_eq!(Appearance::parse(""), Appearance::System);
        assert_eq!((mode(Appearance::System), mode(Appearance::Light), mode(Appearance::Dark)), (0, 1, 2));
    }
}
