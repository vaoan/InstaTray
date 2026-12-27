//! What every window of the front shares: its look when built (the palettes, the theme chosen, the app's icon),
//! following the choices after each state (language, theme), and the yes/no sheet (what its answer does).

use crate::{theme, tiles};
use crate::{ActionsWindow, DownloadsWindow, Question, SettingsWindow, Theme};
use instatray_shared::prefs::Prefs;
use slint::{ComponentHandle, Image};
use std::cell::RefCell;

/// The parts of a window the shared code reaches (each window's generated type has them under the same names).
pub trait Frame: ComponentHandle {
    fn theme(&self) -> Theme<'_>;
    fn put_app_icon(&self, icon: Image);
    /// Shows the sheet with a question; `yes_default` false = Enter answers No.
    fn open_sheet(&self, question: Question, yes_default: bool);
    /// Hides the sheet and gives the keyboard back to the window.
    fn close_sheet(&self);
}

macro_rules! frame {
    ($t:ty, $refocus:ident) => {
        impl Frame for $t {
            fn theme(&self) -> Theme<'_> {
                self.global::<Theme>()
            }

            fn put_app_icon(&self, icon: Image) {
                self.set_app_icon(icon);
            }

            fn open_sheet(&self, question: Question, yes_default: bool) {
                self.set_confirm_question(question);
                self.set_confirm_yes_default(yes_default);
                self.set_confirm_open(true);
            }

            fn close_sheet(&self) {
                self.set_confirm_open(false);
                self.$refocus();
            }
        }
    };
}

frame!(DownloadsWindow, invoke_focus_list);
frame!(SettingsWindow, invoke_focus_keys);
frame!(ActionsWindow, invoke_focus_keys);

/// A window just built: both palettes and the theme chosen, the app's icon.
pub fn dress(ui: &impl Frame, prefs: &Prefs) {
    theme::install(&ui.theme(), prefs.appearance());
    ui.put_app_icon(tiles::app_icon(128));
}

/// After each state: the language and the theme the choices say. True when the language changed.
pub fn follow(ui: &impl Frame, prefs: &Prefs) -> bool {
    let switched = crate::look::apply(prefs.language());
    ui.theme().set_mode(theme::mode(prefs.appearance()));
    switched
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
