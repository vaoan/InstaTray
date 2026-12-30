//! Windows: the notification-area icon (`Shell_NotifyIconW`) on a hidden top-level window, its popup menu, the
//! balloon notifications and the clipboard. The message loop runs on the main thread; other threads post work to
//! it (`WM_APP_RUN`), since icons and menus belong to the thread that made the window. Tried on a real Windows 11
//! (2026-12-28): icon, tooltip, menu, double-click, clipboard. Not tried there: a click on a balloon.

use super::{Backend, Clipboard, Events, Line};
use crate::platform::{wide, APP_NAME};
use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DispatchMessageW, GetCursorPos, GetMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, TrackPopupMenu, TranslateMessage, HICON, ICONINFO, MF_CHECKED, MF_GRAYED,
    MF_SEPARATOR, MF_STRING, MSG, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU,
    WM_LBUTTONDBLCLK, WM_NULL, WM_RBUTTONUP, WM_TIMER, WM_USER, WNDCLASSW,
};

const WM_TRAY: u32 = WM_APP + 1;
/// The balloon was clicked (`NIN_BALLOONUSERCLICK`, `WM_USER` + 5: the icon's callback message carries it).
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;
const WM_APP_RUN: u32 = WM_APP + 2;
const CF_UNICODETEXT: u32 = 13;
const ID_BASE: usize = 1000;
/// The clipboard watcher's tick: Windows says nothing by itself, so the sequence number is checked this often.
const CLIP_TICK_MS: u32 = 1000;

type Job = Box<dyn FnOnce(HWND) + Send>;

struct Shared {
    events: Events,
    jobs: Mutex<Vec<Job>>,
    menu: Mutex<Vec<Line>>,
    tip: Mutex<String>,
    icon: AtomicIsize,
    /// The tag of the balloon on screen (only one shows at a time): what a click on it reports.
    balloon: AtomicU64,
}

static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

fn copy_into(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

struct Tray;

/// Runs the job on the message loop's thread (icons and menus belong to it).
fn post(job: impl FnOnce(HWND) + Send + 'static) {
    let Some(s) = SHARED.get() else { return };
    s.jobs.lock().unwrap().push(Box::new(job));
    let hwnd = WINDOW.load(Ordering::Relaxed) as HWND;
    unsafe { PostMessageW(hwnd, WM_APP_RUN, 0, 0) };
}

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = 1;
    n
}

