//! The iCalendar reader behind ITB's academic calendar (`test/engine/itb-ics.test.ts`): ITB's feed uses
//! all-day events only; these cover the rest of what calendar feeds send, so a change in how ITB exports
//! doesn't silently misread dates. Then a property: any calendar written the way feeds write them (all-day,
//! UTC, floating and zoned times, durations, simple repeats with exclusions, escaped and folded text, alarms
//! inside events) reads back as the events it was written from.

use edunex_engine::sources::itb::ics::{IcsEvent, parse_ics};
use proptest::prelude::*;

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 86_400_000.0;

fn ics(lines: &[&str]) -> String {
    let mut all = vec!["BEGIN:VCALENDAR", "VERSION:2.0"];
    all.extend_from_slice(lines);
    all.push("END:VCALENDAR");
    all.join("\r\n")
}

fn event(lines: &[&str]) -> Vec<String> {
    let mut all = vec!["BEGIN:VEVENT".to_string()];
    all.extend(lines.iter().map(|l| l.to_string()));
    all.push("END:VEVENT".into());
    all
}

/// Days since 1970-01-01, counted the slow way: a check that doesn't share the reader's arithmetic.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let mut n = 0;
    for y in 1970..year {
        n += if leap(y) { 366 } else { 365 };
    }
    for m in 1..month {
        n += month_len(year, m);
    }
    n + day - 1
}

fn month_len(year: i64, month: i64) -> i64 {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][month as usize - 1]
}

/// A wall-clock time at `offset` hours east of UTC, as ms.
fn at(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64, offset: i64) -> f64 {
    ((days(y, mo, d) * 86_400 + (h - offset) * 3600 + mi * 60 + s) * 1000) as f64
}

fn lines(events: Vec<Vec<String>>) -> String {
    let flat: Vec<String> = events.into_iter().flatten().collect();
    ics(&flat.iter().map(String::as_str).collect::<Vec<_>>())
}

#[test]
fn reads_all_day_events_as_wib_days_with_the_end_exclusive() {
    let text = lines(vec![event(&[
        "UID:a",
        "SUMMARY:UTS",
        "DTSTART;VALUE=DATE:20261012",
        "DTEND;VALUE=DATE:20261017",
    ])]);
    assert_eq!(
        parse_ics(&text).unwrap(),
        vec![IcsEvent {
            uid: "a".into(),
            summary: "UTS".into(),
            start: at(2026, 10, 12, 0, 0, 0, 7),
            end: at(2026, 10, 17, 0, 0, 0, 7),
            all_day: true,
        }]
    );
}

#[test]
fn reads_utc_zoned_and_floating_times_exactly() {
    let text = lines(vec![
        event(&[
            "UID:utc",
            "DTSTART:20261012T020000Z",
            "DTEND:20261012T040000Z",
        ]),
        event(&[
            "UID:zoned",
            "DTSTART;TZID=Asia/Makassar:20261012T090000",
            "DURATION:PT1H30M",
        ]),
        event(&["UID:floating", "DTSTART:20261012T090000"]),
    ]);
    let got: Vec<(String, f64, f64, bool)> = parse_ics(&text)
        .unwrap()
        .into_iter()
        .map(|e| (e.uid, e.start, e.end, e.all_day))
        .collect();
    assert_eq!(
        got,
        vec![
            (
                "utc".into(),
                at(2026, 10, 12, 2, 0, 0, 0),
                at(2026, 10, 12, 4, 0, 0, 0),
                false
            ),
            (
                "zoned".into(),
                at(2026, 10, 12, 1, 0, 0, 0),
                at(2026, 10, 12, 2, 30, 0, 0),
                false
            ),
            (
                "floating".into(),
                at(2026, 10, 12, 2, 0, 0, 0),
                at(2026, 10, 12, 2, 0, 0, 0),
                false
            ),
        ]
    );
}

#[test]
fn joins_folded_lines_unescapes_text_and_skips_alarms_inside_events() {
    let text = lines(vec![event(&[
        "UID:folded",
        "SUMMARY:Penerbitan Ijazah Yudisium Mei 2026\\, Juni 2026\\; dan",
        "  Juli 2026\\nbaris dua",
        "DTSTART;VALUE=DATE:20260827",
        "BEGIN:VALARM",
        "SUMMARY:Pengingat",
        "END:VALARM",
    ])]);
    let e = &parse_ics(&text).unwrap()[0];
    assert_eq!(
        e.summary,
        "Penerbitan Ijazah Yudisium Mei 2026, Juni 2026; dan Juli 2026\nbaris dua"
    );
    assert_eq!(e.end, at(2026, 8, 28, 0, 0, 0, 7));
}

