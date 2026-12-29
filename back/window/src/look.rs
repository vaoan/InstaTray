//! The interface language, applied to both halves: the texts Rust builds (`instatray_shared::lang`, the back's tables)
//! and the fixed texts of the .slint files (@tr, the same tables bundled by build.rs). Ajustes → Idioma ("language":
//! system/es/en; "system" = Spanish only if the system's first preferred language is Spanish, like the back).

use instatray_shared::lang;
use std::cell::Cell;

thread_local! {
    static APPLIED: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Applies the choice if it changed (each window sees it with `frame::Language`). Slint wants a component to exist
/// first: call it once a window was made.
pub fn apply(choice: lang::Choice) {
    // the system's language is read once per process, as in the back: this runs on every refresh
    set_english(lang::english_for_choice(choice));
}

/// For the previews and tests: one language, whatever the system's.
pub fn set_english(english: bool) {
    lang::force(english); // process-wide: another thread may have switched it
    if APPLIED.with(Cell::get) == Some(english) {
        return;
    }
    // Spanish is the source language ("" = untranslated). Before the first window exists Slint refuses (and then
    // picks the system's language by itself when it makes one): not remembered, so the next call asks again.
    if slint::select_bundled_translation(if english { "en" } else { "" }).is_ok() {
        APPLIED.with(|a| a.set(Some(english)));
    }
}
