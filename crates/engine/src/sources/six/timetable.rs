//! SIX's month timetable (`/app/mahasiswa:{nim}+{term}/kelas/jadwal/mahasiswa/{id}?bulan=YYYYMM`,
//! `six/timetable.ts`): a Monday-first grid of days, each with its meetings (SIX's meeting id, time, course,
//! activity and room). Times are WIB. The grid stays strict: its rows, the day numbers, the weekdays they
//! fall on and the month it names. A meeting it can't read is left out and its day marked, so that day is
//! never shown as free (ADR 0013).

use super::dates::{DAY, MINUTE, WIB, iso_day, parts, utc};
use super::html::{changed, clean, is_course_code, parse};
use crate::clock::Millis;
use crate::errors::EngineError;
use crate::html::Node;
use crate::sources::skipped::{SkipList, Skipped, row_text};
use edunex_core::model_support::True;
use edunex_core::models::{ClassSession, UnreadSession};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq)]
pub struct TimetablePage {
    /// The month shown, "202610".
    pub month: String,
    /// The months SIX offers for this term, from its tabs.
    pub months: Vec<String>,
    pub sessions: Vec<ClassSession>,
    /// The meetings it shows that the app couldn't read, by day.
    pub unread: Vec<UnreadSession>,
}

const PAGE: &str = "jadwal";
static MONTH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[?&]bulan=([0-9]{4})([0-9]{2})(?-u:\b)").unwrap());
/// A meeting's time as SIX shows it in a day: "08:00-09:30".
static TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]{1,2}:[0-9]{2}\s*-\s*[0-9]{1,2}:[0-9]{2}").unwrap());
static TIME_AT_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{1,2}:[0-9]{2}\s*-\s*[0-9]{1,2}:[0-9]{2}").unwrap());
static TIME_PARTS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]{1,2}):([0-9]{2})\s*-\s*([0-9]{1,2}):([0-9]{2})").unwrap());
static DAY_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{1,2})(?-u:\b)").unwrap());
static CODE_IN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)([A-Z]{2}[0-9]{4})(?-u:\b)").unwrap());
static PLAIN_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?)\s*\(([^()]+)\)$").unwrap());
static MEETING_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/pertemuan/([0-9]+)/").unwrap());
static COURSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Z]{2}[0-9]{4})\s+(\S.*)$").unwrap());
static ACTIVITY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^()]+)\)$").unwrap());

fn time_of(text: &str) -> Option<String> {
    TIME.find(text)
        .map(|m| m.as_str().chars().filter(|c| !c.is_whitespace()).collect())
}

/// "202610" for a moment, in WIB.
pub fn wib_month(ms: Millis) -> String {
    let p = parts(ms + WIB);
    format!("{}{:02}", p.year, p.month_index + 1)
}

/// The month after "202612": "202701".
pub fn next_month(month: &str) -> String {
    let year: i64 = month[..4].parse().unwrap_or(0);
    let index: i64 = month[4..].parse().unwrap_or(0);
    if index == 12 {
        format!("{}01", year + 1)
    } else {
        format!("{year}{:02}", index + 1)
    }
}

/// Reads one month page. `requested` is the month asked for, used only when SIX doesn't mark one.
pub fn read_timetable(
    html: &str,
    requested: &str,
    skipped: &Skipped,
) -> Result<TimetablePage, EngineError> {
    let mut list = skipped.list();
    let page = read_month(html, requested, &mut list)?;
    list.done()?;
    Ok(page)
}

/// `text` cut before each time it shows (JavaScript's `split(/(?=\bTIME)/)`): one piece per meeting.
fn split_before_times(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut from = 0;
    for (at, _) in text.char_indices().skip(1) {
        let before = text[..at].chars().next_back().unwrap_or(' ');
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if !word(before) && TIME_AT_START.is_match(&text[at..]) {
            pieces.push(&text[from..at]);
            from = at;
        }
    }
    pieces.push(&text[from..]);
    pieces
}

