//! A small iCalendar (RFC 5545) reader for ITB's academic calendar (`itb/ics.ts`): events with their
//! summary, all-day or timed start and end, and simple repeats. It reads what calendar feeds commonly send
//! and refuses anything that isn't a calendar.
//!
//! Times are `f64` milliseconds, as JavaScript's numbers: a repeat rule with odd numbers in it lands on the
//! same instants (or the same NaN) as the TypeScript reader. Where TypeScript would loop for ever (a monthly
//! or yearly repeat stepping past the last date JavaScript knows), this stops there instead.

use super::zone::zone;
use edunex_core::js;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct IcsEvent {
    pub uid: String,
    pub summary: String,
    /// ms since the epoch.
    pub start: f64,
    /// ms since the epoch, exclusive.
    pub end: f64,
    pub all_day: bool,
}

/// Not a calendar, or not one this reader can read.
#[derive(Debug, Clone, PartialEq)]
pub struct IcsError(pub String);

impl std::fmt::Display for IcsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

struct Property {
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Property {
    fn param(&self, name: &str) -> Option<&str> {
        // A later parameter of the same name wins, as an object's key would.
        self.params
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// Times without a zone ("floating") are read as WIB: the calendar is ITB's.
pub const DEFAULT_ZONE: &str = "Asia/Jakarta";
const DAY: f64 = 86_400_000.0;
/// Repeats stop after this many occurrences, whatever the rule says.
const MAX_REPEATS: f64 = 500.0;
/// WIB has been UTC+7 since 1 January 1964, with no summer time.
const WIB_OFFSET: f64 = 7.0 * 3_600_000.0;
const WIB_SINCE: f64 = -189_388_800_000.0;

/// Lines folded with a leading space or tab belong to the line before.
fn unfold(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut joined = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\n' && matches!(chars.peek(), Some(' ' | '\t')) {
            chars.next();
            continue;
        }
        joined.push(c);
    }
    joined
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_line(line: &str) -> Result<Property, IcsError> {
    // The value starts at the first colon outside a quoted parameter.
    let mut quoted = false;
    let mut colon = None;
    for (at, c) in line.char_indices() {
        if c == '"' {
            quoted = !quoted;
        } else if c == ':' && !quoted {
            colon = Some(at);
            break;
        }
    }
    let Some(colon) = colon else {
        let units: Vec<u16> = line.encode_utf16().take(40).collect();
        let start = String::from_utf16_lossy(&units);
        return Err(IcsError(format!("Not a calendar line: {start}")));
    };
    let mut parts = line[..colon].split(';');
    let name = parts.next().unwrap_or("").to_uppercase();
    let mut params = Vec::new();
    for param in parts {
        if let Some(eq) = param.find('=').filter(|&eq| eq > 0) {
            let value = &param[eq + 1..];
            let from = usize::from(value.starts_with('"'));
            let to = if value.len() > from && value.ends_with('"') {
                value.len() - 1
            } else {
                value.len()
            };
            params.push((param[..eq].to_uppercase(), value[from..to].to_string()));
        }
    }
    Ok(Property {
        name,
        params,
        value: line[colon + 1..].to_string(),
    })
}

fn unescape_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&next) = chars.peek()
            && matches!(next, '\\' | ';' | ',' | 'n' | 'N')
        {
            chars.next();
            out.push(if next == 'n' || next == 'N' {
                '\n'
            } else {
                next
            });
            continue;
        }
        out.push(c);
    }
    out
}

/// The zone's offset from UTC at an instant (ms), as `Intl.DateTimeFormat` reads it: from the instant's
/// whole second. The zone must be known ([`zone`]).
fn zone_offset(instant: f64, name: &str) -> f64 {
    if name == DEFAULT_ZONE && instant >= WIB_SINCE {
        return WIB_OFFSET;
    }
    let Some(rules) = zone(name).or_else(|| zone(DEFAULT_ZONE)) else {
        return WIB_OFFSET;
    };
    let seconds = (instant / 1000.0).floor();
    seconds * 1000.0 + rules.offset_at(seconds as i64) as f64 * 1000.0 - instant
}

/// A wall-clock time in a zone, as an instant; a zone nobody knows is WIB.
fn from_zone(wall: f64, name: &str) -> f64 {
    let tz = if zone(name).is_some() {
        name
    } else {
        DEFAULT_ZONE
    };
    let guess = wall - zone_offset(wall, tz);
    wall - zone_offset(guess, tz)
}