#[test]
fn expands_simple_repeats_and_leaves_out_excluded_dates() {
    let text = lines(vec![
        event(&[
            "UID:weekly",
            "SUMMARY:Kuliah",
            "DTSTART;TZID=Asia/Jakarta:20261005T070000",
            "DTEND;TZID=Asia/Jakarta:20261005T090000",
            "RRULE:FREQ=WEEKLY;COUNT=4",
            "EXDATE;TZID=Asia/Jakarta:20261012T070000",
        ]),
        event(&[
            "UID:daily",
            "DTSTART;VALUE=DATE:20261224",
            "RRULE:FREQ=DAILY;UNTIL=20261226",
        ]),
    ]);
    let events = parse_ics(&text).unwrap();
    let starts = |uid: &str| -> Vec<f64> {
        events
            .iter()
            .filter(|e| e.uid.starts_with(uid))
            .map(|e| e.start)
            .collect()
    };
    assert_eq!(
        starts("weekly"),
        vec![
            at(2026, 10, 5, 7, 0, 0, 7),
            at(2026, 10, 19, 7, 0, 0, 7),
            at(2026, 10, 26, 7, 0, 0, 7)
        ]
    );
    assert_eq!(
        starts("daily"),
        vec![
            at(2026, 12, 24, 0, 0, 0, 7),
            at(2026, 12, 25, 0, 0, 0, 7),
            at(2026, 12, 26, 0, 0, 0, 7)
        ]
    );
    let uids: std::collections::HashSet<&str> = events.iter().map(|e| e.uid.as_str()).collect();
    assert_eq!(uids.len(), events.len());
}

#[test]
fn refuses_something_that_isnt_a_calendar() {
    assert_eq!(
        parse_ics("<!DOCTYPE html><html></html>").unwrap_err().0,
        "Not a calendar"
    );
    let text = lines(vec![event(&["UID:x", "SUMMARY:no start"])]);
    assert_eq!(parse_ics(&text).unwrap_err().0, "An event has no start");
}

// ------------------------------------------------------------------------------- generated calendars