/// A 32-bit icon from the PNG the icon crate draws.
fn icon_from_png(png: &[u8]) -> HICON {
    let Some((w, h, rgba)) = instatray_icon::decode_rgba(png) else { return std::ptr::null_mut() };
    // BGRA, premultiplied is not needed for icons (straight alpha)
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    unsafe {
        let color = CreateBitmap(w as i32, h as i32, 1, 32, bgra.as_ptr().cast());
        let mask_bits = vec![0u8; (w as usize).div_ceil(16) * 2 * h as usize];
        let mask = CreateBitmap(w as i32, h as i32, 1, 1, mask_bits.as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&raw const info);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

fn add_icon(hwnd: HWND, s: &Shared) {
    let mut n = notify_data(hwnd);
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = s.icon.load(Ordering::Relaxed) as HICON;
    copy_into(&mut n.szTip, &s.tip.lock().unwrap());
    unsafe { Shell_NotifyIconW(NIM_ADD, &raw const n) };
}

fn show_menu(hwnd: HWND, s: &Shared) {
    let lines = s.menu.lock().unwrap().clone();
    unsafe {
        let menu = CreatePopupMenu();
        for (i, l) in lines.iter().enumerate() {
            match l {
                Line::Separator => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
                Line::Item { label, enabled, checked } => {
                    let mut flags = MF_STRING;
                    if !enabled {
                        flags |= MF_GRAYED;
                    }
                    if *checked == Some(true) {
                        flags |= MF_CHECKED;
                    }
                    let text = wide(&label.replace('&', "&&"));
                    AppendMenuW(menu, flags, ID_BASE + i, text.as_ptr());
                }
            }
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&raw mut pt);
        SetForegroundWindow(hwnd); // else the menu doesn't close when clicking elsewhere
        let cmd =
            TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if cmd as usize >= ID_BASE {
            (s.events.click)(cmd as usize - ID_BASE);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(s) = SHARED.get() else { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) } };
    if msg == WM_APP_RUN {
        let jobs: Vec<Job> = std::mem::take(&mut *s.jobs.lock().unwrap());
        for j in jobs {
            j(hwnd);
        }
        return 0;
    }
    if msg == WM_TRAY {
        match (lp & 0xFFFF) as u32 {
            WM_LBUTTONDBLCLK => (s.events.activate)(),
            NIN_BALLOONUSERCLICK => (s.events.notified)(s.balloon.load(Ordering::Relaxed)),
            WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, s),
            _ => {}
        }
        return 0;
    }
    if msg == WM_TIMER {
        (s.events.clip)(); // the watcher's 1 s look; the sequence number says whether to read
        return 0;
    }
    if msg != 0 && msg == TASKBAR_CREATED.load(Ordering::Relaxed) {
        add_icon(hwnd, s); // Explorer restarted: the icon is gone
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Makes the window and the icon, hands the backend to `ready`, then runs the message loop forever.
pub fn run(events: Events, ready: impl FnOnce(Arc<dyn Backend>)) {
    let shared = Arc::new(Shared {
        events,
        jobs: Mutex::new(Vec::new()),
        menu: Mutex::new(Vec::new()),
        tip: Mutex::new(APP_NAME.into()),
        icon: AtomicIsize::new(0),
        balloon: AtomicU64::new(0),
    });
    let _ = SHARED.set(shared.clone());
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide(&format!("{APP_NAME}Tray"));
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&raw const wc);
        // a top-level hidden window (not message-only): TaskbarCreated is broadcast to top-level windows
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        WINDOW.store(hwnd as isize, Ordering::Relaxed);
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
        add_icon(hwnd, &shared);
        SetTimer(hwnd, 1, CLIP_TICK_MS, None);
        ready(Arc::new(Tray));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
        let n = notify_data(hwnd);
        Shell_NotifyIconW(NIM_DELETE, &raw const n);
    }
}

impl Backend for Tray {
    fn set_icon(&self, png: &[u8], _template: bool) {
        let png = png.to_vec();
        post(move |hwnd| {
            let Some(s) = SHARED.get() else { return };
            let icon = icon_from_png(&png);
            if icon.is_null() {
                return;
            }
            let old = s.icon.swap(icon as isize, Ordering::Relaxed);
            let mut n = notify_data(hwnd);
            n.uFlags = NIF_ICON;
            n.hIcon = icon;
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &raw const n);
                if old != 0 {
                    DestroyIcon(old as HICON);
                }
            }
        });
    }

    fn set_tooltip(&self, text: &str) {
        let text = text.to_string();
        post(move |hwnd| {
            let Some(s) = SHARED.get() else { return };
            s.tip.lock().unwrap().clone_from(&text);
            let mut n = notify_data(hwnd);
            n.uFlags = NIF_TIP;
            copy_into(&mut n.szTip, &text);
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const n) };
        });
    }

    fn set_menu(&self, lines: &[Line]) {
        if let Some(s) = SHARED.get() {
            *s.menu.lock().unwrap() = lines.to_vec(); // built when it opens
        }
    }

    fn toggle_menu(&self) -> bool {
        false
    }

    /// The icon's balloon is a regular Windows notification; a click on it is reported with its tag.
    fn notify(&self, title: &str, text: &str, tag: u64) {
        let (title, text) = (title.to_string(), text.to_string());
        post(move |hwnd| {
            if let Some(s) = SHARED.get() {
                s.balloon.store(tag, Ordering::Relaxed);
            }
            let mut n = notify_data(hwnd);
            n.uFlags = NIF_INFO;
            n.dwInfoFlags = NIIF_INFO;
            copy_into(&mut n.szInfoTitle, &title);
            copy_into(&mut n.szInfo, &text);
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const n) };
        });
    }

    fn clipboard(&self) -> Arc<dyn Clipboard> {
        Arc::new(WinClipboard { seen: AtomicU32::new(0) })
    }
}

struct WinClipboard {
    seen: AtomicU32,
}

/// The clipboard may be held by another app for a moment: a few tries.
fn open_clipboard() -> bool {
    for _ in 0..5 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// The clipboard must be open (`open_clipboard`).
unsafe fn read_format(format: u32) -> Option<Vec<u8>> {
    unsafe {
        if IsClipboardFormatAvailable(format) == 0 {
            return None;
        }
        let h = GetClipboardData(format);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h).cast_const().cast::<u8>();
        if p.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        GlobalUnlock(h);
        Some(bytes)
    }
}

/// "`CF_HTML`": a header (Version, `StartFragment`…) then the HTML; the page source starts at `StartHTML`.
fn html_of(cf_html: &str) -> String {
    let start = cf_html
        .lines()
        .find_map(|l| l.strip_prefix("StartHTML:"))
        .and_then(|n| n.trim().parse::<usize>().ok())
        .unwrap_or(0);
    cf_html.get(start..).unwrap_or(cf_html).trim_end_matches('\0').to_string()
}

impl Clipboard for WinClipboard {
    fn read(&self) -> (String, String) {
        if !open_clipboard() {
            return (String::new(), String::new());
        }
        unsafe {
            let text = read_format(CF_UNICODETEXT).map_or_else(String::new, |b| {
                let w: Vec<u16> =
                    b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
                String::from_utf16_lossy(&w)
            });
            let fmt = RegisterClipboardFormatW(wide("HTML Format").as_ptr());
            let html = read_format(fmt).map_or_else(String::new, |b| html_of(&String::from_utf8_lossy(&b)));
            CloseClipboard();
            (text, html)
        }
    }

    fn write(&self, text: &str) {
        if !open_clipboard() {
            return;
        }
        let w = wide(text);
        unsafe {
            EmptyClipboard();
            let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
            if !h.is_null() {
                let p = GlobalLock(h).cast::<u16>();
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(h);
                SetClipboardData(CF_UNICODETEXT, h); // the clipboard owns it now
            }
            CloseClipboard();
        }
    }

    fn may_have_changed(&self) -> bool {
        let n = unsafe { GetClipboardSequenceNumber() };
        self.seen.swap(n, Ordering::Relaxed) != n
    }
}
