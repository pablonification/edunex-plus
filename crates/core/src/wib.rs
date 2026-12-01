//! ITB's days and weeks, in Western Indonesian Time whatever the computer's zone: `wibDay` in
//! `src/core/course-meetings.ts`, `dayStart` and `weekStart` in `src/core/schedule.ts`.

use crate::js;

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 24.0 * HOUR;
const WIB: f64 = 7.0 * HOUR;

/// The WIB day holding `ms`, as "YYYY-MM-DD".
pub fn wib_day(ms: f64) -> String {
    let days = ((ms + WIB) / DAY).floor() as i64;
    let (y, m, d) = js::civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The moment a WIB day ("YYYY-MM-DD") starts: `Date.parse(`${day}T00:00:00+07:00`)`; NaN for a malformed day.
pub fn day_start(day: &str) -> f64 {
    let n = |r: std::ops::Range<usize>| day.get(r).map_or(f64::NAN, js::number);
    if day.len() != 10 || day.as_bytes()[4] != b'-' || day.as_bytes()[7] != b'-' {
        return f64::NAN;
    }
    js::date_utc(n(0..4), n(5..7) - 1.0, n(8..10), 0.0, 0.0, 0.0) - WIB
}

/// The day `n` days after `day`.
fn add_days(day: &str, n: i64) -> String {
    wib_day(day_start(day) + n as f64 * DAY + 12.0 * HOUR)
}

/// The Monday of the week holding that day (ITB's weeks start on Monday).
pub fn week_start(day: &str) -> String {
    let days = ((day_start(day) + WIB) / DAY).floor() as i64;
    // 1970-01-01 was a Thursday: 0 Monday … 6 Sunday.
    let monday_index = (days + 3).rem_euclid(7);
    add_days(day, -monday_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wib(iso: &str) -> f64 {
        let n = |r: std::ops::Range<usize>| js::number(&iso[r]);
        js::date_utc(
            n(0..4),
            n(5..7) - 1.0,
            n(8..10),
            n(11..13),
            n(14..16),
            n(17..19),
        ) - WIB
    }

    #[test]
    fn days_are_wib_days() {
        assert_eq!(wib_day(wib("2026-10-11T23:30:00")), "2026-10-11");
        assert_eq!(wib_day(wib("2026-10-12T00:30:00")), "2026-10-12");
        assert_eq!(day_start("2026-10-12"), wib("2026-10-12T00:00:00"));
        assert!(day_start("nope").is_nan());
    }

    #[test]
    fn weeks_start_on_monday() {
        assert_eq!(week_start("2026-10-08"), "2026-10-05");
        assert_eq!(week_start("2026-10-11"), "2026-10-05");
        assert_eq!(week_start("2026-10-12"), "2026-10-12");
    }
}
