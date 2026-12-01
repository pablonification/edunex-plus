//! ITB's academic calendar (Kalender Pendidikan, `itb/calendar.ts`), from the public iCalendar feed SIX's
//! home page links to. Read once a day; each event gets a kind the rest of the app reasons with (lecture
//! period, exam weeks, registration…).

use super::client::PublicClient;
use super::ics::{IcsEvent, parse_ics};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::sources::source::{Datasets, Feed, SourceContext};
use edunex_core::hash_of_serialize;
use edunex_core::js;
use edunex_core::models::datasets::ItbCalendar;
use edunex_core::models::{AcademicCalendar, CalendarEvent, CalendarKind};
use regex::Regex;
use std::sync::{Arc, LazyLock, Mutex};

/// The short link on SIX's home page ("Kalender Pendidikan ITB (iCalendar)"); it redirects to the current
/// file (`ITB_CALENDAR_FEED` in `src/core/links.ts`).
pub const CALENDAR_URL: &str = "https://goitb.id/KalenderPendidikan-ics";

const HOUR: Millis = 3_600_000;
/// A copy younger than this is used as is.
const FRESH: Millis = 20 * HOUR;
const WIB: f64 = 7.0 * 3_600_000.0;
/// An unchanged calendar is stored again only once the date it says it was checked is this old: each new
/// copy redraws every screen and plan that reads it, for a line that says "checked 3 days ago".
const RECHECKED: Millis = 3 * 24 * HOUR;

/// Title patterns, checked in order; the first match wins.
static KINDS: LazyLock<Vec<(Regex, CalendarKind)>> =
    LazyLock::new(|| {
        use CalendarKind::*;
        [
        (r"hari pertama masa (perkuliahan|kuliah)", LectureStart),
        (r"hari terakhir masa (perkuliahan|kuliah)", LectureEnd),
        (r"ujian tengah semester", Uts),
        (r"ujian akhir semester", Uas),
        (r"(perubahan|penggantian) rencana studi|\((urs|prs)\)", Urs),
        (
            r"(pendaftaran|pengisian) rencana studi|\(drs\)|pendaftaran semester (antara|pendek)",
            Drs,
        ),
        (r"pembayaran biaya pendidikan", UktDeadline),
        (r"kuesioner evaluasi perkuliahan", Questionnaire),
        // "Pemasukan Nilai Akhir Mata Kuliah", and the older "Pemasukan Nilai Mata Kuliah" (not "Nilai Konversi").
        (r"pemasukan nilai (akhir|mata kuliah)", GradeDeadline),
        (r"perubahan nilai", GradeChangeDeadline),
        (r"pemantauan dan evaluasi (akademik|kemajuan studi)", ProgressCheck),
        (r"^libur(?-u:\b)", Holiday),
        (r"pengajuan cuti", Leave),
        (r"perpanjangan waktu studi", StudyExtension),
        (
            r"yudisium|wisuda|penerbitan ijazah|administrasi kelulusan",
            Graduation,
        ),
    ]
    .into_iter()
    .map(|(pattern, kind)| (Regex::new(pattern).unwrap(), kind))
    .collect()
    });

pub fn kind_of(title: &str) -> CalendarKind {
    let lower = title.to_lowercase();
    KINDS
        .iter()
        .find(|(pattern, _)| pattern.is_match(&lower))
        .map_or(CalendarKind::Other, |(_, kind)| *kind)
}

/// JavaScript's `\s`.
const SPACE: &str = r"[\t\n\x0B\x0C\r \u{a0}\u{1680}\u{2000}-\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}]";

static REGULAR: LazyLock<Regex> = LazyLock::new(|| {
    // The flags JavaScript's /i has without /u: ASCII letters only fold.
    Regex::new(&format!(
        r"(?i-u:semester) ((?i-u:II)|(?i-u:I)){SPACE}*-{SPACE}*([0-9]{{4}})/[0-9]{{4}}"
    ))
    .unwrap()
});
static SHORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i-u:semester) (?:(?i-u:antara)|(?i-u:pendek))(?-u:\b)[^0-9]*([0-9]{4})/[0-9]{4}")
        .unwrap()
});