#[derive(Debug, Clone)]
enum When {
    AllDay,
    Utc,
    Floating,
    /// A zone and its offset in hours.
    Zoned(&'static str, i64),
}

#[derive(Debug, Clone)]
enum End {
    None,
    Same,
    Duration,
}

#[derive(Debug, Clone)]
enum Repeat {
    None,
    Count(&'static str, u32, i64),
    Until(&'static str, u32, i64),
}

#[derive(Debug, Clone)]
struct Spec {
    when: When,
    date: (i64, i64, i64, i64, i64, i64),
    length: (i64, i64),
    end: End,
    repeat: Repeat,
    exclude: Option<usize>,
    summary: String,
    uid: Option<String>,
    alarm: bool,
}

fn when() -> impl Strategy<Value = When> {
    prop_oneof![
        Just(When::AllDay),
        Just(When::Utc),
        Just(When::Floating),
        Just(When::Zoned("Asia/Jakarta", 7)),
        Just(When::Zoned("Asia/Makassar", 8)),
        Just(When::Zoned("Asia/Jayapura", 9)),
        Just(When::Zoned("UTC", 0)),
        // A zone no one knows is read as WIB.
        Just(When::Zoned("Mars/Olympus_Mons", 7)),
    ]
}

fn repeat() -> impl Strategy<Value = Repeat> {
    let freq = prop_oneof![
        Just("DAILY"),
        Just("WEEKLY"),
        Just("MONTHLY"),
        Just("YEARLY")
    ];
    prop_oneof![
        3 => Just(Repeat::None),
        1 => (freq.clone(), 1u32..4, 1i64..6).prop_map(|(f, i, n)| Repeat::Count(f, i, n)),
        1 => (freq, 1u32..3, 1i64..5).prop_map(|(f, i, n)| Repeat::Until(f, i, n)),
    ]
}

fn spec() -> impl Strategy<Value = Spec> {
    (
        when(),
        (
            1971i64..2090,
            1i64..13,
            1i64..32,
            0i64..24,
            0i64..60,
            0i64..60,
        ),
        (0i64..4, 0i64..600),
        prop_oneof![Just(End::None), Just(End::Same), Just(End::Duration)],
        repeat(),
        proptest::option::of(0usize..6),
        "[A-Za-z0-9 ,;:\\\\\n()'*/-]{0,90}",
        proptest::option::of("[a-z0-9-]{1,20}"),
        any::<bool>(),
    )
        .prop_map(
            |(when, (y, mo, d, h, mi, s), length, end, repeat, exclude, summary, uid, alarm)| {
                let d = d.min(month_len(y, mo));
                Spec {
                    when,
                    date: (y, mo, d, h, mi, s),
                    length,
                    end,
                    repeat,
                    exclude,
                    summary,
                    uid,
                    alarm,
                }
            },
        )
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace('\n', "\\n")
}

fn stamp(spec: &Spec, (y, mo, d, h, mi, s): (i64, i64, i64, i64, i64, i64)) -> (String, String) {
    match spec.when {
        When::AllDay => (";VALUE=DATE".into(), format!("{y:04}{mo:02}{d:02}")),
        When::Utc => (
            String::new(),
            format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}Z"),
        ),
        When::Floating => (
            String::new(),
            format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}"),
        ),
        When::Zoned(zone, _) => (
            format!(";TZID={zone}"),
            format!("{y:04}{mo:02}{d:02}T{h:02}{mi:02}{s:02}"),
        ),
    }
}

fn offset(spec: &Spec) -> i64 {
    match spec.when {
        When::AllDay | When::Floating => 7,
        When::Utc => 0,
        When::Zoned(_, hours) => hours,
    }
}

/// The wall-clock fields `n` steps of `freq` after `date`; None where that day doesn't exist (the 31st of
/// a shorter month, the 29th of February in another year).
fn step(
    date: (i64, i64, i64, i64, i64, i64),
    freq: &str,
    n: i64,
) -> Option<(i64, i64, i64, i64, i64, i64)> {
    let (y, mo, d, h, mi, s) = date;
    match freq {
        "DAILY" | "WEEKLY" => {
            let mut left = n * if freq == "WEEKLY" { 7 } else { 1 };
            let (mut y, mut mo, mut d) = (y, mo, d);
            while left > 0 {
                d += 1;
                if d > month_len(y, mo) {
                    d = 1;
                    mo += 1;
                    if mo > 12 {
                        mo = 1;
                        y += 1;
                    }
                }
                left -= 1;
            }
            Some((y, mo, d, h, mi, s))
        }
        "MONTHLY" => {
            let total = mo - 1 + n;
            let (y, mo) = (y + total / 12, total % 12 + 1);
            (d <= month_len(y, mo)).then_some((y, mo, d, h, mi, s))
        }
        _ => (d <= month_len(y + n, mo)).then_some((y + n, mo, d, h, mi, s)),
    }
}

/// The wall-clock fields of an instant at UTC, counted the slow way.
fn fields_of(ms: f64) -> (i64, i64, i64, i64, i64, i64) {
    let secs = (ms / 1000.0).floor() as i64;
    let (mut y, mut mo) = (1970, 1);
    let mut left = secs.div_euclid(86_400);
    loop {
        let len = if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) {
            366
        } else {
            365
        };
        if left < len {
            break;
        }
        left -= len;
        y += 1;
    }
    while left >= month_len(y, mo) {
        left -= month_len(y, mo);
        mo += 1;
    }
    let rest = secs.rem_euclid(86_400);
    (y, mo, left + 1, rest / 3600, rest / 60 % 60, rest % 60)
}

