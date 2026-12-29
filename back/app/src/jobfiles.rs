//! The questions about one download's file (`ActionsHost`: Acciones', the downloads window's thumbnails), each on
//! a thread of its own.

use crate::audio;
use crate::cookiefiles::CookieFiles;
use crate::hosts::{answer, ActionsHost, Many, Reply};
use crate::job::{self, JobRef};
use crate::names;
use crate::prefs::{BackPrefs, Prefs};
use crate::replies::{AudioResult, Inspection};
use crate::thumbs::Thumbs;
use crate::toolsetup::{self, Located};
use instatray_engine::{fetch, Cancel, Tools};
use std::sync::Arc;

pub struct JobFiles {
    prefs: Arc<Prefs>,
    cookies: Arc<CookieFiles>,
    thumbs: Arc<Thumbs>,
}

impl JobFiles {
    pub fn new(prefs: Arc<Prefs>, cookies: Arc<CookieFiles>, thumbs: Thumbs) -> JobFiles {
        JobFiles { prefs, cookies, thumbs: Arc::new(thumbs) }
    }
}

/// Acciones' look at a row's file: first what the file is (`answer` at once), then, for sites that are asked, the
/// height a download today would get (asks the site, with cookies too, or private videos answer nothing).
fn inspect(job: &JobRef, prefs: &Prefs, cookies: &CookieFiles, paths: &Located, answer: &dyn Fn(Inspection)) {
    let site = job.link.site;
    let file = job.first_file();
    let exists = file.as_ref().is_some_and(|f| f.is_file());
    let original = job::keeps_originals(site);
    let setting = prefs.quality_for(site);
    let file_height = match (&file, exists) {
        (Some(f), true) => fetch::video_height(f, paths.ffmpeg.as_deref(), &Cancel::new()).map_or(0, |h| h as i32),
        _ => 0,
    };
    let first = Inspection {
        file,
        exists,
        file_height,
        setting,
        own_setting: prefs.site_quality(site).is_some(),
        planned_height: if original { 0 } else { Inspection::ASKING },
        original,
    };
    answer(first.clone());
    if original {
        return;
    }
    let req = cookies.probe_request(&job.link, setting);
    let planned = fetch::planned_height(&req, paths, &Cancel::new()).map_or(0, |h| h as i32);
    crate::log::write(format!(
        "Inspect {}: file {file_height}p, setting {}, today {planned}p",
        job.link.key,
        setting.label()
    ));
    answer(Inspection { planned_height: planned, ..first });
}

impl ActionsHost for JobFiles {
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>) {
        let (job, prefs, cookies) = (job.clone(), self.prefs.clone(), self.cookies.clone());
        let started = std::thread::Builder::new()
            .name("inspect".into())
            .spawn(move || inspect(&job, &prefs, &cookies, &toolsetup::locate(), &*answer));
        if let Err(e) = started {
            crate::log::write(format!("ERROR starting the inspect thread: {e}"));
        }
    }

    fn extract_audio(&self, job: &JobRef, to: Reply<AudioResult>) {
        let job = job.clone();
        answer(
            move || {
                let paths = toolsetup::locate(); // one look: the program and its environment
                let result = audio::run(job.first_file().as_deref(), paths.ffmpeg.as_deref(), &paths.environment());
                crate::log::write(format!(
                    "Extract sound {}: {} {} -> {} ({}, {} tried)",
                    job.link.key,
                    result.outcome.name(),
                    result.codec,
                    result.file.as_deref().map_or_else(|| "-".into(), names::file_name),
                    result.encoder,
                    result.tried
                ));
                result
            },
            to,
        );
    }

    fn thumbnail(&self, job: &JobRef, to: Reply<Option<Vec<u8>>>) {
        let (job, thumbs) = (job.clone(), self.thumbs.clone());
        answer(
            move || {
                let file = job.first_file()?;
                let paths = toolsetup::locate(); // one look: the program and its environment
                thumbs.of(&file, paths.ffmpeg.as_deref(), &paths.environment())
            },
            to,
        );
    }
}
