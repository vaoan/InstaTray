//! InstaTray's interface ("front"), in Rust + Slint: the downloads window, Ajustes and Acciones, talking
//! to the back over the loopback channel (PROTOCOL.md). The binary (main.rs) only reads its arguments.
//!
//! - remote.rs: the channel (requests, replies by id, the back's choices: its own Prefs, read from each state,
//!   changed with "set"); mirror.rs: the copy of the back's state. The JSON shapes are the shared crate's wire.rs.
//! - view.rs: what a row / chip / footer says and offers (pure, tested); `query_view.rs`: the search's summary
//!   line; words.rs: ordinals and Detalles' tool output, worded; selection.rs: which rows are selected.
//! - downloads.rs: the window's behaviour; ui/*.slint: its look (theme.slint = Liquid Glass, widgets.slint).
//! - settings.rs / `settings_view.rs`: Ajustes (behaviour / what it says, tested); actions.rs / `actions_view.rs`: the
//!   Acciones of a row; form.slint: their cards and rows; placement.rs: where they open, how tall.
//! - front.rs: the process (connect, show/hide, quit); look.rs: the language; motion.rs: the system's "reduce
//!   motion"; theme.rs: the palettes; frame.rs: what every window shares (its look, the choices followed after each
//!   state, the yes/no sheet, Ajustes' and Acciones' height).
//! - tiles.rs: the site tiles and the app icon (the icon crate's pictures); glass.rs: the bars' shimmer / sweep
//!   clock; pickers.rs: the system's folder and file pickers (and the two choices they set).
//! - preview.rs: `--preview DIR`, pictures drawn headless.

// the code Slint generates from ui/*.slint (its paths are fully qualified on purpose)
#[expect(unused_qualifications, reason = "Slint's generated code names its paths in full")]
mod generated {
    slint::include_modules!();
}
pub use generated::*;

/// A line on stderr (the back keeps it in front.log), marked as the front's.
macro_rules! log {
    ($($arg:tt)*) => {
        eprintln!("InstaTray front: {}", format_args!($($arg)*))
    };
}
pub(crate) use log;

/// Wires one of a window's callbacks (`on_x`) to its owner, held weakly so the window never keeps it alive:
/// `on!(self, on_picked, |s, i| s.pick(i))`. The owner has the window in its `ui` field.
/// `on!(self, state on_x, …)` wires a callback of the window's `WindowState` global (frame.rs).
macro_rules! on {
    ($owner:expr, state $set:ident, |$o:ident $(, $a:ident)*| $body:expr) => {{
        let w = std::rc::Rc::downgrade($owner);
        crate::frame::Frame::state(&$owner.ui).$set(move |$($a),*| {
            if let Some($o) = w.upgrade() {
                $body
            }
        });
    }};
    ($owner:expr, $set:ident, |$o:ident $(, $a:ident)*| $body:expr) => {{
        let w = std::rc::Rc::downgrade($owner);
        $owner.ui.$set(move |$($a),*| {
            if let Some($o) = w.upgrade() {
                $body
            }
        });
    }};
}

/// The one open window of a kind, on the UI thread: `keep` it once built, `current` / `with` it from work that
/// arrives later (the back's replies), `forget` it when it closes (or a preview is done with it).
macro_rules! window_slot {
    ($t:ty) => {
        thread_local! {
            static CURRENT: std::cell::RefCell<Option<std::rc::Rc<$t>>> = const { std::cell::RefCell::new(None) };
        }

        fn keep(w: &std::rc::Rc<$t>) {
            CURRENT.with(|c| *c.borrow_mut() = Some(w.clone()));
        }

        /// The window, if it is open.
        pub fn current() -> Option<std::rc::Rc<$t>> {
            CURRENT.with(|c| c.borrow().clone())
        }

        /// Runs f on the window, if it is open.
        pub fn with(f: impl FnOnce(&std::rc::Rc<$t>)) {
            if let Some(w) = current() {
                f(&w);
            }
        }

        /// Lets the window go.
        pub fn forget() {
            CURRENT.with(|c| *c.borrow_mut() = None);
        }

        /// Hides the window and lets it go once the current event is over (never from inside its own callback).
        pub fn close() {
            with(|w| {
                let _ = w.ui.hide();
            });
            slint::Timer::single_shot(std::time::Duration::ZERO, forget);
        }
    };
}

/// Closing the window (its own close-window callback: ⌘W, Esc where it has them; or the system's close button)
/// runs the owner's `on_close`; the system's request is answered with `response`.
macro_rules! close_with {
    ($owner:expr, $response:expr) => {{
        on!($owner, state on_close_window, |o| (o.on_close)());
        let w = std::rc::Rc::downgrade($owner);
        $owner.ui.window().on_close_requested(move || {
            if let Some(o) = w.upgrade() {
                (o.on_close)();
            }
            $response
        });
    }};
}

pub mod actions;
pub mod actions_view;
pub mod downloads;
pub mod frame;
pub mod front;
pub mod glass;
pub mod look;
pub mod mirror;
pub mod motion;
pub mod pickers;
pub mod placement;
pub mod preview;
pub mod query_view;
pub mod remote;
pub mod selection;
pub mod settings;
pub mod settings_view;
pub mod theme;
pub mod tiles;
pub mod view;
pub mod words;

#[cfg(test)]
mod ui_tests;

/// The language is process-wide: tests that switch it take turns.
#[cfg(test)]
pub static LANG: std::sync::Mutex<()> = std::sync::Mutex::new(());
