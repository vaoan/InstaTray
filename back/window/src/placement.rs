//! Where the windows go and how tall they are: Ajustes and Acciones open centred over the downloads window, sized
//! to their content but never taller than the screen (then their pages scroll), and come to the front even though
//! the front process was started in the background.

use slint::winit_030::{winit, WinitWindowAccessor};
use slint::{ComponentHandle, LogicalPosition, LogicalSize};
use std::time::Duration;

/// Room left under the screen's height for the menu bar / Dock and a margin, where the system's own usable area
/// isn't asked (winit doesn't give it; Windows is asked: `work_area`).
const SCREEN_MARGIN: f32 = 90.0;
/// A window's top never goes higher (under the menu bar).
const TOP_MIN: f32 = 30.0;
/// The room kept between a window grown taller and the screen's bottom.
const BOTTOM_ROOM: f32 = 20.0;
/// Windows: the room kept between a window and the edges of the usable area (the taskbar's side included).
#[cfg(any(windows, test))]
const WORK_MARGIN: f32 = 8.0;

/// What the screen leaves a window (logical px).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Room {
    /// The most its content may be tall.
    cap: f32,
    /// Where its bottom edge may reach, title bar and borders included.
    bottom: f32,
    /// Where its top edge may reach.
    top: f32,
    /// Its title bar and borders, which its content's height doesn't count.
    frame: f32,
}

/// From the whole screen's height: a fixed margin stands for the menu bar and the Dock.
fn room_of_screen(height: f32) -> Room {
    Room { cap: height - SCREEN_MARGIN, bottom: height - BOTTOM_ROOM, top: TOP_MIN, frame: 0.0 }
}

/// From the usable area (the screen without the taskbar) and the window's own title bar and borders: the whole
/// window stays inside it. (With the screen's height alone the window's bottom went under the taskbar.)
#[cfg(any(windows, test))]
fn room_of_work_area(top: f32, bottom: f32, frame: f32) -> Room {
    let (top, bottom) = (top + WORK_MARGIN, bottom - WORK_MARGIN);
    Room { cap: bottom - top - frame, bottom, top, frame }
}

/// The usable area of the monitor a point is on (physical px: top, bottom), as the system gives it.
#[cfg(windows)]
fn work_area(x: i32, y: i32) -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    // SAFETY: plain calls; `info` is a MONITORINFO of the size it says, written by GetMonitorInfoW
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &raw mut info) != 0).then_some((info.rcWork.top, info.rcWork.bottom))
    }
}

/// How far into the window (physical pixels from its top-left corner) the point that names its monitor is.
#[cfg(windows)]
const INSIDE: i32 = 40;

/// What the screen the window is on leaves it, None before it has one.
fn room(w: &slint::Window) -> Option<Room> {
    w.with_winit_window(|ww| {
        #[cfg(windows)]
        if let Ok(pos) = ww.outer_position() {
            let scale = ww.scale_factor() as f32;
            let frame = ww.outer_size().height.saturating_sub(ww.inner_size().height) as f32 / scale;
            // a point inside the window: the monitor most of it is on, near enough
            if let Some((top, bottom)) = work_area(pos.x + INSIDE, pos.y + INSIDE) {
                return Some(room_of_work_area(top as f32 / scale, bottom as f32 / scale, frame));
            }
        }
        let m = ww.current_monitor().or_else(|| ww.primary_monitor())?;
        Some(room_of_screen(m.size().height as f32 / m.scale_factor() as f32))
    })
    .flatten()
}

/// A window that shows (a hidden one is fitted when it shows), sized to its `content`, capped at the screen: its
/// height becomes min(content, screen), told to the window through `set_cap`; its width stays at least `min_width`
/// (winit may first show it at its minimum); after growing it is moved up if its bottom would leave the screen.
pub fn fit_shown(ui: &impl ComponentHandle, content: f32, min_width: f32, set_cap: impl FnOnce(f32)) {
    let w = ui.window();
    if !w.is_visible() {
        return;
    }
    let room = room(w);
    let cap = room.map_or(f32::MAX, |r| r.cap);
    set_cap(cap);
    let scale = w.scale_factor();
    let size = w.size().to_logical(scale);
    let (width, height) = (size.width.max(min_width), content.min(cap).ceil());
    if (size.height - height).abs() < 1.0 && (size.width - width).abs() < 1.0 {
        return;
    }
    w.set_size(LogicalSize::new(width, height));
    let pos = w.position().to_logical(scale);
    if let Some(y) = room.and_then(|r| top_that_fits(pos.y, height, r)) {
        w.set_position(LogicalPosition::new(pos.x, y));
    }
}

/// Where a window's top has to go so that its bottom stays on screen; None when it already does.
fn top_that_fits(top: f32, height: f32, room: Room) -> Option<f32> {
    let outer = height + room.frame;
    (top + outer > room.bottom).then(|| (room.bottom - outer).max(room.top))
}

/// Centred over the owner, its top kept under the menu bar (x as it falls: a screen left of the main one has
/// negative x).
pub fn center_over(w: &slint::Window, owner: &slint::Window) {
    let scale = owner.scale_factor();
    let (op, os) = (owner.position().to_logical(scale), owner.size().to_logical(scale));
    let size = w.size().to_logical(w.scale_factor());
    let x = op.x + (os.width - size.width) / 2.0;
    let y = op.y + (os.height - size.height) / 2.0;
    w.set_position(LogicalPosition::new(x, y.max(TOP_MIN)));
}

/// How long a raised window stays above every other one (the very first ordering-in after launch can be lost).
const RAISE_FOR: Duration = Duration::from_millis(400);

/// macOS doesn't let a process started in the background take the focus (the click was on the back's menu), so
/// the window would open behind the active app. Above every window for a moment, then normal: it shows on top.
pub fn raise<C: ComponentHandle + 'static>(ui: &C) {
    ui.window().with_winit_window(|w| {
        w.set_window_level(winit::window::WindowLevel::AlwaysOnTop);
        w.focus_window();
    });
    let weak = ui.as_weak();
    slint::Timer::single_shot(RAISE_FOR, move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().with_winit_window(|w| {
                w.set_visible(true);
                w.focus_window();
                w.set_window_level(winit::window::WindowLevel::Normal);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_stays_above_the_taskbar() {
        // a 1440 px screen whose taskbar takes the last 48, a window with 39 px of title bar and borders
        let room = room_of_work_area(0.0, 1392.0, 39.0);
        assert_eq!(room.cap, 1392.0 - 2.0 * WORK_MARGIN - 39.0);
        // as tall as it may be, opened at 30: it goes up until its bottom edge is inside the usable area
        let top = top_that_fits(30.0, room.cap, room).expect("it has to move");
        assert_eq!(top, WORK_MARGIN);
        assert!(top + room.cap + room.frame <= 1392.0 - WORK_MARGIN);
        // one that fits where it is stays
        assert_eq!(top_that_fits(100.0, 600.0, room), None);
    }

    #[test]
    fn the_whole_screen_keeps_a_margin() {
        let room = room_of_screen(1000.0);
        assert_eq!((room.cap, room.bottom, room.top, room.frame), (910.0, 980.0, TOP_MIN, 0.0));
        assert_eq!(top_that_fits(200.0, 910.0, room), Some(70.0));
        assert_eq!(top_that_fits(900.0, 2000.0, room), Some(TOP_MIN), "never above the menu bar");
    }
}