/// One month page, its meetings read into `list`: the caller says when the read is done.
pub fn read_month(
    html: &str,
    requested: &str,
    list: &mut SkipList<'_>,
) -> Result<TimetablePage, EngineError> {
    let doc = parse(html);
    let root = doc.root();
    let tab_month = |el: Node<'_>| {
        MONTH
            .captures(&clean(el.attr("href").unwrap_or("")))
            .map(|m| format!("{}{}", &m[1], &m[2]))
    };
    let months: Vec<String> = root
        .find("ul.nav-tabs a[href]")
        .iter()
        .filter_map(tab_month)
        .collect();
    let month = root
        .find("ul.nav-tabs li.active a[href]")
        .iter()
        .find_map(tab_month)
        .unwrap_or_else(|| requested.to_string());

    let grid = root
        .find("table")
        .filter(|table| !table.find("td").is_empty() && table.find("thead th").len() >= 5)
        .first();
    let rows: Vec<Node<'_>> = grid
        .map(|grid| {
            grid.find("tr")
                .filter(|tr| tr.children().iter().any(|c| c.tag() == "td"))
                .to_vec()
        })
        .unwrap_or_default();
    if rows.is_empty() {
        return Err(changed(PAGE, "the month grid is missing"));
    }

    // The grid starts on the Monday of the month's first week, which can still be in the month before.
    let mut year: i64 = month.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
    let mut index: i64 = month
        .get(4..)
        .and_then(|m| m.parse::<i64>().ok())
        .unwrap_or(0)
        - 1;
    let mut previous_day = 0;
    let mut in_month = false;
    let mut sessions = Vec::new();
    let mut unread = Vec::new();
    for tr in rows {
        let tds: Vec<Node<'_>> = tr
            .children()
            .into_iter()
            .filter(|c| c.tag() == "td")
            .collect();
        for (column, td) in tds.into_iter().enumerate() {
            let divs: Vec<Node<'_>> = td
                .children()
                .into_iter()
                .filter(|c| c.tag() == "div")
                .collect();
            let first = divs.first().map(|d| clean(&d.text())).unwrap_or_default();
            let day: i64 = DAY_NUMBER
                .captures(&first)
                .and_then(|m| m[1].parse().ok())
                .unwrap_or(0);
            if !(1..=31).contains(&day) {
                return Err(changed(PAGE, "a day without its date"));
            }
            if previous_day == 0 && day > 7 {
                index -= 1;
            } else if day < previous_day {
                index += 1;
            }
            previous_day = day;
            let date = utc(year, index, day, 0, 0, 0);
            let shown = parts(date);
            if shown.day != day || shown.weekday != (column as i64 + 1) % 7 {
                return Err(changed(PAGE, "the days don't line up with the weekdays"));
            }
            year = shown.year;
            index = shown.month_index;
            if format!("{year}{:02}", index + 1) == month {
                in_month = true;
            }
            // A meeting it can't read is left out, its day marked: a day with one is never shown as free.
            let mut left_out = |text: &str, code: Option<String>| {
                unread.push(UnreadSession {
                    day: iso_day(date),
                    row: row_text(text),
                    code,
                })
            };
            let meetings = td.find("a[data-url*='/pertemuan/']").to_vec();
            // A class SIX greys out without a link (one run by another program): read from its text.
            let plain: Vec<Node<'_>> = td
                .find("div[title] > span.text-muted")
                .filter(|el| TIME.is_match(&clean(&el.text())))
                .to_vec();
            for span in &plain {
                let text = clean(&span.text());
                match list.item_with(
                    || format!("{day} · {text}"),
                    || read_plain_class(*span, date),
                )? {
                    Some(session) => sessions.push(session),
                    None => left_out(&text, code_in(&text)),
                }
            }
            for link in &meetings {
                let text = clean(&link.text());
                match list.item_with(|| format!("{day} · {text}"), || read_meeting(*link, date))? {
                    Some(session) => sessions.push(session),
                    None => left_out(
                        &text,
                        code_in(&clean(link.attr("data-kuliah").unwrap_or(""))),
                    ),
                }
            }
            // Every time shown in a day is a meeting: one without a meeting the app can open is left out
            // too, as the piece of the day's text from its time on.
            let said = clean(&divs.iter().skip(1).map(|d| d.text()).collect::<String>());
            let mut linked: Vec<Option<String>> = meetings
                .iter()
                .chain(plain.iter())
                .map(|el| time_of(&clean(&el.text())))
                .collect();
            let loose: Vec<&str> = split_before_times(&said)
                .into_iter()
                .map(crate::html::js_trim)
                .filter(|piece| {
                    let Some(time) = time_of(piece) else {
                        return false;
                    };
                    match linked
                        .iter()
                        .position(|t| t.as_deref() == Some(time.as_str()))
                    {
                        None => true,
                        Some(at) => {
                            linked.remove(at);
                            false
                        }
                    }
                })
                .collect();
            let times = TIME.find_iter(&said).count();
            let extra = times as i64 - meetings.len() as i64 - plain.len() as i64;
            for i in 0..extra.max(0) as usize {
                let piece = loose.get(i).copied().unwrap_or(&said);
                list.item_with(
                    || format!("{day} · {piece}"),
                    || Err::<(), _>(changed(PAGE, "a time without its meeting")),
                )?;
                left_out(piece, code_in(piece));
            }
        }
    }
    if !in_month {
        return Err(changed(PAGE, "the grid doesn't show the month it names"));
    }
    Ok(TimetablePage {
        month,
        months,
        sessions,
        unread,
    })
}

/// The course code a meeting the app couldn't read shows plainly first ("DK4073 Komunikasi…"), if any.
fn code_in(text: &str) -> Option<String> {
    CODE_IN
        .captures(text)
        .map(|m| m[1].to_string())
        .filter(|code| is_course_code(code))
}

