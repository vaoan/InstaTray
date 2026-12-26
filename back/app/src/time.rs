//! Clock helpers: epoch milliseconds (what jobs.tsv and the channel use) and local-time text.

use chrono::{Local, TimeZone};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// "2026-12-26 03:54:00", local time (the log's stamp).
pub fn local_stamp() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// The comment line Java's Properties.store writes ("Sat Dec 26 02:50:08 GMT-05:00 2026"); only informative.
pub fn properties_stamp() -> String {
    Local::now().format("%a %b %d %H:%M:%S GMT%:z %Y").to_string()
}

/// The local date of an epoch-ms instant.
pub fn local_date(ms: i64) -> chrono::NaiveDate {
    Local.timestamp_millis_opt(ms).single().map(|d| d.date_naive()).unwrap_or_default()
}
