//! The JSON shapes of the back/front channel (PROTOCOL.md), as the front reads them (port of Wire.java; the back
//! writes them in back/app/src/wire.rs). Keep the field names in step with the document: either side is written
//! from it alone. The shapes the back already has a type for (Notice, Inspection, …) are read into those types.

use instatray::autostart;
use instatray::hosts::{AudioOutcome, AudioResult, CookieRow, Inspection, Residue};
use instatray::job::{Filter, Notice, NoticeKind, Status};
use instatray::lang;
use instatray_engine::{Link, Quality, Site};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;

pub use instatray::wire::{boolean, num, str_of, str_or, strings, Obj, VERSION};

/// The front's copy of one row (port of the front half of Job.java). `id` names it in requests.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: u64,
    pub link: Link,
    pub created: i64,
    pub status: Status,
    /// 0–100, -1 unknown.
    pub percent: i32,
    /// Spanish (or the language it was made in); shown through `lang::t`.
    pub message: String,
    pub files: Vec<String>,
    /// The pasted page an embedded video came from ("" none).
    pub page: String,
    pub attempt: u32,
    pub title: String,
    /// YYYYMMDD, "" not known yet, "-" can't be known.
    pub published: String,
    /// "" not known yet, "-" the site doesn't say.
    pub author: String,
    pub speed: String,
    pub eta: String,
    /// Size of the first file, -1 unknown.
    pub bytes: i64,
    /// DONE but the file is gone.
    pub missing: bool,
    /// Epoch ms before which a waiting retry won't start.
    pub not_before: i64,
}

impl Job {
    /// A new copy of the row, or None when its site is unknown (a newer back).
    pub fn read(m: &Obj) -> Option<Job> {
        let site = site(str_of(m, "site"))?;
        let mut j = Job {
            id: num(m, "id", 0) as u64,
            link: Link::new(site, str_or(m, "key", "").into(), str_or(m, "url", "").into()),
            created: num(m, "created", 0),
            status: Status::QUEUED,
            percent: -1,
            message: String::new(),
            files: Vec::new(),
            page: String::new(),
            attempt: 0,
            title: String::new(),
            published: String::new(),
            author: String::new(),
            speed: String::new(),
            eta: String::new(),
            bytes: -1,
            missing: false,
            not_before: 0,
        };
        j.update(m);
        Some(j)
    }

    /// The fields that change, in place (the window keeps its selection by id).
    pub fn update(&mut self, m: &Obj) {
        if let Some(s) = Status::parse(str_or(m, "status", "QUEUED")) {
            self.status = s;
        }
        self.percent = num(m, "percent", -1) as i32;
        self.message = str_or(m, "message", "").into();
        self.files = strings(m, "files");
        self.page = str_or(m, "page", "").into();
        self.attempt = num(m, "attempt", 0).max(0) as u32;
        self.title = str_or(m, "title", "").into();
        self.published = str_or(m, "published", "").into();
        self.author = str_or(m, "author", "").into();
        self.speed = str_or(m, "speed", "").into();
        self.eta = str_or(m, "eta", "").into();
        self.bytes = num(m, "bytes", -1);
        self.missing = boolean(m, "missing", false);
        self.not_before = num(m, "notBefore", 0);
    }

    pub fn has_author(&self) -> bool {
        !self.author.is_empty() && self.author != "-"
    }

    pub fn has_published(&self) -> bool {
        !self.published.is_empty() && self.published != "-"
    }

    /// "Descargando 45%", "Reintento en 12 s", "Listo"… (Job.statusText; Detalles' second line).
    pub fn status_text(&self, now: i64) -> String {
        if self.status == Status::DOWNLOADING && self.percent >= 0 {
            return format!("{} {}%", lang::t(self.status.label()), self.percent);
        }
        if self.status == Status::QUEUED && self.not_before > now {
            return lang::f("Reintento en %d s", &[&((self.not_before - now) / 1000).max(1)]);
        }
        lang::t(self.status.label())
    }
}

/// The back's answer to the window's filter: which rows to list and what the chips and menus say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filtered {
    pub shown: Vec<u64>,
    pub counts: HashMap<&'static str, usize>,
    pub summary: String,
    pub sites: Vec<(Site, usize)>,
    pub authors: Vec<(String, usize)>,
}

