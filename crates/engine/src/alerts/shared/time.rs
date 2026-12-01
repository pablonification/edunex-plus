//! Days and times as `src/core` writes them for alerts: WIB days ("2026-10-09", ITB's own, the same on any
//! computer) and, for text, this computer's clock ("23:59", "Kam, 8 Okt"). Copied from `core/dates.ts`,
//! `core/course-meetings.ts` (`wibDay`) and `core/schedule.ts` until `crates/core` has them.

use std::sync::Arc;

pub const MINUTE: f64 = 60_000.0;
pub const HOUR: f64 = 60.0 * MINUTE;
pub const DAY: f64 = 24.0 * HOUR;
pub const WIB: f64 = 7.0 * HOUR;

/// This computer's time zone: its offset from UTC at a moment (ms). JS reads it from the OS (`TZ`); the
/// desktop hands in the OS's, tests and the phone in Indonesia use WIB.
#[derive(Clone)]
pub struct LocalZone(Arc<dyn Fn(f64) -> f64 + Send + Sync>);

impl Default for LocalZone {
    fn default() -> Self {
        Self::fixed(WIB)
    }
}

impl std::fmt::Debug for LocalZone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LocalZone")
    }
}

impl LocalZone {
    pub fn new(offset: impl Fn(f64) -> f64 + Send + Sync + 'static) -> Self {
        Self(Arc::new(offset))
    }
    pub fn fixed(offset: f64) -> Self {
        Self::new(move |_| offset)
    }
    pub fn offset(&self, at: f64) -> f64 {
        (self.0)(at)
    }
    /// The wall clock at `at`, as if it were UTC.
    pub fn wall(&self, at: f64) -> f64 {
        at + self.offset(at)
    }
    /// The moment a wall-clock time (as if UTC) happens here; the offset an hour either side settles DST.
    pub fn moment(&self, wall: f64) -> f64 {
        let guess = wall - self.offset(wall);
        wall - self.offset(guess)
    }
}

/// Days since 1970-01-01 for a proleptic Gregorian date.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The UTC fields of a moment: (year, month 1–12, day, hour, minute, weekday 0 Sunday).
pub fn fields(ms: f64) -> (i64, i64, i64, i64, i64, i64) {
    let days = (ms / DAY).floor() as i64;
    let (y, m, d) = civil_from_days(days);
    let in_day = ms - days as f64 * DAY;
    let hour = (in_day / HOUR).floor() as i64;
    let minute = ((in_day - hour as f64 * HOUR) / MINUTE).floor() as i64;
    let weekday = (days + 4).rem_euclid(7);
    (y, m, d, hour, minute, weekday)
}

/// "2026-10-09": the day in WIB.
pub fn wib_day(ms: f64) -> String {
    let (y, m, d, ..) = fields(ms + WIB);
    format!("{y:04}-{m:02}-{d:02}")
}

/// "2026-10-09" → (2026, 10, 9); None when it isn't one.
pub fn parse_day(day: &str) -> Option<(i64, i64, i64)> {
    let b = day.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |s: &str| s.parse::<i64>().ok();
    let (y, m, d) = (num(&day[..4])?, num(&day[5..7])?, num(&day[8..])?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Date.parse refuses a day past its month's end (Feb 30).
    let days = days_from_civil(y, m, d);
    (civil_from_days(days) == (y, m, d)).then_some((y, m, d))
}

/// The start of a WIB day in ms (`Date.parse(`${day}T00:00:00+07:00`)`); NaN when it isn't a day.
pub fn day_start(day: &str) -> f64 {
    match parse_day(day) {
        Some((y, m, d)) => days_from_civil(y, m, d) as f64 * DAY - WIB,
        None => f64::NAN,
    }
}

/// The WIB day `n` days after `day`.
pub fn add_days(day: &str, n: i64) -> String {
    wib_day(day_start(day) + n as f64 * DAY + 12.0 * HOUR)
}

/// 0 Monday … 6 Sunday.
pub fn monday_index(day: &str) -> i64 {
    let (.., weekday) = fields(day_start(day) + WIB);
    (weekday + 6) % 7
}

/// The Monday of the week holding that day.
pub fn week_start(day: &str) -> String {
    add_days(day, -monday_index(day))
}

/// The weekday in WIB, 0 Sunday.
pub fn wib_weekday(ms: f64) -> i64 {
    fields(ms + WIB).5
}

/// Minutes after midnight WIB, rounded.
pub fn wib_minutes(ms: f64) -> f64 {
    (((ms + WIB) % DAY) / MINUTE).round()
}

fn two(n: i64) -> String {
    format!("{n:02}")
}

/// "23:59" on this computer's clock (`clockTime`).
pub fn clock_time(zone: &LocalZone, ms: f64) -> String {
    let (.., hour, minute, _) = fields(zone.wall(ms));
    format!("{}:{}", two(hour), two(minute))
}

const WEEKDAYS_SHORT: [[&str; 7]; 2] = [
    ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"],
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
];
/// en-GB's short September is "Sept" (CLDR, as Node's ICU writes it).
const MONTHS_SHORT: [[&str; 12]; 2] = [
    [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ],
    [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec",
    ],
];

/// "Kam, 8 Okt" (`lang` 0) or "Thu, 8 Oct" (1), on this computer's clock.
fn day_words(zone: &LocalZone, ms: f64, lang: usize) -> String {
    let (_, m, d, _, _, weekday) = fields(zone.wall(ms));
    format!(
        "{}, {} {}",
        WEEKDAYS_SHORT[lang][weekday as usize],
        d,
        MONTHS_SHORT[lang][(m - 1) as usize]
    )
}

/// `dateVars`: ("Kam, 8 Okt", "Thu, 8 Oct").
pub fn date_vars(zone: &LocalZone, ms: f64) -> (String, String) {
    (day_words(zone, ms, 0), day_words(zone, ms, 1))
}

/// The same day on this computer's clock.
pub fn same_local_day(zone: &LocalZone, a: f64, b: f64) -> bool {
    (zone.wall(a) / DAY).floor() == (zone.wall(b) / DAY).floor()
}

/// `Date.UTC(year, month - 1, day, hour - 7, minute)` checked as `course-meetings.ts`' `wib()` does: None for
/// a time or a day that doesn't exist.
pub fn wib_time(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> Option<f64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let ms = days_from_civil(year, month, 1) as f64 * DAY
        + (day - 1) as f64 * DAY
        + (hour - 7) as f64 * HOUR
        + minute as f64 * MINUTE;
    let (_, _, d, ..) = fields(ms + WIB);
    (d == day).then_some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_times_read_as_the_ts_ones() {
        // 2026-10-08T08:12:00+07:00
        let at = 1_791_335_520_000.0;
        assert_eq!(wib_day(at), "2026-10-08");
        assert_eq!(day_start("2026-10-08"), 1_791_306_000_000.0);
        assert_eq!(week_start("2026-10-08"), "2026-10-05");
        assert_eq!(clock_time(&LocalZone::default(), at), "08:12");
        assert_eq!(
            date_vars(&LocalZone::default(), at),
            ("Kam, 8 Okt".to_string(), "Thu, 8 Oct".to_string())
        );
        assert!(day_start("2026-02-30").is_nan());
        assert_eq!(wib_time(2026, 2, 30, 8, 0), None);
    }
}
