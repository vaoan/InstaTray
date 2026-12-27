//! The JSON shapes of the back/front channel (PROTOCOL.md), each written and read here, side by side: the back
//! writes a shape with `x(…)`, the front reads it with `read_x(…)` (and the other way round for what the front
//! sends: `filter`, `hello`). Keep the field names in step with the document; each shape has a round-trip test.

use crate::job::{Filter, JobState, Notice, NoticeKind, Row, Status};
use crate::message::{Arg, Message};
use crate::ops::Event;
use crate::query::{Menus, QueryResult, Request, Sort};
use crate::replies::{
    AudioOutcome, AudioResult, AutostartState, AutostartStatus, CookieRow, Freed, Inspection, Residue,
};
use instatray_engine::{Link, Quality, Site};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

pub const VERSION: i64 = 1;

pub type Obj = Map<String, Value>;

/// The two ends' names in their hello lines.
pub const FRONT: &str = "front";
pub const BACK: &str = "back";

pub fn obj(v: Value) -> Obj {
    match v {
        Value::Object(m) => m,
        _ => Obj::new(),
    }
}

// ---------------------------------------------------------------- hello and events

/// The first line each side sends: `{"hello":"front","v":1}`, the back's answer with its `pid`.
pub fn hello(side: &str, pid: Option<u32>) -> Value {
    let mut m = obj(json!({"hello": side, "v": VERSION}));
    if let Some(pid) = pid {
        m.insert("pid".into(), pid.into());
    }
    Value::Object(m)
}

/// The protocol version of a hello line from `side`; None when the line is something else (an old one-line text
/// command, the other side's hello).
pub fn read_hello(line: &str, side: &str) -> Option<i64> {
    let Ok(Value::Object(m)) = serde_json::from_str::<Value>(line) else { return None };
    (str_of(&m, "hello") == Some(side)).then(|| num(&m, "v", 0))
}

/// `{"ev":"show"}`: what the back tells the front unasked.
pub fn event(e: Event) -> Value {
    json!({"ev": e.name()})
}

/// Some(event) for an event line (None inside: one this front doesn't know, ignored), None for a reply.
pub fn read_event(m: &Obj) -> Option<Option<Event>> {
    str_of(m, "ev").map(Event::parse)
}

// ---------------------------------------------------------------- rows

pub fn job(r: &Row) -> Value {
    let s = &r.state;
    json!({
        "id": r.id,
        "created": r.created,
        "site": r.link.site.name(),
        "key": r.link.key,
        "url": r.link.url,
        "status": s.status.name(),
        "percent": s.percent,
        "message": message(&s.message),
        "files": s.files,
        "page": s.page,
        "attempt": s.attempt,
        "title": s.title,
        "published": s.published,
        "author": s.author,
        "speed": s.speed,
        "eta": s.eta,
        "bytes": s.bytes,
        "missing": s.missing,
        "notBefore": s.not_before,
    })
}

/// A new copy of a row, or None when its site is unknown (a newer back).
pub fn read_job(m: &Obj) -> Option<Row> {
    let mut r = Row {
        id: num(m, "id", 0) as u64,
        link: read_link(m)?,
        created: num(m, "created", 0),
        state: JobState::default(),
    };
    update_job(&mut r, m);
    Some(r)
}

/// The fields that change, in place (the window keeps its selection by id).
pub fn update_job(r: &mut Row, m: &Obj) {
    let s = &mut r.state;
    if let Some(status) = Status::parse(str_or(m, "status", "QUEUED")) {
        s.status = status;
    }
    s.percent = num(m, "percent", -1) as i32;
    s.message = read_message(m.get("message"));
    s.files = strings(m, "files");
    s.page = str_or(m, "page", "").into();
    s.attempt = count(m, "attempt") as u32;
    s.title = str_or(m, "title", "").into();
    s.published = str_or(m, "published", "").into();
    s.author = str_or(m, "author", "").into();
    s.speed = str_or(m, "speed", "").into();
    s.eta = str_or(m, "eta", "").into();
    s.bytes = num(m, "bytes", -1);
    s.missing = boolean(m, "missing", false);
    s.not_before = num(m, "notBefore", 0);
}

// ---------------------------------------------------------------- messages (a row's, an install's progress)

/// A message: its template alone as a string when it has no arguments, else `{"t":template,"a":[args]}`, an
/// argument being a string (plain text), `{"p":path}` or a message as an object (`{"t":…}`, `"a"` only if any).
pub fn message(m: &Message) -> Value {
    if m.args.is_empty() {
        Value::String(m.template.clone())
    } else {
        Value::Object(message_obj(m))
    }
}

