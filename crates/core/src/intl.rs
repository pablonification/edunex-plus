//! The Intl pieces the app's words need, for its two languages (`src/core/intl.native.ts`, which gives the
//! words Node's Intl gives; `test/engine/intl.test.ts` checks the two agree): plural rules, "in 3 days",
//! "A, B and C", and the day, month and number formats [`crate::format`] writes dates and figures with.

use crate::strings::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelativeUnit {
    Minute,
    Hour,
    Day,
}

/// Intl.PluralRules' category: Indonesian has no plural; English's "one" is exactly one (CLDR).
pub fn plural_of(lang: Lang, count: f64) -> &'static str {
    if lang == Lang::En && count.abs() == 1.0 {
        "one"
    } else {
        "other"
    }
}

/// A whole number with its thousands grouped: "1.234" / "1,234".
fn grouped(digits: &str, separator: char) -> String {
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

/// "in 3 days", "kemarin", "this hour": Intl.RelativeTimeFormat with `numeric: "auto"`, for whole numbers.
pub fn relative_time(lang: Lang, value: f64, unit: RelativeUnit) -> String {
    let word = match (lang, unit, value as i64) {
        (Lang::Id, RelativeUnit::Minute, 0) => Some("menit ini"),
        (Lang::Id, RelativeUnit::Hour, 0) => Some("jam ini"),
        (Lang::Id, RelativeUnit::Day, -2) => Some("kemarin dulu"),
        (Lang::Id, RelativeUnit::Day, -1) => Some("kemarin"),
        (Lang::Id, RelativeUnit::Day, 0) => Some("hari ini"),
        (Lang::Id, RelativeUnit::Day, 1) => Some("besok"),
        (Lang::Id, RelativeUnit::Day, 2) => Some("lusa"),
        (Lang::En, RelativeUnit::Minute, 0) => Some("this minute"),
        (Lang::En, RelativeUnit::Hour, 0) => Some("this hour"),
        (Lang::En, RelativeUnit::Day, -1) => Some("yesterday"),
        (Lang::En, RelativeUnit::Day, 0) => Some("today"),
        (Lang::En, RelativeUnit::Day, 1) => Some("tomorrow"),
        _ => None,
    };
    if let Some(word) = word.filter(|_| value == value.trunc()) {
        return word.to_string();
    }
    let count = value.abs();
    let name = match (lang, unit, count == 1.0) {
        (Lang::Id, RelativeUnit::Minute, _) => "menit",
        (Lang::Id, RelativeUnit::Hour, _) => "jam",
        (Lang::Id, RelativeUnit::Day, _) => "hari",
        (Lang::En, RelativeUnit::Minute, true) => "minute",
        (Lang::En, RelativeUnit::Minute, false) => "minutes",
        (Lang::En, RelativeUnit::Hour, true) => "hour",
        (Lang::En, RelativeUnit::Hour, false) => "hours",
        (Lang::En, RelativeUnit::Day, true) => "day",
        (Lang::En, RelativeUnit::Day, false) => "days",
    };
    let separator = if lang == Lang::Id { '.' } else { ',' };
    let amount = format!(
        "{} {name}",
        grouped(&crate::json::number_to_string(count), separator)
    );
    match (lang, value > 0.0) {
        (Lang::Id, true) => format!("dalam {amount}"),
        (Lang::Id, false) => format!("{amount} yang lalu"),
        (Lang::En, true) => format!("in {amount}"),
        (Lang::En, false) => format!("{amount} ago"),
    }
}

/// "UTS, Tugas, dan UAS" / "UTS, Tasks and UAS": Intl.ListFormat's conjunction (Indonesian keeps the comma
/// before "dan", British English drops it).
pub fn list_of(lang: Lang, items: &[&str]) -> String {
    let (and, comma) = if lang == Lang::Id {
        ("dan", ",")
    } else {
        ("and", "")
    };
    match items {
        [] => String::new(),
        [one] => one.to_string(),
        [a, b] => format!("{a} {and} {b}"),
        [rest @ .., last] => format!("{}{comma} {and} {last}", rest.join(", ")),
    }
}

const WEEKDAYS: [[&str; 7]; 2] = [
    [
        "Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu",
    ],
    [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ],
];
const WEEKDAYS_SHORT: [[&str; 7]; 2] = [
    ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"],
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
];
const MONTHS: [[&str; 12]; 2] = [
    [
        "Januari",
        "Februari",
        "Maret",
        "April",
        "Mei",
        "Juni",
        "Juli",
        "Agustus",
        "September",
        "Oktober",
        "November",
        "Desember",
    ],
    [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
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

fn at(lang: Lang) -> usize {
    usize::from(lang == Lang::En)
}

/// A weekday's name, 0 Sunday: "Kamis" / "Thursday".
pub fn weekday(lang: Lang, day: usize) -> &'static str {
    WEEKDAYS[at(lang)][day % 7]
}

/// "Kam" / "Thu".
pub fn weekday_short(lang: Lang, day: usize) -> &'static str {
    WEEKDAYS_SHORT[at(lang)][day % 7]
}

/// A month's name, 1 January: "Oktober" / "October".
pub fn month(lang: Lang, month: usize) -> &'static str {
    MONTHS[at(lang)][(month + 11) % 12]
}

/// "Okt" / "Oct".
pub fn month_short(lang: Lang, month: usize) -> &'static str {
    MONTHS_SHORT[at(lang)][(month + 11) % 12]
}

/// Intl.NumberFormat with this many fraction digits at most (and at least `min`), halves rounded away from
/// zero on the number's shortest decimal: "1.234,6" / "1,234.6".
pub fn number(lang: Lang, value: f64, min: usize, max: usize) -> String {
    let (group, point) = if lang == Lang::Id {
        ('.', ',')
    } else {
        (',', '.')
    };
    let text = format!("{}", value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut digits: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes())
        .map(|b| b - b'0')
        .collect();
    let mut at = whole.len();
    digits.resize(digits.len().max(at + max + 1), 0);
    let up = digits[at + max] >= 5;
    digits.truncate(at + max);
    if up {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                at += 1;
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let text = |ds: &[u8]| ds.iter().map(|d| char::from(b'0' + d)).collect::<String>();
    let whole = text(&digits[..at]);
    let mut fraction = text(&digits[at..]);
    while fraction.len() > min && fraction.ends_with('0') {
        fraction.pop();
    }
    let mut out = String::new();
    if value < 0.0 && digits.iter().any(|d| *d != 0) {
        out.push('-');
    }
    out.push_str(&grouped(if whole.is_empty() { "0" } else { &whole }, group));
    if !fraction.is_empty() {
        out.push(point);
        out.push_str(&fraction);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_intl_writes_them() {
        assert_eq!(number(Lang::Id, 1234.56, 0, 1), "1.234,6");
        assert_eq!(number(Lang::En, 1234.56, 0, 1), "1,234.6");
        assert_eq!(number(Lang::Id, 3.256, 2, 2), "3,26");
        assert_eq!(number(Lang::En, 12345.675, 2, 2), "12,345.68");
        assert_eq!(number(Lang::En, 9.995, 2, 2), "10.00");
        assert_eq!(number(Lang::En, 3.0, 2, 2), "3.00");
        assert_eq!(number(Lang::En, 1.9, 0, 1), "1.9");
        assert_eq!(number(Lang::En, 2.0, 0, 1), "2");
    }
}
