//! A zone's offset from UTC at an instant, for the few calendar times that name a zone (`TZID=`): what
//! `Intl.DateTimeFormat` gives the TypeScript reader. WIB needs no data (UTC+7 since 1964); others come from
//! the computer's own zone files (TZif, as Linux and macOS keep them), and where there are none (Windows,
//! the phone), Indonesia's three zones and UTC are known by heart. A zone known nowhere is no zone (`None`),
//! and the reader takes WIB, as TypeScript does.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// A zone's rules.
#[derive(Debug, Clone, PartialEq)]
pub enum Zone {
    /// The same offset always (seconds east of UTC).
    Fixed(i64),
    Rules(Tzif),
}

impl Zone {
    /// Seconds east of UTC at `at` (seconds since the epoch).
    pub fn offset_at(&self, at: i64) -> i64 {
        match self {
            Zone::Fixed(offset) => *offset,
            Zone::Rules(tzif) => tzif.offset_at(at),
        }
    }
}

static ZONES: LazyLock<Mutex<HashMap<String, Option<Arc<Zone>>>>> = LazyLock::new(Mutex::default);

/// The zone by its IANA name, looked up once.
pub fn zone(name: &str) -> Option<Arc<Zone>> {
    let mut zones = ZONES.lock().expect("zones");
    zones
        .entry(name.to_string())
        .or_insert_with(|| find(name).map(Arc::new))
        .clone()
}

fn find(name: &str) -> Option<Zone> {
    if let Some(fixed) = fixed(name) {
        return Some(fixed);
    }
    from_files(name).or_else(|| by_heart(name))
}

/// UTC and its spellings, and `Etc/GMT±N` (whose sign is POSIX's: GMT+7 is seven hours west).
fn fixed(name: &str) -> Option<Zone> {
    let upper = name.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "UTC"
            | "ETC/UTC"
            | "GMT"
            | "ETC/GMT"
            | "ETC/UCT"
            | "UCT"
            | "ETC/ZULU"
            | "ZULU"
            | "ETC/GMT0"
            | "GMT0"
            | "ETC/GREENWICH"
    ) {
        return Some(Zone::Fixed(0));
    }
    let rest = upper.strip_prefix("ETC/GMT")?;
    let (sign, hours) = match rest.as_bytes().first()? {
        b'+' => (-1, &rest[1..]),
        b'-' => (1, &rest[1..]),
        _ => return None,
    };
    let hours: i64 = hours
        .parse()
        .ok()
        .filter(|_| !hours.is_empty() && hours.len() <= 2)?;
    let limit = if sign < 0 { 12 } else { 14 };
    (hours <= limit).then_some(Zone::Fixed(sign * hours * 3600))
}

fn by_heart(name: &str) -> Option<Zone> {
    let hours = match name {
        "Asia/Jakarta" | "Asia/Pontianak" => 7,
        "Asia/Makassar" | "Asia/Ujung_Pandang" => 8,
        "Asia/Jayapura" => 9,
        _ => return None,
    };
    Some(Zone::Fixed(hours * 3600))
}

fn from_files(name: &str) -> Option<Zone> {
    let safe = !name.is_empty()
        && !name.starts_with('/')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'));
    if !safe {
        return None;
    }
    let dir = std::env::var("TZDIR").unwrap_or_else(|_| "/usr/share/zoneinfo".into());
    let bytes = std::fs::read(std::path::Path::new(&dir).join(name)).ok()?;
    Tzif::parse(&bytes).map(Zone::Rules)
}

/// A TZif file (RFC 8536): the zone's changes, and its rule after the last one (the footer).
#[derive(Debug, Clone, PartialEq)]
pub struct Tzif {
    /// (from, offset): from this moment (s), this offset (s east).
    changes: Vec<(i64, i64)>,
    /// The offset before the first change.
    first: i64,
    footer: Option<Posix>,
}