/// The object form, whatever the arguments (jobs.tsv keeps it too).
pub fn message_obj(m: &Message) -> Obj {
    let mut o = obj(json!({"t": m.template}));
    if !m.args.is_empty() {
        let args: Vec<Value> = m
            .args
            .iter()
            .map(|a| match a {
                Arg::Text(s) => Value::String(s.clone()),
                Arg::Path(p) => json!({"p": p}),
                Arg::Message(m) => Value::Object(message_obj(m)),
            })
            .collect();
        o.insert("a".into(), args.into());
    }
    o
}

/// Either form; anything else is an empty message (an argument of an unknown form: empty text, so the others keep
/// their places).
pub fn read_message(v: Option<&Value>) -> Message {
    match v {
        Some(Value::String(s)) => Message::new(s.as_str()),
        Some(Value::Object(m)) => read_message_obj(m),
        _ => Message::default(),
    }
}

fn read_message_obj(m: &Obj) -> Message {
    let args = m.get("a").and_then(Value::as_array).into_iter().flatten();
    Message {
        template: str_or(m, "t", "").into(),
        args: args
            .map(|a| match a {
                Value::String(s) => Arg::Text(s.clone()),
                Value::Object(o) if o.contains_key("p") => Arg::Path(str_or(o, "p", "").into()),
                Value::Object(o) => Arg::Message(read_message_obj(o)),
                _ => Arg::Text(String::new()),
            })
            .collect(),
    }
}

pub fn link(l: &Link) -> Value {
    json!({"site": l.site.name(), "key": l.key, "url": l.url})
}

pub fn read_link(m: &Obj) -> Option<Link> {
    Some(Link::new(site(m)?, str_or(m, "key", "").into(), str_or(m, "url", "").into()))
}

pub fn notice(n: Option<&Notice>) -> Value {
    match n {
        None => Value::Null,
        Some(n) => json!({"kind": n.kind.name(), "links": n.links.iter().map(link).collect::<Vec<_>>()}),
    }
}

/// None for null, an unknown kind or no link this front knows.
pub fn read_notice(v: Option<&Value>) -> Option<Notice> {
    let m = v?.as_object()?;
    let links: Vec<Link> = objects(m.get("links")).filter_map(|l| read_link(&l)).collect();
    if links.is_empty() {
        return None;
    }
    Some(Notice { kind: NoticeKind::parse(str_or(m, "kind", ""))?, links })
}

// ---------------------------------------------------------------- the window's filter and its answer

/// What the window chose, sent with each state ("filter").
pub fn filter(r: &Request) -> Value {
    json!({"status": r.status.name(), "text": r.text, "sort": r.sort.name(),
           "site": r.menus.site.map_or("", |s| s.name()), "author": r.menus.author})
}

pub fn read_filter(m: &Obj) -> Request {
    Request {
        status: Filter::parse(str_or(m, "status", "ALL")),
        text: str_or(m, "text", "").into(),
        sort: Sort::parse(str_or(m, "sort", "NEWEST")),
        menus: Menus { site: site(m), author: str_or(m, "author", "").into() },
    }
}

/// The answer to the window's filter (a state's "filtered"): the rows to list by id, the chips' counts, the menus.
pub fn filtered(r: &QueryResult) -> Value {
    let counts: Obj = Filter::VALUES.iter().map(|f| (f.name().into(), r.count(*f).into())).collect();
    json!({
        "shown": r.shown,
        "counts": counts,
        "sites": r.sites.iter().map(|(s, n)| json!({"site": s.name(), "count": n})).collect::<Vec<_>>(),
        "authors": r.authors.iter().map(|(a, n)| json!({"name": a, "count": n})).collect::<Vec<_>>(),
    })
}

/// Sites this front doesn't know and nameless authors are left out.
pub fn read_filtered(m: &Obj) -> QueryResult {
    let cm = object(m.get("counts"));
    QueryResult {
        shown: ids(m.get("shown")),
        counts: Filter::VALUES.iter().map(|f| (*f, count(&cm, f.name()))).collect(),
        sites: objects(m.get("sites")).filter_map(|e| Some((site(&e)?, count(&e, "count")))).collect(),
        authors: objects(m.get("authors"))
            .filter(|e| !str_or(e, "name", "").is_empty())
            .map(|e| (str_or(&e, "name", "").to_string(), count(&e, "count")))
            .collect(),
    }
}

// ---------------------------------------------------------------- Acciones, Limpiar residuos, Cookies, Inicio

