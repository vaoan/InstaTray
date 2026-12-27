//! The Acciones window's questions about one download's file (`ActionsHost`), each on a thread of its own.
//! (Port of JobFiles.java.)

use crate::audio;
use crate::cookiefiles::CookieFiles;
use crate::hosts::{ActionsHost, AudioResult, Inspection, Many, Once};
use crate::job::JobRef;
use crate::prefs::Prefs;
use crate::toolsetup;
use instatray_engine::fetch::{self, Request};
use instatray_engine::Cancel;
use instatray_engine::Engine;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub struct JobFiles {
    prefs: Arc<Prefs>,
    cookies: Arc<CookieFiles>,
}

impl JobFiles {
    pub fn new(prefs: Arc<Prefs>, cookies: Arc<CookieFiles>) -> JobFiles {
        JobFiles { prefs, cookies }
    }
}

fn first_file(job: &JobRef) -> Option<PathBuf> {
    job.state().files.first().map(PathBuf::from)
}

impl ActionsHost for JobFiles {
    fn inspect(&self, job: &JobRef, answer: Many<Inspection>) {
        let (job, prefs, cookies) = (job.clone(), self.prefs.clone(), self.cookies.clone());
        std::thread::Builder::new()
            .name("inspect".into())
            .spawn(move || {
                let site = job.link.site;
                let file = first_file(&job);
                let exists = file.as_ref().is_some_and(|f| f.is_file());
                let paths = toolsetup::locate();
                let original = site.engine() == Engine::GALLERY_DL;
                let setting = prefs.quality_for(site);
                let own_setting = prefs.site_quality(site).is_some();
                let file_height = match (&file, exists) {
                    (Some(f), true) => fetch::video_height(f, paths.ffmpeg.as_deref()) as i32,
                    _ => 0,
                };
                let first = Inspection {
                    file: file.clone(),
                    exists,
                    file_height,
                    setting,
                    own_setting,
                    planned_height: if original { 0 } else { -1 },
                    original,
                };
                answer(first.clone());
                if original {
                    return;
                }
                // what a download today would get: asks the site (cookies too, or private videos answer nothing)
                let req = Request::new(
                    job.link.clone(),
                    prefs.videos_dir(),
                    None,
                    cookies.of_link(&job.link),
                    Some(Duration::from_secs(60)),
                    setting,
                    1,
                );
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

    fn extract_audio(&self, job: &JobRef, answer: Once<AudioResult>) {
        let job = job.clone();
        std::thread::Builder::new()
            .name("extract-sound".into())
            .spawn(move || {
                let file = first_file(&job);
                let result = audio::run(
                    file.as_deref(),
                    toolsetup::find_bin("ffmpeg").as_deref(),
                    &toolsetup::tool_environment(),
                );
                crate::log::write(format!(
                    "Extract sound {}: {} {} -> {} ({}, {} tried)",
                    job.link.key,
                    result.outcome.name(),
                    result.codec,
                    result
                        .file
                        .as_ref()
                        .and_then(|f| f.file_name())
                        .map_or("-".into(), |n| n.to_string_lossy().into_owned()),
                    result.encoder,
                    result.tried
                ));
                answer(result);
            })
            .ok();
    }
}