impl Tzif {
    pub fn parse(bytes: &[u8]) -> Option<Tzif> {
        let header = |at: usize| -> Option<(u8, [usize; 6])> {
            if bytes.get(at..at + 4)? != b"TZif" {
                return None;
            }
            let version = *bytes.get(at + 4)?;
            let mut counts = [0; 6];
            for (i, count) in counts.iter_mut().enumerate() {
                let from = at + 20 + i * 4;
                *count = u32::from_be_bytes(bytes.get(from..from + 4)?.try_into().ok()?) as usize;
            }
            Some((version, counts))
        };
        let (version, counts) = header(0)?;
        // isutcnt, isstdcnt, leapcnt, timecnt, typecnt, charcnt
        let block_len = |c: [usize; 6], time: usize| {
            c[3] * time + c[3] + c[4] * 6 + c[5] + c[2] * (time + 4) + c[1] + c[0]
        };
        let (start, counts, time) = if version >= b'2' {
            let second = 44 + block_len(counts, 4);
            let (_, counts) = header(second)?;
            (second + 44, counts, 8)
        } else {
            (44, counts, 4)
        };
        let [_, _, _, timecnt, typecnt, _] = counts;
        let read_time = |at: usize| -> Option<i64> {
            Some(if time == 8 {
                i64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?)
            } else {
                i64::from(i32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
            })
        };
        let times_at = start;
        let idx_at = times_at + timecnt * time;
        let types_at = idx_at + timecnt;
        let offset_of = |t: usize| -> Option<i64> {
            let at = types_at + t * 6;
            Some(i64::from(i32::from_be_bytes(
                bytes.get(at..at + 4)?.try_into().ok()?,
            )))
        };
        if typecnt == 0 {
            return None;
        }
        let mut changes = Vec::with_capacity(timecnt);
        for i in 0..timecnt {
            let at = read_time(times_at + i * time)?;
            let t = *bytes.get(idx_at + i)? as usize;
            if t >= typecnt {
                return None;
            }
            changes.push((at, offset_of(t)?));
        }
        // Before the first change: the first type that isn't summer time, else type 0 (RFC 8536 3.2).
        let first = (0..typecnt)
            .find(|&t| bytes.get(types_at + t * 6 + 4) == Some(&0))
            .map_or_else(|| offset_of(0), offset_of)?;
        let footer = if version >= b'2' {
            let end = start + block_len(counts, time);
            let text = bytes.get(end..)?;
            let text = std::str::from_utf8(text).ok()?;
            let line = text.strip_prefix('\n')?.split('\n').next()?;
            Posix::parse(line)
        } else {
            None
        };
        Some(Tzif {
            changes,
            first,
            footer,
        })
    }

    pub fn offset_at(&self, at: i64) -> i64 {
        match self.changes.iter().rposition(|(from, _)| *from <= at) {
            None => self.first,
            Some(i) if i + 1 == self.changes.len() => self
                .footer
                .as_ref()
                .map_or(self.changes[i].1, |posix| posix.offset_at(at)),
            Some(i) => self.changes[i].1,
        }
    }
}

/// A POSIX TZ rule ("WIB-7", "CET-1CEST,M3.5.0,M10.5.0/3"): standard time, and summer time between two days.
#[derive(Debug, Clone, PartialEq)]
pub struct Posix {
    std: i64,
    dst: Option<(i64, Rule, Rule)>,
}

/// When summer time starts or ends: a day of the year and a time on it (s since its midnight, local).
#[derive(Debug, Clone, PartialEq)]
enum Rule {
    /// Jn: day 1-365, February 29 never counted.
    Julian(i64, i64),
    /// n: day 0-365, February 29 counted.
    Day(i64, i64),
    /// Mm.w.d: the w-th (5: last) weekday d of month m.
    Month(i64, i64, i64, i64),
}

impl Posix {
    fn parse(text: &str) -> Option<Posix> {
        let mut rest = text;
        let name = |rest: &mut &str| -> Option<()> {
            if let Some(quoted) = rest.strip_prefix('<') {
                let end = quoted.find('>')?;
                *rest = &quoted[end + 1..];
            } else {
                let len = rest.chars().take_while(|c| c.is_ascii_alphabetic()).count();
                if len < 3 {
                    return None;
                }
                *rest = &rest[len..];
            }
            Some(())
        };
        // [+-]hh[:mm[:ss]] as seconds.
        let time = |rest: &mut &str| -> Option<i64> {
            let sign = match rest.as_bytes().first() {
                Some(b'-') => {
                    *rest = &rest[1..];
                    -1
                }
                Some(b'+') => {
                    *rest = &rest[1..];
                    1
                }
                _ => 1,
            };
            let mut total = 0;
            for (i, scale) in [3600, 60, 1].into_iter().enumerate() {
                if i > 0 {
                    match rest.strip_prefix(':') {
                        Some(after) => *rest = after,
                        None => break,
                    }
                }
                let len = rest.chars().take_while(char::is_ascii_digit).count();
                if len == 0 {
                    return None;
                }
                total += rest[..len].parse::<i64>().ok()? * scale;
                *rest = &rest[len..];
            }
            Some(sign * total)
        };
        name(&mut rest)?;
        // POSIX offsets are west of UTC.
        let std = -time(&mut rest)?;
        if rest.is_empty() {
            return Some(Posix { std, dst: None });
        }
        name(&mut rest)?;
        let dst = if rest.starts_with(',') || rest.is_empty() {
            std + 3600
        } else {
            -time(&mut rest)?
        };
        let rule = |rest: &mut &str| -> Option<Rule> {
            *rest = rest.strip_prefix(',')?;
            let number = |rest: &mut &str| -> Option<i64> {
                let len = rest.chars().take_while(char::is_ascii_digit).count();
                let n = rest.get(..len)?.parse().ok()?;
                *rest = &rest[len..];
                Some(n)
            };
            let kind = if let Some(after) = rest.strip_prefix('J') {
                *rest = after;
                let day = number(rest)?;
                (0, day, 0, 0)
            } else if let Some(after) = rest.strip_prefix('M') {
                *rest = after;
                let m = number(rest)?;
                *rest = rest.strip_prefix('.')?;
                let w = number(rest)?;
                *rest = rest.strip_prefix('.')?;
                let d = number(rest)?;
                (2, m, w, d)
            } else {
                (1, number(rest)?, 0, 0)
            };
            let at = match rest.strip_prefix('/') {
                Some(after) => {
                    *rest = after;
                    time(rest)?
                }
                None => 7200,
            };
            Some(match kind {
                (0, day, _, _) => Rule::Julian(day, at),
                (1, day, _, _) => Rule::Day(day, at),
                (_, m, w, d) => Rule::Month(m, w, d, at),
            })
        };
        let (start, end) = if rest.is_empty() {
            // No rule: the US's, as POSIX says.
            (Rule::Month(3, 2, 0, 7200), Rule::Month(11, 1, 0, 7200))
        } else {
            (rule(&mut rest)?, rule(&mut rest)?)
        };
        Some(Posix {
            std,
            dst: Some((dst, start, end)),
        })
    }

