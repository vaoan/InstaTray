//! The interface language, applied to both halves: the texts Rust builds (`instatray_shared::lang`, the back's tables) and
//! the fixed texts of the .slint files (@tr, the same tables bundled by build.rs). Ajustes → Idioma ("language":
//! system/es/en; "system" = Spanish only if the system's first preferred language is Spanish, like the back).

use instatray_shared::lang;
use std::cell::Cell;

thread_local! {
    static APPLIED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Applies the choice if it changed; true when the language switched (texts built in Rust must be built again).
/// Slint wants a component to exist first: call it once a window was made.
pub fn apply(choice: lang::Choice) -> bool {
    // the system's language is read once (as the back does at its start); this runs on every refresh
    static SYSTEM: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    set_english(lang::english_for(choice, SYSTEM.get_or_init(lang::system_language)))
}

/// For the previews and tests: one language, whatever the system's.
pub fn set_english(english: bool) -> bool {
    if APPLIED.with(Cell::get) == Some(english) {
        return false;
    }
    lang::force(english);
    // Spanish is the source language ("" = untranslated). Before the first window exists Slint refuses (and then
    // picks the system's language by itself when it makes one): not remembered, so the next call asks again.
    if slint::select_bundled_translation(if english { "en" } else { "" }).is_ok() {
        APPLIED.with(|a| a.set(Some(english)));
    }
    true
}

/// The system's "reduce motion" (macOS: Accessibility → Display → Reduce motion; Windows: "Animation effects"
/// off): the progress bars then stand still. Read when the window shows (one quick `defaults` call on macOS), never
/// polled.
pub fn reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/defaults")
            .args(["read", "com.apple.universalaccess", "reduceMotion"])
            .stderr(std::process::Stdio::null())
            .output()
            .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "1")
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};
        let mut on: i32 = 1;
        // SAFETY: the call writes one BOOL into `on`
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        ok != 0 && on == 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        false
    }
}