impl Filtered {
    pub fn read(m: &Obj) -> Filtered {
        let mut counts = HashMap::new();
        let cm = obj(m.get("counts"));
        for f in Filter::VALUES {
            counts.insert(f.name(), num(&cm, f.name(), 0).max(0) as usize);
        }
        Filtered {
            shown: ids(m.get("shown")),
            counts,
            summary: str_or(m, "summary", "").into(),
            sites: objects(m.get("sites"))
                .filter_map(|e| Some((site(str_of(&e, "site"))?, num(&e, "count", 0).max(0) as usize)))
                .collect(),
            authors: objects(m.get("authors"))
                .filter(|e| !str_or(e, "name", "").is_empty())
                .map(|e| (str_or(&e, "name", "").to_string(), num(&e, "count", 0).max(0) as usize))
                .collect(),
        }
    }

    pub fn count(&self, f: Filter) -> usize {
        self.counts.get(f.name()).copied().unwrap_or(0)
    }
}

// ---------------------------------------------------------------- notice

pub fn notice(v: Option<&Value>) -> Option<Notice> {
    let m = v?.as_object()?;
    let links: Vec<Link> = objects(m.get("links")).filter_map(|l| link(&l)).collect();
    if links.is_empty() {
        return None;
    }
    let kind = match str_or(m, "kind", "") {
        "ALREADY_DONE" => NoticeKind::ALREADY_DONE,
        "COPIED_BEFORE" => NoticeKind::COPIED_BEFORE,
        _ => return None,
    };
    Some(Notice { kind, links })
}

pub fn link(m: &Obj) -> Option<Link> {
    Some(Link::new(site(str_of(m, "site"))?, str_or(m, "key", "").into(), str_or(m, "url", "").into()))
}

// ---------------------------------------------------------------- Acciones, Limpiar residuos, Cookies, Inicio

pub fn inspection(m: &Obj) -> Inspection {
    Inspection {
        file: str_of(m, "file").map(PathBuf::from),
        exists: boolean(m, "exists", false),
        file_height: num(m, "fileHeight", 0) as i32,
        setting: Quality::parse(str_or(m, "setting", "")),
        own_setting: boolean(m, "ownSetting", false),
        planned_height: num(m, "plannedHeight", 0) as i32,
        original: boolean(m, "original", false),
    }
}

pub fn audio(m: &Obj) -> AudioResult {
    use AudioOutcome::{ALREADY_THERE, FAILED, NO_AUDIO, NO_FFMPEG, NO_FILE, SAVED};
    let outcome = [SAVED, ALREADY_THERE, NO_AUDIO, NO_FFMPEG, NO_FILE, FAILED]
        .into_iter()
        .find(|o| o.name() == str_or(m, "outcome", ""))
        .unwrap_or(FAILED);
    AudioResult {
        outcome,
        file: str_of(m, "file").map(PathBuf::from),
        codec: str_or(m, "codec", "").into(),
        encoder: str_or(m, "encoder", "").into(),
        tried: num(m, "tried", 0).max(0) as u32,
    }
}

pub fn residue(m: &Obj) -> Residue {
    Residue {
        files: strings(m, "files").into_iter().map(PathBuf::from).collect(),
        bytes: num(m, "bytes", 0).max(0) as u64,
        folder_unreadable: boolean(m, "folderUnreadable", false),
    }
}

pub fn cookie_rows(m: &Obj) -> Vec<CookieRow> {
    objects(m.get("rows"))
        .filter_map(|r| {
            let site = site(str_of(&r, "site"))?;
            Some(CookieRow {
                site,
                name: str_or(&r, "name", site.label()).into(),
                file: str_of(&r, "file").map(PathBuf::from),
                chosen: boolean(&r, "chosen", false),
                on: boolean(&r, "on", true),
            })
        })
        .collect()
}

pub fn autostart(m: &Obj) -> autostart::Status {
    use autostart::State::{OFF, ON, OTHER, UNAVAILABLE};
    let state =
        [OFF, ON, OTHER, UNAVAILABLE].into_iter().find(|s| s.name() == str_or(m, "state", "")).unwrap_or(UNAVAILABLE);
    autostart::Status { state, other: str_or(m, "other", "").into() }
}

