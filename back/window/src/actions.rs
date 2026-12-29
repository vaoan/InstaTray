//! "Acciones" of one download: what went wrong and what to do about it, watch it, copy its link, whether its file is still where it was
//! saved, its sound, its quality against Ajustes and the site today, and — when the file is there and the quality
//! differs — delete it and download it again. What it says is `actions_view.rs`; actions.slint paints it.

use crate::actions_view as av;
use crate::frame::{self, fit, on_yes, Sheet};
use crate::remote::{Remote, Window};
use crate::view::{self, Action, Fix};
use crate::{ActionsWindow, SettingsTab};
use instatray_shared::job::Row;
use instatray_shared::lang::t;
use instatray_shared::names;
use instatray_shared::replies::{AudioOutcome, AudioResult, Inspection};
use slint::{CloseRequestResponse, ComponentHandle};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

struct State {
    job: Row,
    /// What the back answered about the file (None: still asking).
    shown: Option<Inspection>,
    /// The last "Extraer", None until it answers.
    sound: Option<AudioResult>,
    extracting: bool,
    /// "Copiar enlace" was pressed: the button says "Copiado".
    copied: bool,
    /// Counts the downloads shown: answers about an earlier one are dropped.
    generation: u64,
}

impl State {
    /// What is known of a download just shown: nothing yet.
    fn new(job: Row, generation: u64) -> State {
        State { job, shown: None, sound: None, extracting: false, copied: false, generation }
    }
}

pub struct Actions {
    pub ui: ActionsWindow,
    remote: Arc<Remote>,
    st: RefCell<State>,
    sheet: Sheet<Actions>,
    /// What closing does (the owner lets it go).
    on_close: Rc<dyn Fn()>,
    /// Opens Ajustes (on a tab): a problem's "Ver cookies".
    on_settings: Rc<dyn Fn(Option<SettingsTab>)>,
}

window_slot!(Actions);

impl Actions {
    /// Builds the window for a download (not shown); None when the back doesn't list it any more. `on_close`:
    /// what closing it does; `on_settings`: opens Ajustes.
    pub fn new(
        remote: &Arc<Remote>,
        job: u64,
        on_close: Rc<dyn Fn()>,
        on_settings: Rc<dyn Fn(Option<SettingsTab>)>,
    ) -> Result<Option<Rc<Actions>>, slint::PlatformError> {
        let Some(job) = remote.job(job) else { return Ok(None) };
        let ui = ActionsWindow::new()?;
        frame::dress(&ui, remote.prefs());
        let a = Rc::new(Actions {
            ui,
            remote: remote.clone(),
            st: RefCell::new(State::new(job, 0)),
            sheet: Sheet::default(),
            on_close,
            on_settings,
        });
        a.wire();
        keep(&a);
        remote.on_state(Window::Actions, || with(|a| a.reload()));
        a.render();
        Ok(Some(a))
    }

    fn wire(self: &Rc<Self>) {
        on!(self, on_fix_problem, |a| a.fix_problem());
        on!(self, on_watch, |a| a.open_file(false));
        on!(self, on_reveal, |a| a.open_file(true));
        on!(self, on_copy_link, |a| {
            let url = a.st.borrow().job.link.url.clone();
            a.remote.copy(&url);
            a.st.borrow_mut().copied = true;
            a.render();
        });
        on!(self, on_extract, |a| a.extract());
        on!(self, on_redownload, |a| a.redownload());
        on!(self, on_delete_file, |a| a.delete_file());
        on!(self, state on_answered, |a, yes| a.sheet.answered(&a.ui, &a, yes));
        on!(self, state on_refit, |a| fit(&a.ui));
        close_with!(self, CloseRequestResponse::HideWindow);
    }

    /// Another download in the same window (one Acciones at a time): forgets what it knew of the last one.
    pub fn set_job(&self, job: u64) -> bool {
        let Some(j) = self.remote.job(job) else { return false };
        {
            let mut st = self.st.borrow_mut();
            let generation = st.generation + 1;
            *st = State::new(j, generation);
        }
        self.sheet.drop_question(&self.ui);
        self.render();
        true
    }

    /// Asks the back about the file, shows the window.
    pub fn open(self: &Rc<Self>) {
        self.inspect();
        if !frame::show(&self.ui, "the Acciones window") {
            return;
        }
        self.ui.invoke_focus_keys();
        fit(&self.ui);
    }

    /// The answers come twice: the file first, then what the site offers today.
    fn inspect(&self) {
        let (id, generation) = {
            let st = self.st.borrow();
            (st.job.id, st.generation)
        };
        self.remote.inspect(id, move |i| {
            with(|a| {
                if a.st.borrow().generation == generation {
                    a.st.borrow_mut().shown = Some(i);
                    a.render();
                    fit(&a.ui);
                }
            });
        });
    }

    /// After each state: the row's status (it may finish meanwhile), the theme and the language.
    pub fn reload(&self) {
        frame::follow(&self.ui, self.remote.prefs());
        let id = self.st.borrow().job.id;
        if let Some(j) = self.remote.job(id) {
            self.st.borrow_mut().job = j;
        }
        self.render();
    }

