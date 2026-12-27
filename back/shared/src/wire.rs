//! The JSON shapes of the back/front channel (PROTOCOL.md): the back writes them with these functions, the front
//! reads them with the same field helpers (`str_of`, `num`…; the window's wire.rs). Keep the field names in step
//! with the document.

use crate::job::{Filter, JobRef, Notice};
use crate::query::QueryResult;
use crate::replies::{AudioResult, AutostartStatus, CookieRow, Freed, Inspection, Residue};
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

/// The answer to the window's filter (a state's "filtered"): the rows to list by id, the chips' counts, the menus.
pub fn filtered(r: &QueryResult) -> Value {
    let counts: Obj =
        Filter::VALUES.iter().map(|f| (f.name().into(), r.counts.get(f).copied().unwrap_or(0).into())).collect();
    json!({
        "shown": r.shown.iter().map(|j| j.id).collect::<Vec<_>>(),
        "counts": counts,
        "sites": r.sites.iter().map(|(s, n)| json!({"site": s.name(), "count": n})).collect::<Vec<_>>(),
        "authors": r.authors.iter().map(|(a, n)| json!({"name": a, "count": n})).collect::<Vec<_>>(),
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

pub fn freed(f: Freed) -> Obj {
    obj(json!({"count": f.count, "bytes": f.bytes}))
}

pub fn cookie_row(r: &CookieRow) -> Value {
    json!({
        "site": r.site.name(),
        "file": r.file.as_ref().map(|f| f.to_string_lossy().into_owned()),
        "chosen": r.chosen,
        "on": r.on,
    })
}

pub fn autostart(s: &AutostartStatus) -> Obj {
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
        use crate::job::NoticeKind;
        use crate::replies::{AudioOutcome, AutostartState};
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
}
