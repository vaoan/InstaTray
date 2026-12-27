//! The front's copy of the back's state (PROTOCOL.md, "state"): the rows by id (only changed rows travel), the
//! queue and the finished list, the notice, the back's answer to the window's filter. Kept by `Remote`, read by the
//! windows through `Remote::with_mirror`.

use instatray_shared::job::{Notice, Row};
use instatray_shared::prefs::{key, Props};
use instatray_shared::query::QueryResult;
use instatray_shared::wire::{self, Obj};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// The front's copy of the back's state.
#[derive(Default)]
pub struct Mirror {
    pub jobs: HashMap<u64, Row>,
    /// Downloading first, then waiting, in order.
    pub queue: Vec<u64>,
    /// Newest first.
    pub finished: Vec<u64>,
    pub paused: bool,
    pub tools_busy: bool,
    pub notice: Option<Notice>,
    pub filtered: Option<QueryResult>,
    /// Request id of the last change made here (pause, notice, a choice): an older state doesn't undo it.
    pub(crate) changed_at: i64,
}

impl Mirror {
    /// A state reply (its request id); the choices it carries, unless a later change made here wins.
    pub fn apply(&mut self, id: i64, m: &Obj) -> Option<Props> {
        for o in wire::objects(m.get("jobs")) {
            let jid = wire::num(&o, "id", 0) as u64;
            match self.jobs.get_mut(&jid) {
                Some(j) => wire::update_job(j, &o),
                None => {
                    if let Some(j) = wire::read_job(&o) {
                        self.jobs.insert(jid, j);
                    }
                }
            }
        }
        self.queue = wire::ids(m.get("queue"));
        self.finished = wire::ids(m.get("finished"));
        let present: HashSet<u64> = self.queue.iter().chain(&self.finished).copied().collect();
        self.jobs.retain(|id, _| present.contains(id));
        self.queue.retain(|id| self.jobs.contains_key(id));
        self.finished.retain(|id| self.jobs.contains_key(id));
        self.tools_busy = wire::boolean(m, "toolsBusy", false);
        if let Some(f) = m.get("filtered").and_then(Value::as_object) {
            self.filtered = Some(wire::read_filtered(f));
        }
        if id < self.changed_at {
            return None;
        }
        self.paused = wire::boolean(m, key::PAUSED, false);
        self.notice = wire::read_notice(m.get("notice"));
        let props = wire::object(m.get("prefs"));
        Some(props.into_iter().filter_map(|(k, v)| Some((k, wire::setting_text(&v)?))).collect())
    }

    pub fn job(&self, id: u64) -> Option<&Row> {
        self.jobs.get(&id)
    }

    /// The row of a link (tests and checks name rows by key; the window by id).
    pub fn by_key(&self, key: &str) -> Option<&Row> {
        self.jobs.values().find(|j| j.link.key == key)
    }

    pub fn queue_jobs(&self) -> Vec<&Row> {
        self.queue.iter().filter_map(|id| self.jobs.get(id)).collect()
    }

    pub fn finished_jobs(&self) -> Vec<&Row> {
        self.finished.iter().filter_map(|id| self.jobs.get(id)).collect()
    }

    /// The rows the back's filter keeps, in its order (nothing until it answered one).
    pub fn shown(&self) -> Vec<&Row> {
        self.filtered.as_ref().map(|f| f.shown.iter().filter_map(|id| self.jobs.get(id)).collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_shared::query::Request;
    use serde_json::json;

    #[test]
    fn mirror_keeps_rows_and_local_changes() {
        let state = crate::preview::fixture_state(&Request::default(), &crate::preview::Fixture::default());
        let mut m = Mirror::default();
        assert!(m.apply(1, &state).is_some());
        assert_eq!(m.jobs.len(), 5);
        // only changed rows travel; rows in neither list go
        let mut next = state.clone();
        next.insert("jobs".into(), json!([]));
        let keep: Vec<u64> = m.queue.clone();
        next.insert("finished".into(), json!([]));
        m.changed_at = 5;
        assert!(m.apply(3, &next).is_none(), "older than a local change");
        assert_eq!(m.jobs.len(), keep.len());
        assert!(m.apply(6, &next).is_some());
    }
}
