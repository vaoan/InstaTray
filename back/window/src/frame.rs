//! What every window of the front shares: its look when built (the palettes, the theme chosen, the app's icon),
//! following the choices after each state (language, theme), and the yes/no sheet (what its answer does); and
//! what Ajustes and Acciones (form.slint's `FormWindow`) share: their height fitted to their content.

use crate::{placement, theme, tiles};
use crate::{ActionsWindow, DownloadsWindow, Question, SettingsWindow, Theme, WindowState};
use instatray_shared::lang;
use instatray_shared::prefs::Prefs;
use slint::{ComponentHandle, Model, ModelRc, VecModel};
use std::cell::{Cell, RefCell};

/// The parts of a window the shared code reaches: its globals (each window has its own) and where the keyboard
/// goes back to after the sheet.
pub trait Frame: ComponentHandle {
    fn theme(&self) -> Theme<'_>;
    fn state(&self) -> WindowState<'_>;
    /// Gives the keyboard back to the window (the sheet closed).
    fn refocus(&self);

    /// Shows the sheet with a question; `yes_default` false = Enter answers No.
    fn open_sheet(&self, question: Question, yes_default: bool) {
        let state = self.state();
        state.set_question(question);
        state.set_yes_default(yes_default);
        state.set_sheet_open(true);
    }

    /// Hides the sheet and gives the keyboard back to the window.
    fn close_sheet(&self) {
        self.state().set_sheet_open(false);
        self.refocus();
    }
}

macro_rules! frame {
    ($t:ty, $refocus:ident) => {
        impl Frame for $t {
            fn theme(&self) -> Theme<'_> {
                self.global::<Theme>()
            }

            fn state(&self) -> WindowState<'_> {
                self.global::<WindowState>()
            }

            fn refocus(&self) {
                self.$refocus();
            }
        }
    };
}

frame!(DownloadsWindow, invoke_focus_list);
frame!(SettingsWindow, invoke_focus_keys);
frame!(ActionsWindow, invoke_focus_keys);

/// Ajustes and Acciones (form.slint's FormWindow): as tall as their content, never taller than the screen (their
/// page then scrolls); nothing while hidden.
pub fn fit(ui: &impl Frame) {
    let state = ui.state();
    placement::fit_shown(ui, state.get_fit_height(), state.get_fit_width(), |cap| state.set_height_cap(cap));
}

/// A window just built: both palettes and the theme chosen, the app's icon.
pub fn dress(ui: &impl Frame, prefs: &Prefs) {
    theme::install(&ui.theme(), prefs.appearance());
    ui.state().set_app_icon(tiles::app_icon());
}

/// After each state: the language and the theme the choices say.
pub fn follow(ui: &impl Frame, prefs: &Prefs) {
    crate::look::apply(prefs.language());
    ui.theme().set_mode(theme::mode(prefs.appearance()));
}

/// Shows a window just built or opened again; false (and a line in front.log) when the system refuses.
pub fn show(ui: &impl Frame, name: &str) -> bool {
    match ui.show() {
        Ok(()) => true,
        Err(e) => {
            eprintln!("InstaTray front: can't show {name}: {e}");
            false
        }
    }
}

/// The language a window's texts built in Rust are in. The language is process-wide and whichever window follows
/// the choices first applies it, so each window asks this whether its own texts are now in the other one.
pub struct Language(Cell<bool>);

impl Default for Language {
    fn default() -> Language {
        Language(Cell::new(lang::is_english()))
    }
}

impl Language {
    /// True once after the language changed (since this window last asked).
    pub fn switched(&self) -> bool {
        let english = lang::is_english();
        self.0.replace(english) != english
    }
}

/// What the sheet's answer does (Sí: true), given the window's owner.
pub type Answer<O> = Box<dyn FnOnce(&O, bool)>;

/// An answer that acts on Sí only.
pub fn on_yes<O>(f: impl FnOnce(&O) + 'static) -> Answer<O> {
    Box::new(move |o, yes| {
        if yes {
            f(o);
        }
    })
}

/// The yes/no sheet of a window owned by an `O`: the question on it and what its answer does.
pub struct Sheet<O> {
    answer: RefCell<Option<Answer<O>>>,
}

impl<O> Default for Sheet<O> {
    fn default() -> Sheet<O> {
        Sheet { answer: RefCell::new(None) }
    }
}

impl<O> Sheet<O> {
    /// Asks; `yes_default` false = Enter answers No (questions that delete files).
    pub fn ask(&self, ui: &impl Frame, question: Question, yes_default: bool, answer: Answer<O>) {
        *self.answer.borrow_mut() = Some(answer);
        ui.open_sheet(question, yes_default);
    }

    /// The sheet answered: it closes, the keyboard goes back to the window, then the answer runs.
    pub fn answered(&self, ui: &impl Frame, owner: &O, yes: bool) {
        ui.close_sheet();
        let answer = self.answer.borrow_mut().take();
        if let Some(a) = answer {
            a(owner, yes);
        }
    }

    /// Closed without an answer (the window shows something else now).
    pub fn drop_question(&self, ui: &impl Frame) {
        self.answer.borrow_mut().take();
        ui.close_sheet();
    }
}

/// A list property differs from these values: a new model always counts as a change (models compare by identity),
/// and every change repaints the whole window, so what runs after each state replaces only what changed.
fn changed<T: Clone + PartialEq + 'static>(current: &ModelRc<T>, new: &[T]) -> bool {
    current.row_count() != new.len() || current.iter().zip(new).any(|(a, b)| a != *b)
}

/// Sets a list property (through `set`) only when it changed.
pub fn update<T: Clone + PartialEq + 'static>(current: &ModelRc<T>, new: Vec<T>, set: impl FnOnce(ModelRc<T>)) {
    if changed(current, &new) {
        set(ModelRc::new(VecModel::from(new)));
    }
}