pub fn inspection(i: &Inspection) -> Obj {
    obj(json!({
        "file": i.file.as_deref().map(path_text),
        "exists": i.exists,
        "fileHeight": i.file_height,
        "setting": i.setting.name(),
        "ownSetting": i.own_setting,
        "plannedHeight": i.planned_height,
        "original": i.original,
    }))
}

pub fn read_inspection(m: &Obj) -> Inspection {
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

pub fn audio(r: &AudioResult) -> Obj {
    obj(json!({
        "outcome": r.outcome.name(),
        "file": r.file.as_deref().map(path_text),
        "codec": r.codec,
        "encoder": r.encoder,
        "tried": r.tried,
    }))
}

pub fn read_audio(m: &Obj) -> AudioResult {
    AudioResult {
        outcome: AudioOutcome::parse(str_or(m, "outcome", "")).unwrap_or(AudioOutcome::FAILED),
        file: str_of(m, "file").map(PathBuf::from),
        codec: str_or(m, "codec", "").into(),
        encoder: str_or(m, "encoder", "").into(),
        tried: count(m, "tried") as u32,
    }
}

pub fn residue(r: &Residue) -> Obj {
    obj(json!({
        "files": r.files.iter().map(|p| path_text(p)).collect::<Vec<_>>(),
        "bytes": r.bytes,
        "folderUnreadable": r.folder_unreadable,
    }))
}

pub fn read_residue(m: &Obj) -> Residue {
    Residue {
        files: strings(m, "files").into_iter().map(PathBuf::from).collect(),
        bytes: count(m, "bytes") as u64,
        folder_unreadable: boolean(m, "folderUnreadable", false),
    }
}

pub fn freed(f: Freed) -> Obj {
    obj(json!({"count": f.count, "bytes": f.bytes}))
}

pub fn read_freed(m: &Obj) -> Freed {
    Freed { count: count(m, "count") as u64, bytes: count(m, "bytes") as u64 }
}

/// `{"rows":[{"site","file","chosen","on"}…]}`
pub fn cookie_rows(rows: &[CookieRow]) -> Obj {
    let rows: Vec<Value> = rows
        .iter()
        .map(|r| json!({"site": r.site.name(), "file": r.file.as_deref().map(path_text), "chosen": r.chosen, "on": r.on}))
        .collect();
    obj(json!({"rows": rows}))
}

/// Rows of sites this front doesn't know are left out.
pub fn read_cookie_rows(m: &Obj) -> Vec<CookieRow> {
    objects(m.get("rows"))
        .filter_map(|r| {
            Some(CookieRow {
                site: site(&r)?,
                file: str_of(&r, "file").map(PathBuf::from),
                chosen: boolean(&r, "chosen", false),
                on: boolean(&r, "on", true),
            })
        })
        .collect()
}

pub fn autostart(s: &AutostartStatus) -> Obj {
    obj(json!({"state": s.state.name(), "other": s.other}))
}

pub fn read_autostart(m: &Obj) -> AutostartStatus {
    let state = AutostartState::parse(str_or(m, "state", "")).unwrap_or(AutostartState::UNAVAILABLE);
    AutostartStatus { state, other: str_or(m, "other", "").into() }
}

// ---------------------------------------------------------------- field readers

pub fn str_of<'a>(m: &'a Obj, key: &str) -> Option<&'a str> {
    m.get(key).and_then(Value::as_str)
}

pub fn str_or<'a>(m: &'a Obj, key: &str, fallback: &'a str) -> &'a str {
    str_of(m, key).unwrap_or(fallback)
}

pub fn num(m: &Obj, key: &str, fallback: i64) -> i64 {
    m.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(fallback)
}

/// A count or size: never below 0, 0 when absent.
fn count(m: &Obj, key: &str) -> usize {
    num(m, key, 0).max(0) as usize
}

