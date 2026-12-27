//! Where the windows go and how tall they are: Ajustes and Acciones open centred over the downloads window, sized
//! to their content but never taller than the screen (then their pages scroll), and come to the front even though
//! the front process was started in the background.

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};
use std::time::Duration;

/// Room left under the screen's height for the menu bar / taskbar and a margin (winit doesn't give the work area).
const SCREEN_MARGIN: f32 = 90.0;

/// The usable height of the screen the window is on (logical px), None before it has one.
pub fn screen_height(w: &slint::Window) -> Option<f32> {
    w.with_winit_window(|ww| {
        let m = ww.current_monitor().or_else(|| ww.primary_monitor())?;
        Some(m.size().height as f32 / m.scale_factor() as f32 - SCREEN_MARGIN)
    })
    .flatten()
}

/// `fit` for a window that shows (a hidden one is fitted when it shows); `set_cap` gets the window, not kept alive.
pub fn fit_shown<C: ComponentHandle + 'static>(ui: &C, content: f32, min_width: f32, set_cap: fn(&C, f32)) {
    if !ui.window().is_visible() {
        return;
    }
    let weak = ui.as_weak();
    fit(ui.window(), content, min_width, move |cap| {
        if let Some(ui) = weak.upgrade() {
            set_cap(&ui, cap);
        }
    });
}

/// `pack()` capped at the screen: the window's height becomes min(content, screen); its width stays at least
/// `min_width` (winit may first show it at its minimum); after growing it is moved up if its bottom would leave the
/// screen.
pub fn fit(w: &slint::Window, content: f32, min_width: f32, set_cap: impl Fn(f32)) {
    let cap = screen_height(w).unwrap_or(f32::MAX);
    set_cap(cap);
    let scale = w.scale_factor();
    let size = w.size().to_logical(scale);
    let (width, height) = (size.width.max(min_width), content.min(cap).ceil());
    if (size.height - height).abs() < 1.0 && (size.width - width).abs() < 1.0 {
        return;
    }
    w.set_size(LogicalSize::new(width, height));
    let pos = w.position().to_logical(scale);
    if let Some(screen) = screen_height(w) {
        let bottom = screen + SCREEN_MARGIN - 20.0;
        if pos.y + height > bottom {
            w.set_position(LogicalPosition::new(pos.x, (bottom - height).max(30.0)));
        }
    }
}

/// Centred over the owner (setLocationRelativeTo), its top kept on screen.
pub fn center_over(w: &slint::Window, owner: &slint::Window) {
    let scale = owner.scale_factor();
    let (op, os) = (owner.position().to_logical(scale), owner.size().to_logical(scale));
    let size = w.size().to_logical(w.scale_factor());
    let x = op.x + (os.width - size.width) / 2.0;
    let y = op.y + (os.height - size.height) / 2.0;
    w.set_position(LogicalPosition::new(x.max(0.0), y.max(30.0)));
}

/// macOS doesn't let a process started in the background take the focus (the click was on the back's menu), so
/// the window would open behind the active app. Above every window for a moment, then normal: it shows on top.
pub fn raise<C: ComponentHandle + 'static>(ui: &C) {
    ui.window().with_winit_window(|w| {
        w.set_window_level(winit::window::WindowLevel::AlwaysOnTop);
        w.focus_window();
    });
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(400), move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().with_winit_window(|w| {
                w.set_visible(true);
                w.focus_window();
                w.set_window_level(winit::window::WindowLevel::Normal);
            });
        }
    });
}
