//! Edunex's times in ms, as the TypeScript engine reads them: with V8's `Date.parse` on ISO text (which
//! takes day 31 in any month and moves on into the next, and an hour of 24), and `Date.UTC` (which moves
//! any field past its range into the next).

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// WIB, Edunex's own zone: UTC+7.
pub const WIB_OFFSET: i64 = 7 * HOUR;

/// Days from 1970-01-01 to the first of `month` (1-12) in `year`, the proleptic Gregorian way.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `Date.UTC(year, month - 1, day, hour, minute, second)`: fields past their range move into the next;
/// a year 0–99 is 1900 + year.
pub fn date_utc(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> i64 {
    let year = if (0..=99).contains(&year) {
        1900 + year
    } else {
        year
    };
    let month0 = month - 1;
    let ym = year + month0.div_euclid(12);
    let mn = month0.rem_euclid(12) + 1;
    let days = days_from_civil(ym, mn, 1) + day - 1;
    days * DAY + hour * HOUR + minute * MINUTE + second * 1000
}

/// A date and time as V8's ISO reading takes it: "YYYY-MM-DD", "T" or a space, "HH:MM", maybe ":SS", maybe
/// ".fraction" (any length, cut to ms), then the zone the caller found. None where V8 says NaN.
fn wall_clock(text: &str) -> Option<(i64, usize)> {
    let b = text.as_bytes();
    let digits = |from: usize, n: usize| -> Option<i64> {
        let part = b.get(from..from + n)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0, |acc, d| acc * 10 + i64::from(d - b'0')))
    };
    let year = digits(0, 4)?;
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let month = digits(5, 2)?;
    let day = digits(8, 2)?;
    if !matches!(b.get(10), Some(b'T' | b't' | b' ')) {
        return None;
    }
    let hour = digits(11, 2)?;
    if b.get(13) != Some(&b':') {
        return None;
    }
    let minute = digits(14, 2)?;
    let mut at = 16;
    let mut second = 0;
    let mut ms = 0;
    if b.get(at) == Some(&b':') {
        second = digits(at + 1, 2)?;
        at += 3;
        if b.get(at) == Some(&b'.') {
            at += 1;
            let start = at;
            while b.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            if at == start {
                return None;
            }
            let fraction = &text[start..at];
            let padded = format!("{fraction:0<3}");
            ms = padded[..3].parse().ok()?;
        }
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || minute > 59 || second > 59 {
        return None;
    }
    if hour > 24 || (hour == 24 && (minute > 0 || second > 0 || ms > 0)) {
        return None;
    }
    let local = date_utc(year, month, day, hour, minute, second) + ms;
    Some((local, at))
}

/// A zone as written after the time: "Z" or "±HH:MM" / "±HHMM", in ms east of UTC. None when it isn't one.
fn zone(text: &str) -> Option<i64> {
    if text.eq_ignore_ascii_case("z") {
        return Some(0);
    }
    let b = text.as_bytes();
    let sign = match b.first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let rest = &text[1..];
    let (hh, mm) = match rest.len() {
        5 if rest.as_bytes()[2] == b':' => (&rest[..2], &rest[3..]),
        4 => (&rest[..2], &rest[2..]),
        _ => return None,
    };
    if !hh.bytes().chain(mm.bytes()).all(|d| d.is_ascii_digit()) {
        return None;
    }
    let (h, m): (i64, i64) = (hh.parse().ok()?, mm.parse().ok()?);
    if h > 23 || m > 59 {
        return None;
    }
    Some(sign * (h * HOUR + m * MINUTE))
}

/// `Date.parse` on "date T time zone" text, or None (NaN).
pub fn parse_zoned(text: &str) -> Option<i64> {
    let (local, at) = wall_clock(text)?;
    let rest = &text[at..];
    // A lowercase "z" isn't ISO: V8 reads the rest as its own zone, Edunex's WIB where the app runs.
    let offset = if rest == "z" { WIB_OFFSET } else { zone(rest)? };
    Some(local - offset)
}

/// `new Date(ms + 7 h).toISOString().slice(0, 19).replace("T", " ")`: WIB's wall clock as Edunex's
/// filters take it ("2026-11-09 08:12:00").
pub fn wib_time(ms: i64) -> String {
    let wib = ms + WIB_OFFSET;
    let days = wib.div_euclid(DAY);
    let in_day = wib.rem_euclid(DAY);
    // civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        in_day / HOUR,
        in_day % HOUR / MINUTE,
        in_day % MINUTE / 1000
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each as V8 (Node 22) reads it.
    #[test]
    fn reads_as_date_parse_does() {
        let cases = [
            ("2026-02-30T00:00:00+07:00", Some(1_772_384_400_000)),
            ("2026-10-08T24:00:00+07:00", Some(1_791_478_800_000)),
            ("2026-10-08T23:60:00+07:00", None),
            ("2026-10-08T10:00:00.1234567+07:00", Some(1_791_428_400_123)),
            ("2026-10-08T10:00:00.1+07:00", Some(1_791_428_400_100)),
            ("2026-10-08T10:00+07:00", Some(1_791_428_400_000)),
            ("2026-10-08 10:00:00+07:00", Some(1_791_428_400_000)),
            ("2026-10-08T10:00:00+0700", Some(1_791_428_400_000)),
            ("2026-10-08T10:00:60Z", None),
            ("2026-10-08T10:00:00+24:00", None),
            ("2026-10-08T10:00:00+23:59", Some(1_791_367_260_000)),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_zoned(text), expected, "{text}");
        }
    }

    #[test]
    fn writes_wib_wall_clock() {
        assert_eq!(wib_time(1_791_421_920_000), "2026-10-08 08:12:00");
        assert_eq!(
            wib_time(1_791_421_920_999 - 86_400_000),
            "2026-10-07 08:12:00"
        );
    }

    #[test]
    fn date_utc_moves_past_ranges_on() {
        assert_eq!(
            date_utc(2026, 13, 1, 0, 0, 0),
            date_utc(2027, 1, 1, 0, 0, 0)
        );
        assert_eq!(
            date_utc(2026, 1, 32, 0, 0, 0),
            date_utc(2026, 2, 1, 0, 0, 0)
        );
    }
}