    fn offset_at(&self, at: i64) -> i64 {
        let Some((dst, start, end)) = &self.dst else {
            return self.std;
        };
        let year = edunex_core::js::civil_from_days((at + self.std).div_euclid(86_400)).0;
        // Summer time starts at a standard-time moment and ends at a summer-time one.
        let starts = start.local(year) - self.std;
        let ends = end.local(year) - dst;
        let summer = if starts < ends {
            at >= starts && at < ends
        } else {
            // The southern hemisphere: summer spans the new year.
            !(at >= ends && at < starts)
        };
        if summer { *dst } else { self.std }
    }
}

fn day_number(year: i64, month: i64, day: i64) -> i64 {
    edunex_core::js::make_day(year as f64, (month - 1) as f64, day as f64) as i64
}

fn leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

impl Rule {
    /// The local moment it happens in `year`, as seconds since the epoch on a UTC clock.
    fn local(&self, year: i64) -> i64 {
        let jan1 = day_number(year, 1, 1);
        let (day, at) = match *self {
            Rule::Julian(n, at) => {
                let skip = leap(year) && n >= 60;
                (jan1 + n - 1 + i64::from(skip), at)
            }
            Rule::Day(n, at) => (jan1 + n, at),
            Rule::Month(m, w, d, at) => {
                let first = day_number(year, m, 1);
                // 1970-01-01 was a Thursday (4).
                let weekday = (first + 4).rem_euclid(7);
                let mut day = first + (d - weekday).rem_euclid(7) + (w - 1) * 7;
                let next = if m == 12 {
                    day_number(year + 1, 1, 1)
                } else {
                    day_number(year, m + 1, 1)
                };
                while day >= next {
                    day -= 7;
                }
                (day, at)
            }
        };
        day * 86_400 + at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indonesian_zones_and_utc_are_known() {
        assert_eq!(zone("UTC").unwrap().offset_at(0), 0);
        assert_eq!(zone("Etc/GMT-7").unwrap().offset_at(0), 7 * 3600);
        assert_eq!(by_heart("Asia/Makassar"), Some(Zone::Fixed(8 * 3600)));
        assert!(zone("Not/A_Zone").is_none());
        assert!(zone("../../etc/passwd").is_none());
    }

    #[test]
    fn posix_rules_switch_on_their_days() {
        let europe = Posix::parse("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        // 2026-03-29 01:00 UTC is when Europe's summer time starts; 2026-10-25 01:00 UTC when it ends.
        let start = 1_774_746_000;
        let end = 1_792_890_000;
        assert_eq!(europe.offset_at(start - 1), 3600);
        assert_eq!(europe.offset_at(start), 7200);
        assert_eq!(europe.offset_at(end - 1), 7200);
        assert_eq!(europe.offset_at(end), 3600);
        assert_eq!(Posix::parse("WITA-8").unwrap().offset_at(0), 8 * 3600);
        let south = Posix::parse("<-03>3<-02>,M9.1.6/24,M4.1.6/24").unwrap();
        assert_eq!(south.offset_at(1_767_225_600), -2 * 3600);
    }
}
