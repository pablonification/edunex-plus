//! The few JavaScript built-ins the ported code leans on, with JavaScript's exact meaning, so a reading or a
//! calculation gives the same number, date or text as the TypeScript one: `Number(text)`, `Date.UTC`,
//! `toISOString`, `String(n)`, a sort that never panics, `localeCompare` ([`locale_compare`]), `toFixed`,
//! and a text's length and slices in UTF-16 units.

use std::cmp::Ordering;

/// Whitespace as JavaScript's `trim` and `Number` skip it.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `Number(text)`: NaN where JavaScript says NaN, 0 for blank text.
pub fn number(text: &str) -> f64 {
    let text = trim(text);
    if text.is_empty() {
        return 0.0;
    }
    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let radix = |digits: &str, radix: u32| -> f64 {
        if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
            return f64::NAN;
        }
        digits.chars().fold(0.0, |n, c| {
            n * f64::from(radix) + f64::from(c.to_digit(radix).unwrap())
        })
    };
    let lower = text.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        return radix(hex, 16);
    }
    if let Some(octal) = lower.strip_prefix("0o") {
        return radix(octal, 8);
    }
    if let Some(binary) = lower.strip_prefix("0b") {
        return radix(binary, 2);
    }
    // A decimal literal: sign, digits with at most one point (some digit on either side), an exponent.
    let bytes = text.as_bytes();
    let mut at = usize::from(matches!(bytes[0], b'+' | b'-'));
    let digits = |at: &mut usize| {
        let from = *at;
        while *at < bytes.len() && bytes[*at].is_ascii_digit() {
            *at += 1;
        }
        *at - from
    };
    let mut seen = digits(&mut at);
    if at < bytes.len() && bytes[at] == b'.' {
        at += 1;
        seen += digits(&mut at);
    }
    if seen == 0 {
        return f64::NAN;
    }
    if at < bytes.len() && (bytes[at] == b'e' || bytes[at] == b'E') {
        at += 1;
        if at < bytes.len() && matches!(bytes[at], b'+' | b'-') {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return f64::NAN;
        }
    }
    if at != bytes.len() {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

const DAY_MS: f64 = 86_400_000.0;

/// Days from 1970-01-01 to the first of `month` (1-12) of `year`, any year.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date (year, month 1-12, day) of a day count since 1970-01-01.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

fn integer(n: f64) -> f64 {
    if n.is_nan() { 0.0 } else { n.trunc() }
}

/// The spec's MakeDay: a year, a month (0-based, any number) and a date (any number) as days since 1970.
pub fn make_day(year: f64, month: f64, date: f64) -> f64 {
    if !year.is_finite() || !month.is_finite() || !date.is_finite() {
        return f64::NAN;
    }
    let (year, month, date) = (integer(year), integer(month), integer(date));
    let ym = year + (month / 12.0).floor();
    if ym.abs() > 400_000.0 {
        return f64::NAN;
    }
    let mn = month.rem_euclid(12.0);
    days_from_civil(ym as i64, mn as i64 + 1, 1) as f64 + date - 1.0
}

/// The spec's MakeTime.
pub fn make_time(hour: f64, minute: f64, second: f64, ms: f64) -> f64 {
    if !hour.is_finite() || !minute.is_finite() || !second.is_finite() || !ms.is_finite() {
        return f64::NAN;
    }
    integer(hour) * 3_600_000.0
        + integer(minute) * 60_000.0
        + integer(second) * 1000.0
        + integer(ms)
}

/// The spec's TimeClip: NaN outside ±8.64e15 ms.
pub fn time_clip(time: f64) -> f64 {
    if !time.is_finite() || time.abs() > 8.64e15 {
        return f64::NAN;
    }
    integer(time) + 0.0
}

/// `Date.UTC(year, month, day, hour, minute, second)`: a year 0-99 is 1900-1999, as JavaScript reads it.
pub fn date_utc(year: f64, month: f64, day: f64, hour: f64, minute: f64, second: f64) -> f64 {
    let year = if year.is_finite() && (0.0..=99.0).contains(&integer(year)) {
        1900.0 + integer(year)
    } else {
        year
    };
    time_clip(make_day(year, month, day) * DAY_MS + make_time(hour, minute, second, 0.0))
}

/// The UTC fields of an instant: (year, month 1-12, day, hour, minute, second, ms); None for NaN.
pub fn utc_fields(ms: f64) -> Option<(i64, i64, i64, i64, i64, i64, i64)> {
    if ms.is_nan() {
        return None;
    }
    let ms = ms as i64;
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (y, mo, d) = civil_from_days(days);
    Some((
        y,
        mo,
        d,
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000,
    ))
}

/// `new Date(ms).toISOString()`; None where JavaScript throws (an invalid date).
pub fn iso_string(ms: f64) -> Option<String> {
    let (y, mo, d, h, mi, s, milli) = utc_fields(time_clip(ms))?;
    let year = if (0..=9999).contains(&y) {
        format!("{y:04}")
    } else if y < 0 {
        format!("-{:06}", -y)
    } else {
        format!("+{y:06}")
    };
    Some(format!(
        "{year}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{milli:03}Z"
    ))
}

/// `String(n)`.
pub use crate::json::number_to_string;

/// `items.sort(compare)`: stable, as JavaScript's, and never a panic whatever `compare` says (Rust's own
/// sort may stop on a comparison that isn't a total order; a NaN in JavaScript's makes one).
pub fn sort_by<T: Clone>(items: &mut [T], compare: &impl Fn(&T, &T) -> Ordering) {
    if items.len() < 2 {
        return;
    }
    let mid = items.len() / 2;
    sort_by(&mut items[..mid], compare);
    sort_by(&mut items[mid..], compare);
    let (left, right) = (items[..mid].to_vec(), items[mid..].to_vec());
    let (mut i, mut j) = (0, 0);
    for slot in items.iter_mut() {
        // The right one goes first only when it's strictly smaller: equal ones keep their order.
        let take_right =
            i == left.len() || (j < right.len() && compare(&right[j], &left[i]) == Ordering::Less);
        if take_right {
            *slot = right[j].clone();
            j += 1;
        } else {
            *slot = left[i].clone();
            i += 1;
        }
    }
}

// ------------------------------------------------------------------------------------- localeCompare

/// Where a character sorts in ICU's root collation (Node's `localeCompare` with no locale): spaces, then
/// punctuation and symbols in ICU's order, then digits, then letters with case and accents set aside;
/// `secondary` keeps the accent and `tertiary` the case (lower case first) for a tie-break.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Weight {
    primary: u32,
    secondary: u32,
    tertiary: u32,
}

