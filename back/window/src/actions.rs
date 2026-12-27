//! "Acciones" of one download (port of ActionsDialog.java): watch it, whether its file is still where it was
//! saved, its sound, its quality against Ajustes and the site today, and — when the file is there and the quality
//! differs — delete it and download it again. What it says is `actions_view.rs`; actions.slint paints it.

use crate::actions_view as av;
use crate::remote::Remote;
use crate::wire::Job;
use crate::{placement, theme, tiles, view};
use crate::{ActionsWindow, Grid, Theme};
use instatray::hosts::{AudioOutcome, AudioResult, Inspection};
use instatray::lang::t;
use instatray::names;
use slint::{CloseRequestResponse, ComponentHandle};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

type Answer = Box<dyn FnOnce(&Actions)>;

struct State {
    job: Job,
    /// What the back answered about the file (None: still asking).
    shown: Option<Inspection>,
    /// The last "Extraer", None until it answers.
    sound: Option<AudioResult>,
    extracting: bool,
    /// Counts the downloads shown: answers about an earlier one are dropped.
    generation: u64,
    answer: Option<Answer>,
}

pub struct Actions {
    pub ui: ActionsWindow,
    remote: Arc<Remote>,
    st: RefCell<State>,
    pub on_close: RefCell<Rc<dyn Fn()>>,
}

thread_local! {
    static CURRENT: RefCell<Option<Rc<Actions>>> = const { RefCell::new(None) };
}

pub fn with(f: impl FnOnce(&Rc<Actions>)) {
    if let Some(a) = CURRENT.with(|c| c.borrow().clone()) {
        f(&a);
    }
}

pub fn forget() {
    CURRENT.with(|c| *c.borrow_mut() = None);
}

pub fn is_open() -> bool {
    CURRENT.with(|c| c.borrow().is_some())
}

impl Actions {
    /// Builds the window for a download (not shown); None when the back doesn't list it any more.
    pub fn new(remote: &Arc<Remote>, job: u64) -> Option<Result<Rc<Actions>, slint::PlatformError>> {
        let job = remote.mirror.lock().unwrap().job(job).cloned()?;
        let ui = match ActionsWindow::new() {
            Ok(ui) => ui,
            Err(e) => return Some(Err(e)),
        };
        theme::install(&ui.global::<Theme>(), &ui.global::<Grid>(), remote.prefs().appearance());
        ui.set_app_icon(tiles::app_icon(128));
        let a = Rc::new(Actions {
            ui,
            remote: remote.clone(),
            st: RefCell::new(State { job, shown: None, sound: None, extracting: false, generation: 0, answer: None }),
            on_close: RefCell::new(Rc::new(|| {})),
        });
        a.wire();
        CURRENT.with(|c| *c.borrow_mut() = Some(a.clone()));
        remote.on_state("actions", || with(|a| a.reload()));
        a.render();
        Some(Ok(a))
    }

    fn wire(self: &Rc<Self>) {
        let ui = &self.ui;
        macro_rules! on {
            ($set:ident, |$a:ident $(, $x:ident)*| $body:expr) => {{
                let w = Rc::downgrade(self);
                ui.$set(move |$($x),*| {
                    if let Some($a) = w.upgrade() {
                        $body
                    }
                });
            }};
        }
        on!(on_watch, |a| {
            if let Some(f) = a.present_file() {
                a.remote.open(&f);
            }
        });
        on!(on_reveal, |a| {
            if let Some(f) = a.present_file() {
                a.remote.reveal(Path::new(&f));
            }
        });
        on!(on_extract, |a| a.extract());
        on!(on_redownload, |a| a.redownload());
        on!(on_delete_file, |a| a.delete_file());
        on!(on_confirm_answered, |a, yes| {
            a.ui.set_confirm_open(false);
            a.ui.invoke_focus_keys();
            let answer = a.st.borrow_mut().answer.take();
            if let (true, Some(f)) = (yes, answer) {
                f(&a);
            }
        });
        on!(on_close_window, |a| (a.on_close.borrow().clone())());
        on!(on_refit, |a| a.fit());
        let w = Rc::downgrade(self);
        self.ui.window().on_close_requested(move || {
            if let Some(a) = w.upgrade() {
                (a.on_close.borrow().clone())();
            }
            CloseRequestResponse::HideWindow
        });
    }

    /// Another download in the same window (one Acciones at a time): forgets what it knew of the last one.
    pub fn set_job(&self, job: u64) -> bool {
        let Some(j) = self.remote.mirror.lock().unwrap().job(job).cloned() else { return false };
        {
            let mut st = self.st.borrow_mut();
            let generation = st.generation + 1;
            *st = State { job: j, generation, shown: None, sound: None, extracting: false, answer: None };
        }
        self.ui.set_confirm_open(false);
        self.render();
        true
    }

