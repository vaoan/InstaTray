//! The JSON shapes of the back/front channel (PROTOCOL.md), back side. (Port of Wire.java.) Keep the field names
//! in step with the document: the front is written from it.

use crate::autostart;
use crate::hosts::{AudioResult, CookieRow, Inspection, Residue};
use crate::job::{JobRef, Notice};
use instatray_engine::Link;
use serde_json::{json, Map, Value};

pub const VERSION: i64 = 1;

pub type Obj = Map<String, Value>;

pub fn obj(v: Value) -> Obj {
    match v {
        Value::Object(m) => m,
        _ => Obj::new(),
    }
}

pub fn job(j: &JobRef) -> Value {
    let s = j.snapshot();
    json!({
        "id": j.id,
        "created": j.created_at,
        "site": j.link.site.name(),
        "key": j.link.key,
        "url": j.link.url,
        "status": s.status.name(),
        "percent": s.percent,
        "message": s.message,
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

pub fn link(l: &Link) -> Value {
    json!({"site": l.site.name(), "key": l.key, "url": l.url})
}

pub fn notice(n: Option<&Notice>) -> Value {
    match n {
        None => Value::Null,
        Some(n) => json!({"kind": n.kind.name(), "links": n.links.iter().map(link).collect::<Vec<_>>()}),
    }
}

pub fn inspection(i: &Inspection) -> Obj {
    obj(json!({
        "file": i.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
        "exists": i.exists,
        "fileHeight": i.file_height,
        "setting": i.setting.name(),
        "ownSetting": i.own_setting,
        "plannedHeight": i.planned_height,
        "original": i.original,
    }))
}

pub fn audio(r: &AudioResult) -> Obj {
    obj(json!({
        "outcome": r.outcome.name(),
        "file": r.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
        "codec": r.codec,
        "encoder": r.encoder,
        "tried": r.tried,
    }))
}

pub fn residue(r: &Residue) -> Obj {
    obj(json!({
        "files": r.files.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>(),
        "bytes": r.bytes,
        "folderUnreadable": r.folder_unreadable,
    }))
}

pub fn cookie_row(r: &CookieRow) -> Value {
    json!({
        "site": r.site.name(),
        "name": r.name,
        "file": r.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
        "chosen": r.chosen,
        "on": r.on,
    })
}

pub fn autostart(s: &autostart::Status) -> Obj {
    obj(json!({"state": s.state.name(), "other": s.other}))
}

// ---------------------------------------------------------------- reading requests

pub fn str_of<'a>(m: &'a Obj, key: &str) -> Option<&'a str> {
    m.get(key).and_then(Value::as_str)
}

pub fn str_or<'a>(m: &'a Obj, key: &str, fallback: &'a str) -> &'a str {
    str_of(m, key).unwrap_or(fallback)
}

pub fn num(m: &Obj, key: &str, fallback: i64) -> i64 {
    m.get(key).and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(fallback)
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
