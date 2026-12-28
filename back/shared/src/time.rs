//! Clock helpers: epoch milliseconds (what jobs.tsv and the channel use), local dates and local formatting (the
//! back's two stamps are the app's time.rs, built with `format_local`).
//! Local = the system's time zone (`jiff`: the zone database of macOS, a bundled copy on Windows). jiff is used
//! here and nowhere else.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;
use std::time::{SystemTime, UNIX_EPOCH};

/// What a date that cannot be computed falls back to (an instant out of range).
const EPOCH_DAY: Date = jiff::civil::date(1970, 1, 1);

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A time zone (the search's days are local days: `query.rs`).
pub type Zone = TimeZone;

/// The system's time zone (cached by jiff, which notices a change of zone).
pub(crate) fn local_zone() -> TimeZone {
    TimeZone::system()
}

/// The date of an epoch-ms instant in `zone`.
fn date_in(ms: i64, zone: &TimeZone) -> Date {
    Timestamp::from_millisecond(ms).map_or(EPOCH_DAY, |t| t.to_zoned_datetime(zone.clone()).date())
}

/// An epoch-ms instant in local time, formatted with strftime's `fmt` ("" when out of range): the back's log and
/// settings stamps, the window's dates.
pub fn format_local(ms: i64, fmt: &str) -> String {
    Timestamp::from_millisecond(ms)
        .map_or_else(|_| String::new(), |t| t.to_zoned_datetime(local_zone()).strftime(fmt).to_string())
}

/// Epoch ms of the first instant of `day` in `zone`: its midnight, or the end of a summer-time gap that skips it.
fn start_of_day(day: Date, zone: &TimeZone) -> Option<i64> {
    day.to_zoned_datetime(zone.clone()).ok().map(|z| z.timestamp().as_millisecond())
}

/// Epoch ms of the first instant of the local day of `now` in `zone`, and of the day before ("hoy", "ayer").
pub(crate) fn day_starts(now: i64, zone: &Zone) -> (i64, i64) {
    let today = date_in(now, zone);
    let start = |d| start_of_day(d, zone).unwrap_or(now);
    (start(today), start(today.yesterday().unwrap_or(today)))
}

/// A "20261220" date formatted with strftime's `fmt` ("%d/%m/%Y" → "20/12/2026"); None when it isn't one.
pub fn format_day(yyyymmdd: &str, fmt: &str) -> Option<String> {
    parse_yyyymmdd(yyyymmdd).map(|d| d.strftime(fmt).to_string())
}

/// A zone a fixed number of hours from UTC (tests: a zone with no summer time).
#[cfg(test)]
pub(crate) fn fixed_zone(hours: i8) -> Zone {
    TimeZone::fixed(jiff::tz::offset(hours))
}

/// Epoch ms of a local time in `zone` (tests).
#[cfg(test)]
pub(crate) fn local_ms(zone: &Zone, (y, mo, d): (i16, i8, i8), (h, mi): (i8, i8)) -> i64 {
    jiff::civil::date(y, mo, d).at(h, mi, 0, 0).to_zoned_datetime(zone.clone()).unwrap().timestamp().as_millisecond()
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
    fn day_starts_and_days() {
        let at = ms(&bogota(), date(2026, 12, 26), 15, 0);
        let midnight = ms(&bogota(), date(2026, 12, 26), 0, 0);
        assert_eq!(day_starts(at, &bogota()), (midnight, midnight - 24 * 3_600_000));
        assert_eq!(local_ms(&fixed_zone(-5), (2026, 12, 26), (15, 0)), at);
        assert_eq!(format_day("20261220", "%d/%m/%Y").as_deref(), Some("20/12/2026"));
        assert_eq!(format_day("20260305", "%b %-d, %Y").as_deref(), Some("Mar 5, 2026"));
        assert_eq!((format_day("-", "%Y"), format_day("", "%Y")), (None, None));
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
    fn today_is_after_this_was_written() {
        assert!(date_in(now_ms(), &local_zone()) > date(2026, 1, 1));
        assert_eq!(format_local(now_ms(), "%Y").len(), 4);
        assert_eq!(format_local(i64::MAX, "%Y"), "", "out of range");
    }
}