pub fn boolean(m: &Obj, key: &str, fallback: bool) -> bool {
    m.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

pub fn strings(m: &Obj, key: &str) -> Vec<String> {
    m.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

/// The "site" field as a `Site` (None: absent or unknown).
fn site(m: &Obj) -> Option<Site> {
    Site::from_name(str_of(m, "site")?)
}

/// A field that should be an object; an empty one otherwise.
pub fn object(v: Option<&Value>) -> Obj {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// The objects of a JSON list (anything else in it skipped).
pub fn objects(v: Option<&Value>) -> impl Iterator<Item = Obj> + '_ {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(|o| o.as_object().cloned())
}

/// The numbers of a JSON list of ids.
pub fn ids(v: Option<&Value>) -> Vec<u64> {
    v.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64).collect()
}

fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// A pref's value as settings.properties keeps it: a string as it is, numbers and booleans as their text, null =
/// none (`set` requests and the prefs of a `state`).
pub fn setting_text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

/// One message as it crosses the channel: its JSON on one line.
pub fn line(m: &Value) -> String {
    let mut line = m.to_string();
    line.push('\n');
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the writer wrote, as it arrives: one line of text.
    fn sent(v: &Value) -> Obj {
        obj(serde_json::from_str(&line(v)).unwrap())
    }

    #[test]
    fn settings_and_lines() {
        assert_eq!(setting_text(&json!("a b")).as_deref(), Some("a b"));
        assert_eq!(setting_text(&json!(true)).as_deref(), Some("true"));
        assert_eq!(setting_text(&json!(30)).as_deref(), Some("30"));
        assert_eq!(setting_text(&Value::Null), None);
        assert_eq!(line(&json!({"op": "x", "s": "a\nb"})), "{\"op\":\"x\",\"s\":\"a\\nb\"}\n");
    }

    #[test]
    fn names_read_back() {
        // what crosses the channel by name: every value is read back as itself
        for o in AudioOutcome::VALUES {
            assert_eq!(AudioOutcome::parse(o.name()), Some(o));
        }
        for s in AutostartState::VALUES {
            assert_eq!(AutostartState::parse(s.name()), Some(s));
        }
        for k in NoticeKind::VALUES {
            assert_eq!(NoticeKind::parse(k.name()), Some(k));
        }
        assert_eq!((AudioOutcome::parse("x"), AutostartState::parse(""), NoticeKind::parse("NEW")), (None, None, None));
    }

    #[test]
    fn hello_and_events() {
        let front = line(&hello(FRONT, None));
        assert_eq!(front, "{\"hello\":\"front\",\"v\":1}\n");
        assert_eq!(read_hello(&front, FRONT), Some(VERSION));
        assert_eq!(read_hello(&line(&hello(BACK, Some(7))), BACK), Some(VERSION));
        assert_eq!(read_hello(&front, BACK), None);
        assert_eq!(read_hello(r#"{"hello":"front"}"#, FRONT), Some(0));
        assert_eq!(read_hello("queue", FRONT), None);
        assert_eq!(read_hello(r#"{"x":"front"}"#, FRONT), None);
        for e in Event::VALUES {
            assert_eq!(read_event(&sent(&event(e))), Some(Some(e)));
        }
        assert_eq!(read_event(&obj(json!({"ev": "dance"}))), Some(None));
        assert_eq!(read_event(&obj(json!({"id": 3}))), None);
    }

    #[test]
    fn rows_round_trip() {
        let mut r = Row {
            id: 17,
            link: Link::new(Site::YOUTUBE, "yt:abc".into(), "https://youtu.be/abc".into()),
            created: 5,
            state: JobState {
                status: Status::DOWNLOADING,
                percent: 45,
                message: Message::new("Guardado en %s").path(Path::new("/v/x.mp4")),
                files: vec!["/v/x.mp4".into()],
                page: "p".into(),
                attempt: 1,
                title: "Pan".into(),
                published: "20261220".into(),
                author: "horse dentist".into(),
                speed: "2.1 MB/s".into(),
                eta: "0:12".into(),
                bytes: 10,
                missing: true,
                not_before: 9,
            },
        };
        assert_eq!(read_job(&sent(&job(&r))), Some(r.clone()));
        // in place, every field from the message (absent ones back to their defaults)
        update_job(&mut r, &obj(json!({"status": "DONE", "author": "-"})));
        assert_eq!((r.status, r.author.as_str(), r.percent, r.bytes, r.missing), (Status::DONE, "-", -1, -1, false));
        assert!(read_job(&obj(json!({"id": 1, "site": "NOPE"}))).is_none());
    }

    #[test]
    fn messages_round_trip() {
        let reason = Message::new("No existe, se borró o es privado");
        let all = [
            Message::default(),
            Message::new("Cancelado"),
            Message::new("{no es json"),
            Message::new("Falló (%s). Reintento %d/%d en %s").nested(reason.clone()).arg(1).arg(2).arg("30 s"),
            Message::new("%s (tras %d reintentos)")
                .nested(Message::new("%d videos en %s").arg(3).path(Path::new("/v")))
                .arg(2),
        ];
        for m in &all {
            assert_eq!(read_message(sent(&json!({"m": message(m)})).get("m")), *m);
            assert_eq!(read_message(Some(&Value::Object(message_obj(m)))), *m);
        }
        // without arguments: the plain string, as rows carried it before
        assert_eq!(message(&reason), json!("No existe, se borró o es privado"));
        assert_eq!(
            Value::Object(message_obj(&all[3])),
            json!({"t": "Falló (%s). Reintento %d/%d en %s",
                   "a": [{"t": "No existe, se borró o es privado"}, "1", "2", "30 s"]})
        );
        assert_eq!(read_message(None), Message::default());
        assert_eq!(read_message(Some(&json!(3))), Message::default());
        let odd = read_message(Some(&json!({"t": "%s y %s", "a": [7, "b"]})));
        assert_eq!(odd.args, [Arg::Text(String::new()), Arg::Text("b".into())]);
    }

    #[test]
    fn notices_round_trip() {
        let n =
            Notice { kind: NoticeKind::ALREADY_DONE, links: vec![Link::new(Site::TIKTOK, "tt:1".into(), "u".into())] };
        let back = read_notice(sent(&json!({"n": notice(Some(&n))})).get("n")).unwrap();
        assert_eq!((back.kind, back.links), (n.kind, n.links));
        assert!(read_notice(Some(&notice(None))).is_none());
        let unknown = json!({"kind":"ALREADY_DONE","links":[{"site":"?"}]});
        assert!(read_notice(Some(&unknown)).is_none());
        assert!(read_notice(Some(&json!({"kind":"NEW","links":[{"site":"X","key":"x:1","url":"u"}]}))).is_none());
    }

    #[test]
    fn filters_round_trip() {
        let r = Request {
            status: Filter::FAILED,
            text: "insta -x".into(),
            sort: Sort::TITLE,
            menus: Menus { site: Some(Site::X), author: "a b".into() },
        };
        assert_eq!(read_filter(&sent(&filter(&r))), r);
        assert_eq!(read_filter(&sent(&filter(&Request::default()))), Request::default());
        assert_eq!(read_filter(&Obj::new()), Request::default());

        let q = QueryResult {
            shown: vec![3, 1],
            counts: Filter::VALUES.iter().map(|f| (*f, 2)).collect(),
            sites: vec![(Site::X, 2)],
            authors: vec![("a".into(), 1)],
        };
        assert_eq!(read_filtered(&sent(&filtered(&q))), q);
        let odd = read_filtered(&obj(json!({"shown":[3],"counts":{"ALL":2},
            "sites":[{"site":"?","count":1}],"authors":[{"name":"","count":4}]})));
        assert_eq!((odd.count(Filter::ALL), odd.count(Filter::DONE), odd.sites.len(), odd.authors.len()), (2, 0, 0, 0));
    }

    #[test]
    fn replies_round_trip() {
        let i = Inspection {
            file: Some("/v.mp4".into()),
            exists: true,
            file_height: 1080,
            setting: Quality::P720,
            own_setting: true,
            planned_height: 720,
            original: false,
        };
        assert_eq!(read_inspection(&sent(&Value::Object(inspection(&i)))), i);
        let a = AudioResult {
            outcome: AudioOutcome::SAVED,
            file: Some("/a.m4a".into()),
            codec: "aac".into(),
            encoder: "copy".into(),
            tried: 1,
        };
        assert_eq!(read_audio(&sent(&Value::Object(audio(&a)))), a);
        assert_eq!(read_audio(&Obj::new()).outcome, AudioOutcome::FAILED);
        let r = Residue { files: vec!["/a.part".into()], bytes: 3, folder_unreadable: true };
        assert_eq!(read_residue(&sent(&Value::Object(residue(&r)))), r);
        let f = Freed { count: 2, bytes: 9 };
        assert_eq!(read_freed(&sent(&Value::Object(freed(f)))), f);
        let rows = vec![
            CookieRow { site: Site::X, file: None, chosen: false, on: false },
            CookieRow { site: Site::YOUTUBE, file: Some("/c.txt".into()), chosen: true, on: true },
        ];
        assert_eq!(read_cookie_rows(&sent(&Value::Object(cookie_rows(&rows)))), rows);
        assert_eq!(read_cookie_rows(&obj(json!({"rows":[{"site":"?"}]}))), Vec::new());
        let s = AutostartStatus { state: AutostartState::OTHER, other: "/x".into() };
        assert_eq!(read_autostart(&sent(&Value::Object(autostart(&s)))), s);
        assert_eq!(read_autostart(&Obj::new()).state, AutostartState::UNAVAILABLE);
    }
}