    /// Everything the window says, from what is known.
    fn render(&self) {
        let st = self.st.borrow();
        let (j, i) = (&st.job, st.shown.as_ref());
        let finished = j.is_finished();
        let exists = i.is_some_and(|i| i.exists);
        let ui = &self.ui;
        let problem = view::problem(j);
        ui.set_has_problem(problem.is_some());
        if let Some(p) = problem {
            ui.set_problem_text(p.what.into());
            ui.set_problem_help(p.help.into());
            ui.set_problem_action(p.fix.text().into());
        }
        ui.set_video_title(view::title(j).into());
        ui.set_site_text(names::label(&j.link).into());
        ui.set_link_url(j.link.url.clone().into());
        ui.set_copy_text(if st.copied { t("Copiado") } else { t("Copiar enlace") }.into());
        ui.set_watch_text(Action::PLAY.text().into());
        ui.set_reveal_text(Action::REVEAL.text().into());
        ui.set_delete_text(Action::DELETE_FILE.text().into());
        let file = av::file_view(i, finished);
        ui.set_file_state(file.state.into());
        ui.set_file_path(file.path.into());
        ui.set_file_tip(file.tip.into());
        ui.set_file_gone(file.gone);
        let q = av::quality_view(i, j.link.site);
        ui.set_file_quality(q.file.into());
        ui.set_setting_quality(q.setting.into());
        ui.set_setting_help(q.setting_help.into());
        ui.set_planned_quality(q.planned.into());
        ui.set_file_there(exists);
        ui.set_can_delete(exists && finished);
        ui.set_can_extract(exists && finished && !st.extracting);
        ui.set_sound_help(
            if st.extracting { t("Extrayendo el sonido…") } else { av::sound_text(st.sound.as_ref()) }.into(),
        );
        let sound_tip = st.sound.as_ref().and_then(|r| r.file.as_ref()).map(|f| f.to_string_lossy().into_owned());
        ui.set_sound_tip(sound_tip.unwrap_or_default().into());
        ui.set_can_redownload(finished && i.is_some_and(av::can_redownload));
        ui.set_redownload_help(av::redownload_reason(i, finished).into());
    }

    /// The problem card's button: Ajustes (on Cookies, or where the tools are installed), or a retry.
    fn fix_problem(&self) {
        let j = self.st.borrow().job.clone();
        match view::problem(&j).map(|p| p.fix) {
            Some(Fix::Cookies) => (self.on_settings)(Some(SettingsTab::Cookies)),
            Some(Fix::Tools) => (self.on_settings)(Some(SettingsTab::General)),
            Some(Fix::Retry) => self.remote.retry(j.id),
            None => {}
        }
    }

    /// The file, when the back said it is there.
    fn present_file(&self) -> Option<PathBuf> {
        let st = self.st.borrow();
        st.shown.as_ref().filter(|i| i.exists).and_then(|i| i.file.clone())
    }

    /// A second click, with the audio already there, shows it in its folder.
    /// "Ver" (or, `reveal`, "Mostrar en …") the file, by the back; nothing while it isn't there (the buttons say so).
    fn open_file(&self, reveal: bool) {
        let Some(f) = self.present_file() else { return };
        if reveal {
            self.remote.reveal(&f);
        } else {
            self.remote.open(&f.to_string_lossy());
        }
    }

    fn extract(&self) {
        if self.present_file().is_none() || self.st.borrow().extracting {
            return;
        }
        let (id, generation) = {
            let mut st = self.st.borrow_mut();
            st.extracting = true;
            (st.job.id, st.generation)
        };
        self.render();
        self.remote.extract_audio(id, move |r| {
            with(|a| {
                if a.st.borrow().generation != generation {
                    return;
                }
                if let Some(f) =
                    r.as_ref().filter(|r| r.outcome == AudioOutcome::ALREADY_THERE).and_then(|r| r.file.as_ref())
                {
                    a.remote.reveal(f);
                }
                {
                    let mut st = a.st.borrow_mut();
                    st.extracting = false;
                    st.sound = r; // None (the back failed): as before the first try, "Extraer" again
                }
                a.render();
                fit(&a.ui);
            });
        });
    }

    fn redownload(&self) {
        let (name, id) = {
            let st = self.st.borrow();
            let Some(i) = st.shown.as_ref().filter(|i| av::can_redownload(i)) else { return };
            (i.file.as_deref().map_or_else(String::new, names::file_name), st.job.id)
        };
        let question = av::redownload_question(&name);
        let answer = on_yes(move |a: &Actions| {
            a.remote.redownload(id);
            (a.on_close)();
        });
        self.sheet.ask(&self.ui, question, false, answer); // deletes the file: Enter answers No
    }

    /// For good, not to the Trash; the row stays in the list (shown as gone). The window then shows the file gone.
    fn delete_file(&self) {
        if self.present_file().is_none() {
            return;
        }
        let (question, id) = {
            let st = self.st.borrow();
            (view::delete_file_question(&st.job), st.job.id)
        };
        let answer = on_yes(move |a: &Actions| {
            a.remote.delete_files(id);
            a.inspect();
        });
        self.sheet.ask(&self.ui, question, false, answer); // Enter answers No
    }
}