/// "Semester I-2026/2027" → "2026-1", "Semester II-…" → "2026-2", "Semester Antara (Pendek) 2026/2027" →
/// "2026-3".
pub fn term_of(title: &str) -> Option<String> {
    if let Some(regular) = REGULAR.captures(title) {
        let half = if regular[1].eq_ignore_ascii_case("II") {
            2
        } else {
            1
        };
        return Some(format!("{}-{half}", &regular[2]));
    }
    SHORT
        .captures(title)
        .map(|short| format!("{}-3", &short[1]))
}

/// The WIB day an instant falls on ("2026-10-12"); JavaScript throws for an invalid date.
fn day_of(ms: f64) -> Result<String, EngineError> {
    js::iso_string(ms + WIB)
        .map(|iso| iso.chars().take(10).collect())
        .ok_or_else(|| EngineError::new(ErrorKind::Failed, "Invalid time value"))
}

/// Reads the feed's text into the app's calendar; anything that isn't a calendar is a vendor change.
pub fn read_calendar(text: &str, checked_at: f64) -> Result<AcademicCalendar, EngineError> {
    let raw = parse_ics(text).map_err(|error| {
        EngineError::new(ErrorKind::VendorChanged, format!("ITB's calendar: {error}"))
    })?;
    calendar_of(raw, checked_at)
}

fn calendar_of(raw: Vec<IcsEvent>, checked_at: f64) -> Result<AcademicCalendar, EngineError> {
    if raw.is_empty() {
        return Err(EngineError::new(
            ErrorKind::VendorChanged,
            "ITB's calendar has no events",
        ));
    }
    let mut events = raw
        .into_iter()
        .map(|e| {
            Ok(CalendarEvent {
                kind: kind_of(&e.summary),
                term: term_of(&e.summary),
                first_day: day_of(e.start)?,
                last_day: day_of(if e.end > e.start {
                    e.end - 1.0
                } else {
                    e.start
                })?,
                id: e.uid,
                title: e.summary,
                start: e.start,
                end: e.end,
                all_day: e.all_day,
            })
        })
        .collect::<Result<Vec<_>, EngineError>>()?;
    js::sort_by(&mut events, &|a: &CalendarEvent, b: &CalendarEvent| {
        // `a.start - b.start || a.title.localeCompare(b.title)`: a NaN difference falls through to the title.
        let by_start = a.start - b.start;
        if by_start < 0.0 {
            std::cmp::Ordering::Less
        } else if by_start > 0.0 {
            std::cmp::Ordering::Greater
        } else {
            js::locale_compare(&a.title, &b.title)
        }
    });
    Ok(AcademicCalendar { checked_at, events })
}

pub fn register_calendar_feed(context: &Arc<dyn SourceContext>) {
    let client = PublicClient::new(
        context.transport(),
        context.clock(),
        &context.user_agent(),
        "ITB's calendar",
        0,
        None,
        false,
    );
    // When this run of the app last read the calendar, changed or not (an unchanged one isn't stored again).
    let checked_at = Arc::new(Mutex::new(0.0_f64));
    let ctx = context.clone();
    let mut feed = Feed::new("itb.calendar", 24 * HOUR, HOUR, move |current, _read| {
        let cached = ctx.get::<ItbCalendar>();
        let now = ctx.clock().now() as f64;
        let last = *checked_at.lock().expect("checked");
        if let Some(cached) = &cached
            && now - cached.checked_at.max(last) < FRESH as f64
        {
            return Ok(());
        }
        let text = client.text(CALENDAR_URL, "text/calendar", None)?;
        if !current() {
            return Ok(());
        }
        let read = read_calendar(&text, ctx.clock().now() as f64)?;
        if !current() {
            return Ok(());
        }
        *checked_at.lock().expect("checked") = read.checked_at;
        // The same events as stored: the stored copy again, so it counts as read but nothing is redrawn, unless
        // the date it says it was checked is getting old.
        let same = cached.as_ref().is_some_and(|cached| {
            read.checked_at - cached.checked_at < RECHECKED as f64
                && hash_of_serialize(&read.events).ok() == hash_of_serialize(&cached.events).ok()
        });
        ctx.set::<ItbCalendar>(
            if same {
                cached.as_ref().unwrap()
            } else {
                &read
            },
            &[],
        )?;
        Ok(())
    });
    // A pull to refresh leaves a calendar read within the day alone (the phone), as the read itself does.
    feed.refresh_after = Some(FRESH);
    context.feed(feed);
}
