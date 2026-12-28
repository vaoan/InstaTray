//! The system's "reduce motion" (macOS: Accessibility → Display → Reduce motion; Windows: "Animation effects"
//! off): the progress bars then stand still. Asked of the system when the window shows, never polled; the front
//! runs no process and reads no file for it.

/// Whether the system asks for less motion.
pub fn reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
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

#[cfg(test)]
mod tests {
    #[test]
    fn asks_the_system() {
        // whatever the setting is here: the question gets an answer without a process or a file
        let _ = super::reduce_motion();
    }
}