static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{4})([0-9]{2})([0-9]{2})$").unwrap());
static TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{4})([0-9]{2})([0-9]{2})T([0-9]{2})([0-9]{2})([0-9]{2})(Z?)$").unwrap()
});
static DURATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^([+-])?P(?:([0-9]+)W)?(?:([0-9]+)D)?(?:T(?:([0-9]+)H)?(?:([0-9]+)M)?(?:([0-9]+)S)?)?$",
    )
    .unwrap()
});

fn num(captures: &regex::Captures<'_>, i: usize) -> f64 {
    captures.get(i).map_or(0.0, |m| js::number(m.as_str()))
}

/// A DATE or DATE-TIME value. All-day dates start at midnight WIB.
fn parse_time(value: &str, params: &Property) -> Result<(f64, bool), IcsError> {
    let date = DATE.captures(value);
    if date.is_some() || params.param("VALUE") == Some("DATE") {
        let Some(date) = date else {
            return Err(IcsError(format!("Not a date: {value}")));
        };
        let wall = js::date_utc(
            num(&date, 1),
            num(&date, 2) - 1.0,
            num(&date, 3),
            0.0,
            0.0,
            0.0,
        );
        return Ok((from_zone(wall, DEFAULT_ZONE), true));
    }
    let Some(time) = TIME.captures(value) else {
        return Err(IcsError(format!("Not a time: {value}")));
    };
    let wall = js::date_utc(
        num(&time, 1),
        num(&time, 2) - 1.0,
        num(&time, 3),
        num(&time, 4),
        num(&time, 5),
        num(&time, 6),
    );
    let utc = !time.get(7).unwrap().as_str().is_empty();
    let at = if utc {
        wall
    } else {
        from_zone(wall, params.param("TZID").unwrap_or(DEFAULT_ZONE))
    };
    Ok((at, false))
}

/// ISO 8601 durations as RFC 5545 writes them: "P1D", "PT2H30M", "P1W".
fn parse_duration(value: &str) -> Result<f64, IcsError> {
    let Some(m) = DURATION.captures(value) else {
        return Err(IcsError(format!("Not a duration: {value}")));
    };
    let ms = ((num(&m, 2) * 7.0 + num(&m, 3)) * 24.0 * 3600.0
        + num(&m, 4) * 3600.0
        + num(&m, 5) * 60.0
        + num(&m, 6))
        * 1000.0;
    Ok(if m.get(1).is_some_and(|s| s.as_str() == "-") {
        -ms
    } else {
        ms
    })
}

#[derive(Clone, Copy, PartialEq)]
enum Freq {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// The starts of a repeating event. Supports FREQ (DAILY, WEEKLY, MONTHLY, YEARLY) with INTERVAL, COUNT and
/// UNTIL; a rule using anything more (BYDAY and the like) keeps only its first occurrence rather than guessing.
fn repeats(rule: &str, first: f64, all_day: bool) -> Result<Vec<f64>, IcsError> {
    // Object.fromEntries(rule.split(";").map((p) => p.split("="))): later keys win; no "=" means no value.
    let mut parts: Vec<(String, Option<String>)> = Vec::new();
    for part in rule.split(';') {
        let mut pieces = part.split('=');
        let key = pieces.next().unwrap_or("").to_string();
        let value = pieces.next().map(str::to_string);
        parts.retain(|(k, _)| *k != key);
        parts.push((key, value));
    }
    let get = |key: &str| {
        parts
            .iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| v.as_deref())
    };
    let freq = match get("FREQ") {
        Some("DAILY") => Freq::Daily,
        Some("WEEKLY") => Freq::Weekly,
        Some("MONTHLY") => Freq::Monthly,
        Some("YEARLY") => Freq::Yearly,
        _ => return Ok(vec![first]),
    };
    if parts.iter().any(|(k, _)| k.starts_with("BY")) {
        return Ok(vec![first]);
    }
    let max = |a: f64, b: f64| {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else {
            a.max(b)
        }
    };
    let min = |a: f64, b: f64| {
        if a.is_nan() || b.is_nan() {
            f64::NAN
        } else {
            a.min(b)
        }
    };
    let interval = max(1.0, get("INTERVAL").map_or(1.0, js::number));
    let count = match get("COUNT") {
        Some(count) if !count.is_empty() => min(js::number(count), MAX_REPEATS),
        _ => MAX_REPEATS,
    };
    let until = match get("UNTIL") {
        Some(until) if !until.is_empty() => {
            let none = Property {
                name: "UNTIL".into(),
                params: Vec::new(),
                value: String::new(),
            };
            parse_time(until, &none)?.0 + if until.contains('T') { 0.0 } else { DAY - 1.0 }
        }
        _ => f64::INFINITY,
    };
    // Step in WIB wall-clock time so all-day events stay on midnight.
    let offset = if all_day {
        zone_offset(first, DEFAULT_ZONE)
    } else {
        0.0
    };
    let base = first + offset;
    let Some((year, month, day, ..)) = js::utc_fields(base) else {
        return Ok(Vec::new());
    };
    let (year, month0, day) = (year as f64, (month - 1) as f64, day as f64);
    let within = base - js::make_day(year, month0, day) * DAY;
    let mut out = Vec::new();
    let mut n = 0u64;
    while (out.len() as f64) < count {
        let step = n as f64 * interval;
        n += 1;
        let date = match freq {
            Freq::Daily => js::make_day(year, month0, day + step),
            Freq::Weekly => js::make_day(year, month0, day + step * 7.0),
            Freq::Monthly => js::make_day(year, month0 + step, day),
            Freq::Yearly => js::make_day(year + step, month0, day),
        };
        let next = js::time_clip(date * DAY + within);
        if matches!(freq, Freq::Monthly | Freq::Yearly) {
            // Past the last date JavaScript knows: TypeScript would look for ever.
            let Some((_, _, d, ..)) = js::utc_fields(next) else {
                break;
            };
            // The 31st of a shorter month doesn't exist: that occurrence is skipped, as RFC 5545 says.
            if d as f64 != day {
                continue;
            }
        }
        let at = next - offset;
        if at > until {
            break;
        }
        out.push(at);
    }
    Ok(out)
}