/// The calendar's lines for these events, and what a reader must make of them. A timed event repeats on its
/// UTC date, an all-day one on its WIB date; an UNTIL date runs to the end of that WIB day.
fn write(specs: &[Spec]) -> (Vec<String>, Vec<IcsEvent>) {
    let mut out = Vec::new();
    let mut expected = Vec::new();
    for spec in specs {
        let (params, value) = stamp(spec, spec.date);
        let all_day = matches!(spec.when, When::AllDay);
        let shift = if all_day { 7 } else { offset(spec) };
        let (y, mo, d, h, mi, s) = spec.date;
        let start = if all_day {
            at(y, mo, d, 0, 0, 0, 7)
        } else {
            at(y, mo, d, h, mi, s, shift)
        };
        let (days_long, minutes_long) = spec.length;
        let length = if all_day {
            days_long.max(1) as f64 * DAY
        } else {
            (days_long * 1440 + minutes_long) as f64 * 60_000.0
        };
        let local = |instant: f64| fields_of(instant + shift as f64 * HOUR);
        let mut lines = vec!["BEGIN:VEVENT".to_string()];
        if let Some(uid) = &spec.uid {
            lines.push(format!("UID:{uid}"));
        }
        lines.push(format!("SUMMARY:{}", escape(&spec.summary)));
        lines.push(format!("DTSTART{params}:{value}"));
        let end = match spec.end {
            End::None => {
                if all_day {
                    start + DAY
                } else {
                    start
                }
            }
            End::Same => {
                let (p, v) = stamp(spec, local(start + length));
                lines.push(format!("DTEND{p}:{v}"));
                start + length
            }
            End::Duration => {
                let text = if all_day {
                    format!("P{}D", days_long.max(1))
                } else {
                    format!("P{days_long}DT{}H{}M", minutes_long / 60, minutes_long % 60)
                };
                lines.push(format!("DURATION:{text}"));
                start + length
            }
        };
        let uid = spec
            .uid
            .clone()
            .unwrap_or_else(|| format!("{}", start as i64));
        let summary = spec
            .summary
            .trim_matches(|c: char| c.is_whitespace())
            .to_string();
        // Repeats step these fields: the WIB date of an all-day event, the UTC fields of a timed one.
        let base = if all_day {
            (y, mo, d, 0, 0, 0)
        } else {
            fields_of(start)
        };
        let instant = |(y, mo, d, h, mi, s): (i64, i64, i64, i64, i64, i64)| {
            if all_day {
                at(y, mo, d, 0, 0, 0, 7)
            } else {
                at(y, mo, d, h, mi, s, 0)
            }
        };
        let mut instants: Vec<f64> = Vec::new();
        match spec.repeat {
            Repeat::None => instants.push(start),
            Repeat::Count(freq, interval, count) => {
                lines.push(format!(
                    "RRULE:FREQ={freq};INTERVAL={interval};COUNT={count}"
                ));
                let mut n = 0;
                while (instants.len() as i64) < count {
                    if let Some(date) = step(base, freq, n * i64::from(interval)) {
                        instants.push(instant(date));
                    }
                    n += 1;
                }
            }
            Repeat::Until(freq, interval, count) => {
                // Until the WIB day of a later step (or the start's own).
                let mut last = start;
                for n in (1..=count * i64::from(interval)).rev() {
                    if let Some(date) = step(base, freq, n) {
                        last = instant(date);
                        break;
                    }
                }
                let (ly, lm, ld, ..) = fields_of(last + 7.0 * HOUR);
                lines.push(format!(
                    "RRULE:FREQ={freq};INTERVAL={interval};UNTIL={ly:04}{lm:02}{ld:02}"
                ));
                let until = at(ly, lm, ld, 0, 0, 0, 7) + DAY - 1.0;
                let mut n = 0;
                loop {
                    let k = n * i64::from(interval);
                    n += 1;
                    let Some(date) = step(base, freq, k) else {
                        continue;
                    };
                    let at = instant(date);
                    if at > until {
                        break;
                    }
                    instants.push(at);
                }
            }
        }
        let mut excluded = None;
        if let (Some(i), false) = (spec.exclude, matches!(spec.repeat, Repeat::None))
            && let Some(&at) = instants.get(i)
        {
            let (p, v) = stamp(spec, local(at));
            lines.push(format!("EXDATE{p}:{v}"));
            excluded = Some(at);
        }
        if spec.alarm {
            lines.extend([
                "BEGIN:VALARM".into(),
                "TRIGGER:-PT15M".into(),
                "SUMMARY:Pengingat".into(),
                "END:VALARM".into(),
            ]);
        }
        lines.push("END:VEVENT".into());
        out.extend(lines);
        for (i, at) in instants
            .iter()
            .copied()
            .filter(|&at| Some(at) != excluded)
            .enumerate()
        {
            expected.push(IcsEvent {
                uid: if i == 0 {
                    uid.clone()
                } else {
                    format!("{uid}@{}", at as i64)
                },
                summary: summary.clone(),
                start: at,
                end: at + (end - start),
                all_day,
            });
        }
    }
    (out, expected)
}

/// Folds a line at `width` octets with a space or a tab, as RFC 5545 writes long lines.
fn fold(line: &str, width: usize, tab: bool) -> String {
    let mut out = String::new();
    let mut taken = 0;
    for c in line.chars() {
        if taken + c.len_utf8() > width {
            out.push_str(if tab { "\r\n\t" } else { "\r\n " });
            taken = 1;
        }
        out.push(c);
        taken += c.len_utf8();
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn a_generated_calendar_reads_back_as_the_events_it_was_written_from(
        specs in proptest::collection::vec(spec(), 1..6),
        width in 8usize..80,
        tab in any::<bool>(),
        crlf in any::<bool>(),
        bom in any::<bool>(),
    ) {
        let (lines, expected) = write(&specs);
        let mut all = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//ITB//Kalender//ID".into()];
        all.extend(lines.iter().map(|l| fold(l, width, tab)));
        all.push("END:VCALENDAR".into());
        let mut text = all.join(if crlf { "\r\n" } else { "\n" });
        if !crlf {
            text = text.replace("\r\n ", "\n ").replace("\r\n\t", "\n\t");
        }
        if bom {
            text.insert(0, '\u{feff}');
        }
        prop_assert_eq!(parse_ics(&text).unwrap(), expected);
    }

    #[test]
    fn any_text_reads_or_is_refused_never_a_panic(text in "(BEGIN:VCALENDAR\r\n)?[ -~\r\n\t]{0,400}") {
        let _ = parse_ics(&text);
    }
}
