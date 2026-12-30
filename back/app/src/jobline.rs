//! jobs.tsv: one TAB-separated line per job (12 columns; older 7–11-column lines still load). Only the back
//! keeps the list; queue.rs reads and writes the file. The 6th column is the message: its Spanish text when it has
//! no arguments (as every line before messages had them), else its JSON object (`wire::message_obj`, one line).

use crate::job::{Job, JobRef, Status};
use crate::message::Message;
use crate::names::one_line as clean;
use crate::wire;
use instatray_engine::{Link, Site};
use serde_json::Value;

pub fn to_line(job: &Job) -> String {
    let s = job.state();
    [
        job.created_at.to_string(),
        job.link.key.clone(),
        job.link.url.clone(),
        job.link.site.name().to_string(),
        s.status.name().to_string(),
        message_cell(&s.message),
        clean(&s.files.join("|")),
        clean(&s.page),
        clean(&s.title),
        clean(&s.published),
        clean(&s.author),
        if s.downloaded > 0 { s.downloaded.to_string() } else { String::new() },
    ]
    .join("\t")
}

/// Jobs still queued or downloading when the app quit come back as QUEUED, without their old message, and are
/// resumed.
pub fn from_line(line: &str) -> Option<JobRef> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() < 7 {
        return None;
    }
    let site = Site::from_name(f[3])?;
    let created: i64 = f[0].parse().ok()?;
    let st = Status::parse(f[4])?;
    let job = Job::new(Link::new(site, f[1].to_string(), f[2].to_string()), created);
    {
        let mut s = job.state();
        s.status = if st == Status::DOWNLOADING { Status::QUEUED } else { st };
        s.message = if s.is_finished() { read_message_cell(f[5]) } else { Message::default() };
        s.files = if f[6].is_empty() { Vec::new() } else { f[6].split('|').map(String::from).collect() };
        let optional = |i: usize| f.get(i).map_or_else(String::new, |v| (*v).to_string());
        s.page = optional(7);
        s.title = optional(8);
        s.published = optional(9);
        s.author = optional(10);
        s.downloaded = if s.status == Status::DONE { optional(11).parse().unwrap_or(0) } else { 0 };
    }
    Some(job)
}

/// The template alone when it has no arguments and can't be taken for JSON; the object otherwise.
fn message_cell(m: &Message) -> String {
    if m.args.is_empty() && !m.template.starts_with('{') {
        clean(&m.template)
    } else {
        Value::Object(wire::message_obj(m)).to_string() // JSON escapes tabs and newlines
    }
}

/// A JSON message object, else a message saved as words (older lines; `Message::text` translates whole entries).
fn read_message_cell(cell: &str) -> Message {
    match serde_json::from_str::<Value>(cell) {
        Ok(v @ Value::Object(_)) if cell.starts_with('{') => wire::read_message(Some(&v)),
        _ => Message::new(cell),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsv_round_trip_and_old_lines() {
        let line = "1700000000000\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tDONE\tok\t/a.mp4|/b.mp4\t\tPan casero\t20261220\thorse dentist\t1700000500000";
        let j = from_line(line).unwrap();
        assert_eq!(to_line(&j), line);
        let s = j.snapshot();
        assert_eq!(s.downloaded, 1_700_000_500_000);
        // 11 columns (before the download time): not known
        let line = &line[..line.rfind('\t').unwrap()];
        let eleven = from_line(line).unwrap();
        assert_eq!(eleven.snapshot().downloaded, 0);
        assert_eq!(to_line(&eleven), format!("{line}\t"));
        assert_eq!(s.files, vec!["/a.mp4", "/b.mp4"]);
        assert!(s.has_published());
        assert!(s.has_author() && s.author == "horse dentist");
        // 10 columns (before the author): not known yet
        let ten = from_line(&line[..line.rfind('\t').unwrap()]).unwrap().snapshot();
        assert!(ten.author.is_empty() && !ten.has_author() && ten.has_published());
        let old = from_line("1\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tDOWNLOADING\tx\t").unwrap();
        let s = old.snapshot();
        assert_eq!(s.status, Status::QUEUED);
        assert!(s.message.is_empty());
        assert!(s.files.is_empty() && s.title.is_empty() && s.published.is_empty());
        assert!(from_line("1\ta\tb\tNOPE\tDONE\t\t").is_none());
        assert!(from_line("short").is_none());
        // 8 columns (before the title): the pasted page
        let eight =
            from_line("1\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tDONE\t\t/v/a.mp4\thttps://page.example/x").unwrap();
        assert_eq!(eight.snapshot().page, "https://page.example/x");
        assert_eq!(eight.snapshot().title, "");
        let j2 = from_line(line).unwrap();
        assert_ne!(j.id, j2.id);
    }

    #[test]
    fn messages_with_arguments_and_old_ones() {
        let base = "1\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tFAILED\t";
        let j = from_line(&format!("{base}No existe, se borró o es privado\t")).unwrap();
        assert!(j.snapshot().message.is("No existe, se borró o es privado"));
        // saved in English by an older version: still a plain text, translated as a whole entry
        let en = from_line(&format!("{base}It doesn't exist, was deleted or is private\t")).unwrap();
        assert_eq!(en.snapshot().message.text_in(false), "No existe, se borró o es privado");
        let old = from_line(&format!("{base}Guardado en Documentos/Videos/a.mp4\t")).unwrap();
        assert_eq!(old.snapshot().message.text_in(true), "Guardado en Documentos/Videos/a.mp4");

        let reason = Message::new("No existe, se borró o es privado");
        for m in [
            Message::new("%s (tras %d reintentos)").nested(reason).arg(2),
            Message::new("Guardado en %s").path(std::path::Path::new("/v/a\tb.mp4")),
            Message::new("{raro}"),
            Message::new("{\"t\":\"x\"} solo texto"),
        ] {
            j.state().message = m.clone();
            let line = to_line(&j);
            assert_eq!(line.split('\t').count(), 12, "{line}");
            assert_eq!(from_line(&line).unwrap().snapshot().message, m);
        }
        assert!(to_line(&j).contains("\t{\"t\":"));
    }

    #[test]
    fn tabs_and_newlines_become_spaces() {
        let j = Job::new(Link::new(Site::YOUTUBE, "yt:a".into(), "https://youtu.be/a".into()), 5);
        j.state().title = "a\tb\nc".into();
        assert!(to_line(&j).ends_with("\ta b c\t\t\t"));
    }
}
