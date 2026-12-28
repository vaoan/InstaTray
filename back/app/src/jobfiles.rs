//! The questions about one download's file (`ActionsHost`: Acciones', the downloads window's thumbnails), each on
//! a thread of its own.
//! (Port of JobFiles.java.)

use crate::audio;
use crate::cookiefiles::CookieFiles;
use crate::hosts::{answer, ActionsHost, Many, Once};
use crate::job::{self, JobRef};
use crate::names;
use crate::prefs::{BackPrefs, Prefs};
use crate::replies::{AudioResult, Inspection};
use crate::thumbs::Thumbs;
use crate::toolsetup;
use instatray_engine::fetch;
use instatray_engine::Cancel;
use std::sync::Arc;
use std::time::Duration;

/// The longest the site may take to say what a download today would get.
const PLANNED_TIMEOUT: Duration = Duration::from_secs(60);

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

impl ActionsHost for JobFiles {
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>) {
        let (job, prefs, cookies) = (job.clone(), self.prefs.clone(), self.cookies.clone());
        std::thread::Builder::new()
            .name("inspect".into())
            .spawn(move || {
                let site = job.link.site;
                let file = job.first_file();
                let exists = file.as_ref().is_some_and(|f| f.is_file());
                let paths = toolsetup::locate();
                let original = job::keeps_originals(site);
                let setting = prefs.quality_for(site);
                let own_setting = prefs.site_quality(site).is_some();
                let file_height = match (&file, exists) {
                    (Some(f), true) => {
                        fetch::video_height(f, paths.ffmpeg.as_deref(), &Cancel::new()).map_or(0, |h| h as i32)
                    }
                    _ => 0,
                };
                let first = Inspection {
                    file: file.clone(),
                    exists,
                    file_height,
                    setting,
                    own_setting,
                    planned_height: if original { 0 } else { Inspection::ASKING },
                    original,
                };
                answer(first.clone());
                if original {
                    return;
                }
                // what a download today would get: asks the site (cookies too, or private videos answer nothing)
                let req = cookies.probe_request(&job.link, PLANNED_TIMEOUT, setting);
                let planned = fetch::planned_height(&req, &paths, &Cancel::new()).map_or(0, |h| h as i32);
                crate::log::write(format!(
                    "Inspect {}: file {file_height}p, setting {}, today {planned}p",
                    job.link.key,
                    setting.label()
                ));
                answer(Inspection { planned_height: planned, ..first });
            })
            .ok();
    }

    fn extract_audio(&self, job: &JobRef, to: Once<AudioResult>) {
        let job = job.clone();
        answer(
            move || {
                let result = audio::run(
                    job.first_file().as_deref(),
                    toolsetup::locate().ffmpeg.as_deref(),
                    &toolsetup::tool_environment(),
                );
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

    fn thumbnail(&self, job: &JobRef, to: Once<Option<Vec<u8>>>) {
        let (job, thumbs) = (job.clone(), self.thumbs.clone());
        answer(
            move || {
                let file = job.first_file()?;
                thumbs.of(&file, toolsetup::locate().ffmpeg.as_deref(), &toolsetup::tool_environment())
            },
            to,
        );
    }
}