// ---------------------------------------------------------------- helpers

pub fn site(name: Option<&str>) -> Option<Site> {
    Site::from_name(name?)
}

pub fn obj(v: Option<&Value>) -> Obj {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// The objects of a JSON list (anything else in it skipped).
pub fn objects(v: Option<&Value>) -> impl Iterator<Item = Map<String, Value>> + '_ {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(|o| o.as_object().cloned())
}

/// The numbers of a JSON list of ids.
pub fn ids(v: Option<&Value>) -> Vec<u64> {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_a_row_and_updates_it() {
        let m = instatray::wire::obj(
            json!({"id":17,"created":5,"site":"YOUTUBE","key":"yt:abc","url":"https://youtu.be/abc",
            "status":"DOWNLOADING","percent":45,"message":"","files":["/v/x.mp4"],"page":"","attempt":1,"title":"Pan",
            "published":"20261220","author":"horse dentist","speed":"2.1 MB/s","eta":"0:12","bytes":-1,"missing":false,"notBefore":0}),
        );
        let mut j = Job::read(&m).unwrap();
        assert_eq!((j.id, j.status, j.percent, j.attempt), (17, Status::DOWNLOADING, 45, 1));
        assert!(j.has_author() && j.has_published());
        j.update(&instatray::wire::obj(json!({"status":"DONE","author":"-","published":"-","bytes":10})));
        assert_eq!((j.status, j.bytes, j.percent), (Status::DONE, 10, -1));
        assert!(!j.has_author() && !j.has_published());
        assert!(Job::read(&instatray::wire::obj(json!({"id":1,"site":"NOPE"}))).is_none());
    }

    #[test]
    fn reads_the_other_shapes() {
        let n = notice(Some(
            &json!({"kind":"ALREADY_DONE","links":[{"site":"TIKTOK","key":"tt:1","url":"u"},{"site":"?"}]}),
        ));
        let n = n.unwrap();
        assert_eq!((n.kind, n.links.len()), (NoticeKind::ALREADY_DONE, 1));
        assert!(notice(Some(&json!({"kind":"NEW","links":[{"site":"X","key":"x:1","url":"u"}]}))).is_none());
        assert!(notice(Some(&Value::Null)).is_none());
        let f = Filtered::read(&instatray::wire::obj(
            json!({"shown":[3,1],"counts":{"ALL":2,"FAILED":1},"summary":"s",
            "sites":[{"site":"X","count":2},{"site":"?","count":1}],"authors":[{"name":"a","count":1},{"name":"","count":4}]}),
        ));
        assert_eq!(f.shown, vec![3, 1]);
        assert_eq!((f.count(Filter::ALL), f.count(Filter::DONE)), (2, 0));
        assert_eq!(f.sites, vec![(Site::X, 2)]);
        assert_eq!(f.authors, vec![("a".to_string(), 1)]);
        let a = audio(&instatray::wire::obj(
            json!({"outcome":"SAVED","file":"/a.m4a","codec":"aac","encoder":"copy","tried":1}),
        ));
        assert_eq!(a.outcome, AudioOutcome::SAVED);
        assert_eq!(audio(&Obj::new()).outcome, AudioOutcome::FAILED);
        let i =
            inspection(&instatray::wire::obj(json!({"file":"/v.mp4","exists":true,"fileHeight":1080,"setting":"P720",
            "ownSetting":true,"plannedHeight":720,"original":false})));
        assert!(i.can_redownload());
        assert_eq!(
            autostart(&instatray::wire::obj(json!({"state":"OTHER","other":"/x"}))).state,
            autostart::State::OTHER
        );
        let rows = cookie_rows(&instatray::wire::obj(
            json!({"rows":[{"site":"X","name":"X","file":null,"chosen":false,"on":false}]}),
        ));
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].on && rows[0].file.is_none());
        let r = residue(&instatray::wire::obj(json!({"files":["/a.part"],"bytes":3,"folderUnreadable":true})));
        assert_eq!((r.files.len(), r.bytes, r.folder_unreadable), (1, 3, true));
    }
}