/// Every event in a calendar; repeats come out as separate events.
pub fn parse_ics(text: &str) -> Result<Vec<IcsEvent>, IcsError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines = unfold(text);
    if lines
        .first()
        .is_none_or(|line| js::trim(line).to_uppercase() != "BEGIN:VCALENDAR")
    {
        return Err(IcsError("Not a calendar".into()));
    }
    let mut events = Vec::new();
    let mut current: Option<Vec<Property>> = None;
    // Components nested inside an event (alarms) are skipped.
    let mut depth = 0;
    for line in &lines {
        let property = parse_line(line)?;
        if property.name == "BEGIN" {
            if current.is_some() {
                depth += 1;
            } else if property.value.to_uppercase() == "VEVENT" {
                current = Some(Vec::new());
            }
            continue;
        }
        if property.name == "END" {
            if current.is_some() && depth > 0 {
                depth -= 1;
            } else if current.is_some() && property.value.to_uppercase() == "VEVENT" {
                events.extend(to_events(&current.take().unwrap())?);
            }
            continue;
        }
        if let Some(current) = current.as_mut()
            && depth == 0
        {
            current.push(property);
        }
    }
    Ok(events)
}

fn to_events(properties: &[Property]) -> Result<Vec<IcsEvent>, IcsError> {
    let get = |name: &str| properties.iter().find(|p| p.name == name);
    let Some(start_prop) = get("DTSTART") else {
        return Err(IcsError("An event has no start".into()));
    };
    let (start, all_day) = parse_time(&start_prop.value, start_prop)?;
    // No end: an all-day event lasts its day; a timed one is an instant.
    let end = if let Some(end) = get("DTEND") {
        parse_time(&end.value, end)?.0
    } else if let Some(duration) = get("DURATION") {
        start + parse_duration(&duration.value)?
    } else if all_day {
        start + DAY
    } else {
        start
    };
    if end < start {
        return Err(IcsError("An event ends before it starts".into()));
    }
    let uid = get("UID").map_or_else(|| js::number_to_string(start), |p| p.value.clone());
    let summary = js::trim(&unescape_text(get("SUMMARY").map_or("", |p| &p.value))).to_string();
    let Some(rule) = get("RRULE") else {
        return Ok(vec![IcsEvent {
            uid,
            summary,
            start,
            end,
            all_day,
        }]);
    };
    let mut excluded = Vec::new();
    for p in properties.iter().filter(|p| p.name == "EXDATE") {
        for value in p.value.split(',') {
            excluded.push(parse_time(value, p)?.0);
        }
    }
    // A Set of numbers: NaN is NaN, and 0 is -0.
    let is_excluded = |at: f64| {
        excluded
            .iter()
            .any(|&e| e == at || (e.is_nan() && at.is_nan()))
    };
    Ok(repeats(&rule.value, start, all_day)?
        .into_iter()
        .filter(|&at| !is_excluded(at))
        .enumerate()
        .map(|(i, at)| IcsEvent {
            uid: if i == 0 {
                uid.clone()
            } else {
                format!("{uid}@{}", js::number_to_string(at))
            },
            summary: summary.clone(),
            start: at,
            end: at + (end - start),
            all_day,
        })
        .collect())
}
