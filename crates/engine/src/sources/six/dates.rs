//! JavaScript's `Date.UTC` and its UTC getters, for SIX's days and WIB times: days counted from the epoch
//! with months and days that overflow into the next, as JavaScript lets them.

use crate::clock::Millis;

pub const MINUTE: Millis = 60_000;
pub const HOUR: Millis = 60 * MINUTE;
pub const DAY: Millis = 24 * HOUR;
/// Western Indonesian Time, UTC+7: SIX's times.
pub const WIB: Millis = 7 * HOUR;

/// Days since 1970-01-01 of a proleptic Gregorian date (month 1–12).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day count: (year, month 1–12, day).
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        month,
        day,
    )
}

/// `Date.UTC(year, monthIndex, day, hours, minutes, seconds)`: any of them may overflow.
pub fn utc(
    year: i64,
    month_index: i64,
    day: i64,
    hours: i64,
    minutes: i64,
    seconds: i64,
) -> Millis {
    let y = year + month_index.div_euclid(12);
    let m = month_index.rem_euclid(12) + 1;
    let days = days_from_civil(y, m, 1) + day - 1;
    days * DAY + hours * HOUR + minutes * MINUTE + seconds * 1000
}

/// A moment's UTC parts: (year, month index 0–11, day, weekday 0 = Sunday).
pub struct Parts {
    pub year: i64,
    pub month_index: i64,
    pub day: i64,
    pub weekday: i64,
}

pub fn parts(ms: Millis) -> Parts {
    let days = ms.div_euclid(DAY);
    let (year, month, day) = civil_from_days(days);
    Parts {
        year,
        month_index: month - 1,
        day,
        weekday: (days + 4).rem_euclid(7),
    }
}

/// "2026-08-24": a moment's UTC day (`toISOString().slice(0, 10)`).
pub fn iso_day(ms: Millis) -> String {
    let p = parts(ms);
    format!("{:04}-{:02}-{:02}", p.year, p.month_index + 1, p.day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_javascript_counts_dates() {
        assert_eq!(utc(1970, 0, 1, 0, 0, 0), 0);
        // Date.UTC(2026, 9, 24) and its overflows.
        assert_eq!(utc(2026, 9, 24, 0, 0, 0), 1_792_800_000_000);
        assert_eq!(utc(2026, 12, 1, 0, 0, 0), utc(2027, 0, 1, 0, 0, 0));
        assert_eq!(utc(2026, -1, 31, 0, 0, 0), utc(2025, 11, 31, 0, 0, 0));
        assert_eq!(utc(2026, 10, 31, 0, 0, 0), utc(2026, 11, 1, 0, 0, 0));
        let p = parts(utc(2026, 9, 24, 0, 0, 0));
        assert_eq!((p.year, p.month_index, p.day, p.weekday), (2026, 9, 24, 6));
        assert_eq!(iso_day(utc(2024, 1, 29, 23, 0, 0)), "2024-02-29");
    }
}
