//! Clock helpers: epoch milliseconds (what jobs.tsv and the channel use), local dates and local-time text.
//! Local = the system's time zone (`jiff`: the zone database of macOS, a bundled copy on Windows).

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use std::time::{SystemTime, UNIX_EPOCH};

/// What a date that cannot be computed falls back to (an instant out of range).
const EPOCH_DAY: Date = jiff::civil::date(1970, 1, 1);

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// The system's time zone (cached by jiff, which notices a change of zone).
pub fn local_zone() -> TimeZone {
    TimeZone::system()
}

/// "2026-12-26 03:54:00", local time (the log's stamp).
pub fn local_stamp() -> String {
    ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S").to_string()
}

/// The comment line Java's Properties.store writes ("Sat Dec 26 02:50:08 GMT-05:00 2026"); only informative.
pub fn properties_stamp() -> String {
    ZonedDateTime::now().strftime("%a %b %d %H:%M:%S GMT%:z %Y").to_string()
}

/// The date of an epoch-ms instant in `zone`.
pub fn date_in(ms: i64, zone: &TimeZone) -> Date {
    Timestamp::from_millisecond(ms).map_or(EPOCH_DAY, |t| t.to_zoned_datetime(zone.clone()).date())
}

/// The local date of an epoch-ms instant.
pub fn local_date(ms: i64) -> Date {
    date_in(ms, &local_zone())
}

/// Epoch ms of the first instant of `day` in `zone`: its midnight, or the end of a summer-time gap that skips it.
pub fn start_of_day(day: Date, zone: &TimeZone) -> Option<i64> {
    day.to_zoned_datetime(zone.clone()).ok().map(|z| z.timestamp().as_millisecond())
}

/// "20261220" (yt-dlp's `upload_date`) as a date; anything else is None.
pub fn parse_yyyymmdd(text: &str) -> Option<Date> {
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Date::strptime("%Y%m%d", text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use jiff::tz;

    fn bogota() -> TimeZone {
        TimeZone::fixed(tz::offset(-5)) // America/Bogota: no summer time
    }

    fn ms(zone: &TimeZone, d: Date, h: i8, m: i8) -> i64 {
        d.at(h, m, 0, 0).to_zoned_datetime(zone.clone()).unwrap().timestamp().as_millisecond()
    }

    #[test]
    fn dates_follow_the_zone() {
        let at = ms(&bogota(), date(2026, 12, 26), 21, 30); // 02:30 UTC on the 27th
        assert_eq!(date_in(at, &bogota()), date(2026, 12, 26));
        assert_eq!(date_in(at, &TimeZone::UTC), date(2026, 12, 27));
        assert_eq!(date_in(at, &TimeZone::fixed(tz::offset(9))), date(2026, 12, 27));
        assert_eq!(date_in(0, &TimeZone::UTC), EPOCH_DAY);
        assert_eq!(date_in(i64::MAX, &TimeZone::UTC), EPOCH_DAY, "out of range");
        assert_eq!(start_of_day(date(2026, 12, 26), &bogota()), Some(1_798_261_200_000));
        assert_eq!(start_of_day(date(2026, 12, 26), &TimeZone::UTC), Some(1_798_243_200_000));
    }

    #[test]
    fn a_day_that_skips_midnight_starts_after_the_gap() {
        // Chile's old rule: clocks jump from 00:00 to 01:00 on the first Sunday of September
        let santiago = TimeZone::posix("<-04>4<-03>,M9.1.0/0,M4.1.0/0").unwrap();
        let day = date(2026, 9, 6);
        assert_eq!(start_of_day(day, &santiago), Some(ms(&TimeZone::fixed(tz::offset(-3)), day, 1, 0)));
        assert_eq!(
            start_of_day(date(2026, 9, 5), &santiago),
            Some(ms(&TimeZone::fixed(tz::offset(-4)), date(2026, 9, 5), 0, 0))
        );
    }

    #[test]
    fn upload_dates() {
        assert_eq!(parse_yyyymmdd("20261220"), Some(date(2026, 12, 20)));
        assert_eq!(parse_yyyymmdd("19991231"), Some(date(1999, 12, 31)));
        for bad in ["", "-", "x", "2026122", "202612201", "2026-12-20", "20261340", "20260230", " 2026122", "+2026122"]
        {
            assert_eq!(parse_yyyymmdd(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn stamps_have_their_shape() {
        let log = local_stamp();
        assert_eq!(log.len(), 19, "{log}");
        assert_eq!((&log[4..5], &log[10..11], &log[13..14]), ("-", " ", ":"));
        let props = properties_stamp(); // "Sat Dec 26 02:50:08 GMT-05:00 2026"
        assert_eq!(props.len(), 34, "{props}");
        assert!(props[20..23].eq("GMT") && matches!(&props[23..24], "+" | "-") && &props[26..27] == ":", "{props}");
        assert!(local_date(now_ms()) > date(2026, 1, 1));
    }
}
