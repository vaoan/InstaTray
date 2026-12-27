//! The interface process (port of Front.java): the downloads window, Ajustes and Acciones, talking to
//! the back only through the channel. It holds no state of its own: closing it ("Cerrar interfaz", or the back
//! quitting) stops nothing. The window is built the first time it shows; until then this is an event loop and a
//! thread waiting on a socket. Closing the window ends the front too, giving its memory back, unless "Cargar
//! también la ventana" (frontAtStart) keeps it loaded, hidden, so the next show is instant.

use crate::actions::{self, Actions};
use crate::downloads::Downloads;
use crate::placement;
use crate::remote::{Dispatch, Remote};
use crate::settings::{self, Settings};
use slint::winit_030::{winit, EventLoopBuilder};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

thread_local! {
    static REMOTE: RefCell<Option<Arc<Remote>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<Option<Rc<Downloads>>> = const { RefCell::new(None) };
}

/// What opens at start besides the downloads window (`--settings`, `--actions ID`: for checking them by hand).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Also {
    #[default]
    Nothing,
    Settings,
    Actions(u64),
}

pub fn run(port: u16, show: bool, also: Also) -> i32 {
    instatray::log::to(None); // the back logs every change it applies: the front would only write each line twice
    if let Err(e) = backend() {
        eprintln!("InstaTray front: no window system: {e}");
        return 1;
    }
    let dispatch: Dispatch = Arc::new(|task| {
        let _ = slint::invoke_from_event_loop(task);
    });
    let Some(remote) = Remote::connect(port, dispatch) else {
        eprintln!("InstaTray front: no back on port {port}");
        return 1;
    };
    remote.start(event, || std::process::exit(0)); // the back went away: so does the front
    if !remote.first_state() {
        eprintln!("InstaTray front: the back did not answer");
        return 1;
    }
    REMOTE.with(|r| *r.borrow_mut() = Some(remote));
    if show || also != Also::Nothing {
        show_window();
    }
    match also {
        Also::Settings => open_settings(&remote_of()),
        Also::Actions(id) => open_actions(&remote_of(), id),
        Also::Nothing => {}
    }
    // runs with no window too: a hidden front waits for "show"
    if let Err(e) = slint::run_event_loop_until_quit() {
        eprintln!("InstaTray front: {e}");
        return 1;
    }
    0
}

/// winit + the software renderer (the lightest: ~40 MB for a window); on macOS no Dock icon, like a menu-bar app.
fn backend() -> Result<(), slint::PlatformError> {
    #[allow(unused_mut)]
    let mut events: EventLoopBuilder = winit::event_loop::EventLoop::with_user_event();
    #[cfg(target_os = "macos")]
    {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        events.with_activation_policy(ActivationPolicy::Accessory);
    }
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .with_winit_event_loop_builder(events)
        .select()
}

/// From the back, on the UI thread.
fn event(ev: &str) {
    match ev {
        "show" => show_window(),
        "quit" => std::process::exit(0),
        _ => {}
    }
}

fn remote_of() -> Arc<Remote> {
    REMOTE.with(|r| r.borrow().clone()).expect("connected")
}

fn show_window() {
    let Some(remote) = REMOTE.with(|r| r.borrow().clone()) else { return };
    let existing = WINDOW.with(|w| w.borrow().clone());
    let d = match existing {
        Some(d) => d,
        None => match Downloads::new(&remote) {
            Ok(d) => {
                let r = remote.clone();
                *d.on_close.borrow_mut() = Rc::new(move || close_window(&r));
                let r = remote.clone();
                *d.on_settings.borrow_mut() = Rc::new(move || open_settings(&r));
                let r = remote.clone();
                *d.on_actions.borrow_mut() = Rc::new(move |job| open_actions(&r, job));
                WINDOW.with(|w| *w.borrow_mut() = Some(d.clone()));
                d
            }
            Err(e) => {
                eprintln!("InstaTray front: can't build the window: {e}");
                return;
            }
        },
    };
    d.show();
    placement::raise(&d.ui);
}

/// What closing the downloads window does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Closing {
    /// "Cargar también la ventana" (frontAtStart) keeps it loaded on purpose: the next show is instant.
    Hide,
    /// The front ends and gives its memory back; the back sees the connection close, the work goes on there.
    Exit,
}

pub fn closing(front_at_start: bool) -> Closing {
    if front_at_start {
        Closing::Hide
    } else {
        Closing::Exit
    }
}

fn close_window(remote: &Arc<Remote>) {
    match closing(remote.prefs().front_at_start()) {
        Closing::Hide => WINDOW.with(|w| {
            if let Some(d) = w.borrow().as_ref() {
                d.hide();
            }
        }),
        Closing::Exit => std::process::exit(0),
    }
}

/// Ajustes: one at a time (opened again = brought to the front), centred over the downloads window.
fn open_settings(remote: &Arc<Remote>) {
    if settings::is_open() {
        settings::with(|s| placement::raise(&s.ui));
        return;
    }
    let s = match Settings::new(remote, remote.prefs().quality_sites()) {
        Ok(s) => s,
        Err(e) => return eprintln!("InstaTray front: can't build Ajustes: {e}"),
    };
    *s.on_close.borrow_mut() = Rc::new(|| {
        settings::with(|s| {
            let _ = s.ui.hide();
        });
        later(settings::forget); // not from inside its own callback
    });
    s.open();
    place(&s.ui);
}

/// Acciones of a row: one window at a time, showing the row asked for last.
fn open_actions(remote: &Arc<Remote>, job: u64) {
    if actions::is_open() {
        actions::with(|a| {
            if a.set_job(job) {
                a.open();
                placement::raise(&a.ui);
            }
        });
        return;
    }
    let a = match Actions::new(remote, job) {
        Some(Ok(a)) => a,
        Some(Err(e)) => return eprintln!("InstaTray front: can't build Acciones: {e}"),
        None => return,
    };
    *a.on_close.borrow_mut() = Rc::new(|| {
        actions::with(|a| {
            let _ = a.ui.hide();
        });
        later(actions::forget);
    });
    a.open();
    place(&a.ui);
}

/// Centred over the downloads window (once both are on screen: a window just shown has no place yet), then to
/// the front.
fn place<C: ComponentHandle + 'static>(ui: &C) {
    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(50), move || {
        let Some(ui) = weak.upgrade() else { return };
        WINDOW.with(|w| {
            if let Some(d) = w.borrow().as_ref() {
                placement::center_over(ui.window(), d.ui.window());
            }
        });
    });
    placement::raise(ui);
}

/// Runs after the current event (a window is let go only once its callbacks have returned).
fn later(f: fn()) {
    slint::Timer::single_shot(Duration::ZERO, f);
}