/// A class SIX shows without a link: its course and activity from its title, its code shown bold.
fn read_plain_class(span: Node<'_>, day: Millis) -> Result<ClassSession, EngineError> {
    let title_text = clean(span.parent().and_then(|p| p.attr("title")).unwrap_or(""));
    let title = PLAIN_TITLE.captures(&title_text);
    let code = clean(
        &span
            .find("strong")
            .first()
            .map(|s| s.text())
            .unwrap_or_default(),
    );
    let Some(title) = title.filter(|_| is_course_code(&code)) else {
        return Err(changed(
            PAGE,
            "a class without its course, code or activity",
        ));
    };
    let activity = crate::html::js_trim(&title[2]).to_string();
    let small = span
        .find("small")
        .first()
        .map(|s| s.text())
        .unwrap_or_default();
    let line = clean(&if small.is_empty() { span.text() } else { small });
    let (start, end, room) = time_and_room(&line, &activity, day)?;
    Ok(ClassSession {
        id: format!("nolink:{code}:{start}"),
        course_code: code,
        course_name: title[1].to_string(),
        start: start as f64,
        end: end as f64,
        activity,
        room,
        no_meeting: Some(True),
    })
}

fn read_meeting(link: Node<'_>, day: Millis) -> Result<ClassSession, EngineError> {
    let id = MEETING_ID
        .captures(link.attr("data-url").unwrap_or(""))
        .map(|m| m[1].to_string());
    let kuliah = clean(link.attr("data-kuliah").unwrap_or(""));
    let course = COURSE.captures(&kuliah);
    let small = link
        .find("small")
        .first()
        .map(|s| s.text())
        .unwrap_or_default();
    let text = clean(&if small.is_empty() { link.text() } else { small });
    let has_time = TIME_PARTS.is_match(&text);
    let title = clean(link.parent().and_then(|p| p.attr("title")).unwrap_or(""));
    let activity = ACTIVITY
        .captures(&title)
        .map(|m| crate::html::js_trim(&m[1]).to_string())
        .filter(|a| !a.is_empty());
    let (Some(id), Some(course), true, Some(activity)) = (id, course, has_time, activity) else {
        return Err(changed(
            PAGE,
            "a meeting without its id, course, time or activity",
        ));
    };
    if !is_course_code(&course[1]) {
        return Err(changed(
            PAGE,
            "a meeting without its id, course, time or activity",
        ));
    }
    let shown_code = clean(
        &link
            .find("strong")
            .first()
            .map(|s| s.text())
            .unwrap_or_default(),
    );
    if !shown_code.is_empty() && shown_code != course[1] {
        return Err(changed(PAGE, "a meeting's course codes disagree"));
    }
    let (start, end, room) = time_and_room(&text, &activity, day)?;
    Ok(ClassSession {
        id,
        course_code: course[1].to_string(),
        course_name: course[2].to_string(),
        start: start as f64,
        end: end as f64,
        activity,
        room,
        no_meeting: None,
    })
}

/// A meeting's time and room from its line: "08:00-10:00 KL2103 Geoteknik Ke... (Kuliah KL -2)".
fn time_and_room(
    text: &str,
    activity: &str,
    day: Millis,
) -> Result<(Millis, Millis, Option<String>), EngineError> {
    let Some(time) = TIME_PARTS.captures(text) else {
        return Err(changed(PAGE, "a meeting without its time"));
    };
    // The room follows the activity at the end of the line: "(Kuliah R.SG PWK LT.6)", or "(Kuliah)".
    let opens = text.rfind(&format!("({activity}"));
    let after = opens.map(|at| &text[at + activity.len() + 1..]);
    let fits = after.is_some_and(|after| {
        after == ")"
            || (after.ends_with(')') && after.starts_with(|c: char| crate::html::is_js_space(c)))
    });
    let (Some(after), true) = (after, fits) else {
        return Err(changed(PAGE, "a meeting without its activity and room"));
    };
    let room = clean(&after[..after.len() - 1]);
    let room = (!room.is_empty()).then_some(room);

    let n = |i: usize| time[i].parse::<i64>().unwrap_or(99);
    let (hour_start, minute_start, hour_end, minute_end) = (n(1), n(2), n(3), n(4));
    if hour_start > 23 || hour_end > 24 || minute_start > 59 || minute_end > 59 {
        return Err(changed(PAGE, "a meeting at an impossible time"));
    }
    let start = day + (hour_start * 60 + minute_start) * MINUTE - WIB;
    let mut end = day + (hour_end * 60 + minute_end) * MINUTE - WIB;
    if end < start {
        end += DAY;
    }
    Ok((start, end, room))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_and_pieces() {
        assert_eq!(next_month("202612"), "202701");
        assert_eq!(next_month("202609"), "202610");
        assert_eq!(wib_month(utc(2026, 8, 30, 17, 0, 0)), "202610");
        assert_eq!(
            split_before_times("8 07:00-08:00 A (K) 09:00 - 10:00 B"),
            ["8 ", "07:00-08:00 A (K) ", "09:00 - 10:00 B"]
        );
        assert_eq!(split_before_times("07:00-08:00 A"), ["07:00-08:00 A"]);
    }
}