    /// Asks the back about the file, shows the window.
    pub fn open(self: &Rc<Self>) {
        self.inspect();
        if let Err(e) = self.ui.show() {
            eprintln!("InstaTray front: can't show Acciones: {e}");
            return;
        }
        self.ui.invoke_focus_keys();
        self.fit();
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
                    a.fit();
                }
            });
        });
    }

    /// After each state: the row's status (it may finish meanwhile), the theme and the language.
    pub fn reload(&self) {
        let p = self.remote.prefs();
        crate::look::apply(p.language());
        self.ui.global::<Theme>().set_mode(theme::mode(p.appearance()));
        let id = self.st.borrow().job.id;
        let fresh = self.remote.mirror.lock().unwrap().job(id).cloned();
        if let Some(j) = fresh {
            self.st.borrow_mut().job = j;
        }
        self.render();
    }

    /// Everything the window says, from what is known.
    fn render(&self) {
        let st = self.st.borrow();
        let (j, i) = (&st.job, st.shown.as_ref());
        let finished = matches!(
            j.status,
            instatray::job::Status::DONE | instatray::job::Status::FAILED | instatray::job::Status::CANCELLED
        );
        let exists = i.is_some_and(|i| i.exists);
        let ui = &self.ui;
        ui.set_video_title(view::title(j).into());
        ui.set_video_tip(view::title(j).into());
        ui.set_site_text(names::label(&j.link).into());
        ui.set_reveal_text(t(view::reveal_label(cfg!(windows))).into());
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
        ui.set_can_watch(exists);
        ui.set_can_delete(exists && finished);
        ui.set_can_extract(exists && finished && !st.extracting);
        ui.set_sound_help(
            if st.extracting { t("Extrayendo el sonido…") } else { av::sound_text(st.sound.as_ref()) }.into(),
        );
        let sound_tip = st.sound.as_ref().and_then(|r| r.file.as_ref()).map(|f| f.to_string_lossy().into_owned());
        ui.set_sound_tip(sound_tip.unwrap_or_default().into());
        ui.set_can_redownload(finished && i.is_some_and(Inspection::can_redownload));
        ui.set_redownload_help(av::redownload_reason(i, finished).into());
    }

    /// The file, when the back said it is there.
    fn present_file(&self) -> Option<String> {
        let st = self.st.borrow();
        st.shown.as_ref().filter(|i| i.exists).and_then(|i| i.file.as_ref()).map(|f| f.to_string_lossy().into_owned())
    }

    /// A second click, with the audio already there, shows it in its folder.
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
                if r.outcome == AudioOutcome::ALREADY_THERE {
                    if let Some(f) = &r.file {
                        a.remote.reveal(f);
                    }
                }
                {
                    let mut st = a.st.borrow_mut();
                    st.extracting = false;
                    st.sound = Some(r);
                }
                a.render();
                a.fit();
            });
        });
    }

    fn redownload(&self) {
        let (name, id) = {
            let st = self.st.borrow();
            let Some(i) = st.shown.as_ref().filter(|i| i.can_redownload()) else { return };
            let name = i.file.as_ref().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned());
            (name.unwrap_or_default(), st.job.id)
        };
        let question = view::question(
            t("¿Borrar el archivo y volver a bajarlo?"),
            &name,
            t("Se borra para siempre (no va a la Papelera) y se baja otra vez con la calidad de Ajustes."),
        );
        self.confirm(
            question,
            Box::new(move |a| {
                a.remote.redownload(id);
                (a.on_close.borrow().clone())();
            }),
        );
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
        self.confirm(
            question,
            Box::new(move |a| {
                a.remote.delete_files(id);
                a.inspect();
            }),
        );
    }

    /// Both questions here delete files: Enter answers No.
    fn confirm(&self, question: crate::Question, on_yes: Answer) {
        self.st.borrow_mut().answer = Some(on_yes);
        self.ui.set_confirm_question(question);
        self.ui.set_confirm_yes_default(false);
        self.ui.set_confirm_open(true);
    }

    pub fn fit(&self) {
        if !self.ui.window().is_visible() {
            return;
        }
        let ui = self.ui.as_weak();
        placement::fit(self.ui.window(), self.ui.get_fit_height(), 614.0, move |cap| {
            if let Some(ui) = ui.upgrade() {
                ui.set_height_cap(cap);
            }
        });
    }
}