/// ICU root's order of ASCII's spaces, punctuation and symbols.
const PUNCTUATION: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// A Latin letter with an accent, as its base letter and an accent rank (0: none).
fn base_letter(c: char) -> Option<(char, u32)> {
    const ACCENTED: &[(&str, char)] = &[
        ("áàâäãåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ďđ", 'd'),
        ("éèêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ĥħ", 'h'),
        ("íìîïĩīĭįı", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("óòôöõōŏőø", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşšș", 's'),
        ("ţťŧț", 't'),
        ("úùûüũūŭůűų", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
    ];
    let lower = c.to_lowercase().next().unwrap_or(c);
    if lower.is_ascii_lowercase() {
        return Some((lower, 0));
    }
    ACCENTED.iter().find_map(|(set, base)| {
        set.chars()
            .position(|a| a == lower)
            .map(|rank| (*base, rank as u32 + 1))
    })
}

fn weight(c: char) -> Weight {
    let upper = c.is_uppercase();
    if let Some(at) = PUNCTUATION.find(c) {
        return Weight {
            primary: 1 + at as u32,
            secondary: 0,
            tertiary: 0,
        };
    }
    if let Some(digit) = c.to_digit(10) {
        return Weight {
            primary: 100 + digit,
            secondary: 0,
            tertiary: 0,
        };
    }
    if let Some((base, accent)) = base_letter(c) {
        return Weight {
            primary: 200 + (base as u32 - 'a' as u32),
            secondary: accent,
            tertiary: u32::from(upper),
        };
    }
    if is_space(c) {
        return Weight {
            primary: 1,
            secondary: 0,
            tertiary: 0,
        };
    }
    // Anything else after the Latin letters, by code point (other scripts, other symbols).
    let folded = c.to_lowercase().next().unwrap_or(c);
    Weight {
        primary: 1_000 + folded as u32,
        secondary: 0,
        tertiary: u32::from(upper),
    }
}

/// `a.localeCompare(b)` as Node (ICU, root locale) orders the text the app sorts: names, titles and codes.
/// Letters compare without case or accents first; the accents, then the case (lower first), break a tie.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let wa: Vec<Weight> = a.chars().map(weight).collect();
    let wb: Vec<Weight> = b.chars().map(weight).collect();
    // Every character has one weight at each level, so a primary tie means equally long sequences below.
    let level = |pick: fn(&Weight) -> u32| wa.iter().map(pick).cmp(wb.iter().map(pick));
    level(|w| w.primary)
        .then_with(|| level(|w| w.secondary))
        .then_with(|| level(|w| w.tertiary))
}

/// `text.replace(/\s+/g, " ")`.
pub fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if is_space(c) {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// The UTF-16 length of `text` (`text.length`).
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(0, n)` by UTF-16 units (a cut surrogate pair keeps its first half's character out).
pub fn js_slice_to(text: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &text[..i];
        }
    }
    text
}

/// `x.toFixed(digits)`: the nearest decimal, a tie going to the larger one (Rust's own rounds ties to even).
pub fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return crate::json::number_to_string(x);
    }
    if x.abs() >= 1e21 {
        return crate::json::number_to_string(x);
    }
    // Exact enough: a double under 1e21 has at most 52 binary places after the point, so 60 decimal
    // places write its value exactly once it's past 2^-8; smaller values round to 0 anyway at 2 places.
    let exact = format!("{:.80}", x.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits_out: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().take(digits))
        .map(|b| b - b'0')
        .collect();
    let rest = &fraction.as_bytes()[digits.min(fraction.len())..];
    // Half or more of the next place rounds up (n/10^f − x as close to 0 as can be; on a tie, the larger n).
    if rest.first().is_some_and(|d| *d >= b'5') {
        let mut i = digits_out.len();
        loop {
            if i == 0 {
                digits_out.insert(0, 1);
                break;
            }
            i -= 1;
            if digits_out[i] == 9 {
                digits_out[i] = 0;
            } else {
                digits_out[i] += 1;
                break;
            }
        }
    }
    let point = digits_out.len() - digits;
    let mut out = String::new();
    let negative = x < 0.0;
    if negative {
        out.push('-');
    }
    for (i, d) in digits_out.iter().enumerate() {
        if i == point && digits > 0 {
            out.push('.');
        }
        out.push((b'0' + d) as char);
    }
    out
}

/// `Number(value)` for a JSON value: null is 0, true 1, a string as [`number`], anything else NaN.
pub fn number_of(value: &serde_json::Value) -> f64 {
    use serde_json::Value;
    match value {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => number(s),
        _ => f64::NAN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_reads_as_javascript_does() {
        assert_eq!(number(" 3 "), 3.0);
        assert_eq!(number(""), 0.0);
        assert_eq!(number("0x10"), 16.0);
        assert_eq!(number("1e3"), 1000.0);
        assert_eq!(number(".5"), 0.5);
        assert_eq!(number("5."), 5.0);
        assert!(number("3 SKS").is_nan());
        assert!(number("inf").is_nan());
        assert!(number("-0x10").is_nan());
        assert_eq!(number("Infinity"), f64::INFINITY);
    }

    #[test]
    fn dates_as_javascript_makes_and_writes_them() {
        assert_eq!(
            date_utc(2026.0, 9.0, 12.0, 0.0, 0.0, 0.0),
            1_791_763_200_000.0
        );
        // Month 12 is the next January; a two-digit year is the 1900s.
        assert_eq!(
            date_utc(2026.0, 12.0, 1.0, 0.0, 0.0, 0.0),
            date_utc(2027.0, 0.0, 1.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            date_utc(50.0, 0.0, 1.0, 0.0, 0.0, 0.0),
            date_utc(1950.0, 0.0, 1.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(
            iso_string(1_791_763_200_000.0).unwrap(),
            "2026-10-12T00:00:00.000Z"
        );
        assert_eq!(iso_string(-1.0).unwrap(), "1969-12-31T23:59:59.999Z");
        assert_eq!(
            iso_string(date_utc(10000.0, 0.0, 1.0, 0.0, 0.0, 0.0)).unwrap(),
            "+010000-01-01T00:00:00.000Z"
        );
        assert_eq!(iso_string(f64::NAN), None);
    }

    #[test]
    fn locale_compare_orders_as_icu_does() {
        let mut words = vec![
            "b", "B", "a", "A", "10", "9", "_x", "-x", " x", "é", "e", "f",
        ];
        words.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(
            words,
            [
                " x", "_x", "-x", "10", "9", "a", "A", "b", "B", "e", "é", "f"
            ]
        );
        assert_eq!(locale_compare("II2210", "IF1210"), Ordering::Greater);
        assert_eq!(locale_compare("Libur", "Libur Kuliah"), Ordering::Less);
        assert_eq!(locale_compare("same", "same"), Ordering::Equal);
    }
}
