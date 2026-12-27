//! jobs.tsv: one TAB-separated line per job (11 columns; older 7–10-column lines still load). Only the back
//! keeps the list; queue.rs reads and writes the file.

use crate::job::{Job, JobRef, Status};
use instatray_engine::{Link, Site};

pub fn to_line(job: &Job) -> String {
    let s = job.state();
    [
        job.created_at.to_string(),
        job.link.key.clone(),
        job.link.url.clone(),
        job.link.site.name().to_string(),
        s.status.name().to_string(),
        clean(&s.message),
        clean(&s.files.join("|")),
        clean(&s.page),
        clean(&s.title),
        clean(&s.published),
        clean(&s.author),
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
        s.message = if s.is_finished() { f[5].to_string() } else { String::new() };
        s.files = if f[6].is_empty() { Vec::new() } else { f[6].split('|').map(String::from).collect() };
        let optional = |i: usize| f.get(i).map(|v| (*v).to_string()).unwrap_or_default();
        s.page = optional(7);
        s.title = optional(8);
        s.published = optional(9);
        s.author = optional(10);
    }
    Some(job)
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tsv_round_trip_and_old_lines() {
        let line = "1700000000000\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tDONE\tok\t/a.mp4|/b.mp4\t\tPan casero\t20261220\thorse dentist";
        let j = from_line(line).unwrap();
        assert_eq!(to_line(&j), line);
        let s = j.snapshot();
        assert_eq!(s.files, vec!["/a.mp4", "/b.mp4"]);
        assert!(s.has_published());
        assert!(s.has_author() && s.author == "horse dentist");
        // 10 columns (before the author): not known yet
        let ten = from_line(&line[..line.rfind('\t').unwrap()]).unwrap().snapshot();
        assert!(ten.author.is_empty() && !ten.has_author() && ten.has_published());
        let old = from_line("1\tyt:abc\thttps://youtu.be/abc\tYOUTUBE\tDOWNLOADING\tx\t").unwrap();
        let s = old.snapshot();
        assert_eq!(s.status, Status::QUEUED);
        assert_eq!(s.message, "");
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
    fn tabs_and_newlines_become_spaces() {
        let j = Job::new(Link::new(Site::YOUTUBE, "yt:a".into(), "https://youtu.be/a".into()), 5);
        j.state().title = "a\tb\nc".into();
        assert!(to_line(&j).ends_with("\ta b c\t\t"));
    }
}
