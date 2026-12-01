//! A course's meetings, merged across SIX and Edunex (`src/core/course-meetings.ts`), as far as Jadwal reads
//! them: meetings a lecturer announced only in Edunex text ("Pertemuan 03: Jumat, 09 Oktober 2026 Pkl. 15:00 -
//! 17:00 WIB"), the link posted for each, and a course's meetings with SIX's sessions, Edunex's Presence windows
//! and those announcements joined by day.

use crate::js::{locale_compare, sort_by, trim};
use crate::models::{Announcement, ClassSession, Material, PresenceSession, UnreadSession};
use crate::tasks::html_text;
use crate::wib::wib_day;
use regex::Regex;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const HOUR: f64 = 3_600_000.0;

/// A meeting a lecturer announced in a text material or an announcement.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnouncedMeeting {
    /// "Pertemuan 03" → 3.
    pub number: f64,
    pub start: f64,
    pub end: f64,
    /// What the text adds in brackets: "Online - Link meeting teams".
    pub note: Option<String>,
    pub online: bool,
    /// The online-class link posted for that meeting, when there is one.
    pub link: Option<String>,
}

fn month_number(name: &str) -> Option<i64> {
    Some(match name.to_lowercase().as_str() {
        "januari" | "jan" | "january" => 1,
        "februari" | "feb" | "february" => 2,
        "maret" | "mar" | "march" => 3,
        "april" | "apr" => 4,
        "mei" | "may" => 5,
        "juni" | "jun" | "june" => 6,
        "juli" | "jul" | "july" => 7,
        "agustus" | "agu" | "agt" | "ags" | "aug" | "august" => 8,
        "september" | "sep" | "sept" => 9,
        "oktober" | "okt" | "oct" | "october" => 10,
        "november" | "nov" => 11,
        "desember" | "des" | "dec" | "december" => 12,
        _ => return None,
    })
}

static ANNOUNCED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)Pertemuan\s+(?:ke[-\s]?)?([0-9]{1,2})\s*[:,.–-]?\s*(?:[A-Za-z']+\s*,\s*)?([0-9]{1,2})\s+([A-Za-z]+)\.?\s+([0-9]{4})",
        r"\s*,?\s*(?:(?:Pkl|Pukul|Jam)\.?\s*)?([0-9]{1,2})[.:]([0-9]{2})\s*(?:-|–|—|s\.?\s?d\.?|sampai)\s*([0-9]{1,2})[.:]([0-9]{2})",
        r"(?:\s*WIB)?(?:\s*\(([^)]*)\))?"
    ))
    .expect("the announced-meeting pattern")
});
static ONLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)online|daring|teams|zoom|meet|webex").expect("online"));
static MEETING_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)https://(?:teams\.microsoft\.com|teams\.live\.com|[\w-]+\.zoom\.us|zoom\.us|meet\.google\.com|[\w-]+\.webex\.com)/[^\s<>"')\]]+"#,
    )
    .expect("meeting link")
});

/// A wall-clock time in WIB; None for a date that doesn't exist.
fn wib(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> Option<f64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    let ms = crate::js::date_utc(
        year as f64,
        (month - 1) as f64,
        day as f64,
        (hour - 7) as f64,
        minute as f64,
        0.0,
    );
    let (_, _, d, ..) = crate::js::utc_fields(ms + 7.0 * HOUR)?;
    (d == day).then_some(ms)
}

fn is_note(material: &Material) -> bool {
    material.r#type == "text"
}

fn is_vicon(material: &Material) -> bool {
    matches!(
        material.r#type.as_str(),
        "ms-teams" | "zoom" | "google-meet" | "cloudx" | "webex"
    )
}

/// The online-meeting links (Teams, Zoom, Meet, Webex) in a text, in order.
pub fn meeting_links(text: &str) -> Vec<String> {
    MEETING_LINK
        .find_iter(text)
        .map(|m| {
            m.as_str()
                .trim_end_matches(['.', ',', ';', ':'])
                .to_string()
        })
        .collect()
}

/// The class's standing online-meeting link: the newest announcement that posts one.
pub fn class_meeting_link(announcements: &[Announcement]) -> Option<String> {
    let mut newest: Vec<&Announcement> = announcements.iter().collect();
    sort_by(&mut newest, &|a: &&Announcement, b: &&Announcement| {
        (b.posted_at.unwrap_or(0.0) - a.posted_at.unwrap_or(0.0))
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
    });
    newest
        .iter()
        .find_map(|item| meeting_links(&item.text).into_iter().next())
}

/// Meetings the lecturer announced in a text material or an announcement, with the link posted for each: one
/// per meeting number, the latest text about it winning.
pub fn announced_meetings(
    materials: &[Material],
    announcements: &[Announcement],
) -> Vec<AnnouncedMeeting> {
    let texts: Vec<(String, f64)> = materials
        .iter()
        .filter(|m| is_note(m) && m.content.as_deref().is_some_and(|c| !c.is_empty()))
        .map(|m| {
            (
                html_text(m.content.as_deref().unwrap_or("")),
                m.updated_at.or(m.posted_at).unwrap_or(0.0),
            )
        })
        .chain(
            announcements
                .iter()
                .map(|a| (a.text.clone(), a.posted_at.unwrap_or(0.0))),
        )
        .collect();
    let mut order: Vec<i64> = Vec::new();
    let mut found: BTreeMap<i64, (AnnouncedMeeting, f64)> = BTreeMap::new();
    for (text, at) in &texts {
        for hit in ANNOUNCED.captures_iter(text) {
            let n = |i: usize| hit[i].parse::<i64>().unwrap_or(0);
            let Some(month) = month_number(&hit[3]) else {
                continue;
            };
            let (Some(start), Some(end)) = (
                wib(n(4), month, n(2), n(5), n(6)),
                wib(n(4), month, n(2), n(7), n(8)),
            ) else {
                continue;
            };
            if end <= start {
                continue;
            }
            let number = n(1);
            if let Some((_, previous)) = found.get(&number)
                && *previous > *at
            {
                continue;
            }
            let note = hit
                .get(9)
                .map(|m| trim(m.as_str()))
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let online = ONLINE.is_match(note.as_deref().unwrap_or(""));
            if !found.contains_key(&number) {
                order.push(number);
            }
            found.insert(
                number,
                (
                    AnnouncedMeeting {
                        number: number as f64,
                        start,
                        end,
                        note,
                        online,
                        link: None,
                    },
                    *at,
                ),
            );
        }
    }
    let mut vicons: Vec<&Material> = materials
        .iter()
        .filter(|m| is_vicon(m) && m.content.as_deref().is_some_and(|c| !c.is_empty()))
        .collect();
    sort_by(&mut vicons, &|a: &&Material, b: &&Material| {
        (b.updated_at.unwrap_or(0.0) - a.updated_at.unwrap_or(0.0))
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
    });
    let class_link = class_meeting_link(announcements);
    let mut out: Vec<AnnouncedMeeting> = order
        .iter()
        .map(|number| {
            let mut meeting = found[number].0.clone();
            // The meeting's own online-class link, else the class's standing one.
            let own = Regex::new(&format!(r"(?i)(?-u:\b)Pertemuan\s*0*{number}(?-u:\b)"))
                .ok()
                .and_then(|named| vicons.iter().find(|m| named.is_match(&m.title)))
                .and_then(|m| m.content.clone());
            let link = own.or_else(|| meeting.online.then(|| class_link.clone()).flatten());
            meeting.online = meeting.online || link.is_some();
            meeting.link = link;
            meeting
        })
        .collect();
    sort_by(&mut out, &|a: &AnnouncedMeeting, b: &AnnouncedMeeting| {
        (a.start - b.start)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
    });
    out
}

/// A day SIX shows a class on that the app couldn't read, maybe this course's (ADR 0013): a meeting then may be
/// on SIX after all.
pub fn may_be_in_six(unread: &[UnreadSession], code: &str, start: f64) -> bool {
    let day = wib_day(start);
    unread
        .iter()
        .any(|one| one.day == day && one.code.as_deref().is_none_or(|c| c == code))
}

/// One course's meeting: SIX's session (the official time and room), Edunex's Presence window, the lecturer's
/// announcement.
#[derive(Debug, Clone, PartialEq)]
pub struct Meeting {
    pub key: String,
    pub start: f64,
    pub end: f64,
    pub six: Option<ClassSession>,
    pub presence: Option<PresenceSession>,
    pub announced: Option<AnnouncedMeeting>,
    /// SIX's timetable for that month was read (from its own page) and doesn't list this meeting.
    pub not_in_six: bool,
}

fn overlap(start: f64, end: f64, other_start: f64, other_end: f64) -> f64 {
    end.min(other_end) - start.max(other_start)
}

/// One course's meetings in time order (`courseMeetings`). `six_sessions` is SIX's whole timetable, or None while
/// SIX isn't connected; `six_months` the months whose own timetable page was read.
pub fn course_meetings(
    code: &str,
    presence: &[PresenceSession],
    six_sessions: Option<&[ClassSession]>,
    announced: &[AnnouncedMeeting],
    six_months: &[String],
    unread: &[UnreadSession],
) -> Vec<Meeting> {
    let mut meetings: Vec<Meeting> = presence
        .iter()
        .map(|p| Meeting {
            key: format!("p{}", crate::json::number_to_string(p.id)),
            start: p.start,
            end: p.end,
            six: None,
            presence: Some(p.clone()),
            announced: None,
            not_in_six: false,
        })
        .collect();
    let own: Vec<&ClassSession> = six_sessions
        .unwrap_or(&[])
        .iter()
        .filter(|s| s.course_code == code)
        .collect();
    for session in &own {
        let day: Vec<&&ClassSession> = own
            .iter()
            .filter(|s| wib_day(s.start) == wib_day(session.start))
            .collect();
        let closest = |m: &Meeting| -> Option<String> {
            let mut best: &ClassSession = day[0];
            for b in &day[1..] {
                if overlap(m.start, m.end, b.start, b.end)
                    > overlap(m.start, m.end, best.start, best.end)
                {
                    best = b;
                }
            }
            (overlap(m.start, m.end, best.start, best.end) > 0.0).then(|| best.id.clone())
        };
        let mut same_day: Vec<usize> = (0..meetings.len())
            .filter(|&i| {
                let m = &meetings[i];
                m.six.is_none()
                    && m.presence.is_some()
                    && wib_day(m.start) == wib_day(session.start)
                    && (day.len() == 1 || closest(m).as_deref() == Some(session.id.as_str()))
            })
            .collect();
        sort_by(&mut same_day, &|a: &usize, b: &usize| {
            let (a, b) = (&meetings[*a], &meetings[*b]);
            (overlap(b.start, b.end, session.start, session.end)
                - overlap(a.start, a.end, session.start, session.end))
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
        });
        match same_day.first() {
            Some(&i) => {
                let m = &mut meetings[i];
                m.six = Some((*session).clone());
                m.start = session.start;
                m.end = session.end;
            }
            None => meetings.push(Meeting {
                key: format!("s{}", session.id),
                start: session.start,
                end: session.end,
                six: Some((*session).clone()),
                presence: None,
                announced: None,
                not_in_six: false,
            }),
        }
    }
    for item in announced {
        match meetings
            .iter_mut()
            .find(|m| m.announced.is_none() && wib_day(m.start) == wib_day(item.start))
        {
            Some(m) => m.announced = Some(item.clone()),
            None => meetings.push(Meeting {
                key: format!("a{}", crate::json::number_to_string(item.start)),
                start: item.start,
                end: item.end,
                six: None,
                presence: None,
                announced: Some(item.clone()),
                not_in_six: false,
            }),
        }
    }
    let read: &[String] = if six_sessions.is_some() {
        six_months
    } else {
        &[]
    };
    for meeting in &mut meetings {
        meeting.not_in_six = meeting.six.is_none()
            && read.iter().any(|m| *m == wib_day(meeting.start)[..7])
            && !may_be_in_six(unread, code, meeting.start);
    }
    sort_by(&mut meetings, &|a: &Meeting, b: &Meeting| {
        (a.start - b.start)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| locale_compare(&a.key, &b.key))
    });
    meetings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wib_iso(iso: &str) -> f64 {
        let n = |r: std::ops::Range<usize>| crate::js::number(&iso[r]);
        crate::js::date_utc(n(0..4), n(5..7) - 1.0, n(8..10), n(11..13), n(14..16), 0.0)
            - 7.0 * HOUR
    }

    fn announcement(text: &str) -> Announcement {
        serde_json::from_value(serde_json::json!({
            "id": 1, "courseId": 95326, "text": text, "author": null, "postedAt": wib_iso("2026-10-01T10:00")
        }))
        .unwrap()
    }

    #[test]
    fn an_announced_meeting_is_read_with_its_time_note_and_class_link() {
        let mut a = announcement(
            "Pertemuan 03: Jumat, 09 Oktober 2026 Pkl. 15:00 - 17:00 WIB (Online - Link meeting teams)",
        );
        a.text
            .push_str(" Link kelas: https://teams.microsoft.com/l/meetup-join/abc.");
        let found = announced_meetings(&[], &[a]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].number, 3.0);
        assert_eq!(found[0].start, wib_iso("2026-10-09T15:00"));
        assert_eq!(found[0].end, wib_iso("2026-10-09T17:00"));
        assert!(found[0].online);
        assert_eq!(
            found[0].link.as_deref(),
            Some("https://teams.microsoft.com/l/meetup-join/abc")
        );
    }

    #[test]
    fn a_date_that_does_not_exist_or_ends_before_it_starts_is_not_a_meeting() {
        let found = announced_meetings(
            &[],
            &[announcement(
                "Pertemuan 04: 31 November 2026 Pkl. 15:00 - 17:00. Pertemuan 05: 2 Desember 2026 Pkl. 15:00 - 13:00",
            )],
        );
        assert!(found.is_empty());
    }

    #[test]
    fn a_meeting_on_a_month_six_read_without_its_session_is_not_in_six_unless_six_has_an_unread_class_then()
     {
        let a = announced_meetings(
            &[],
            &[announcement(
                "Pertemuan 03: Jumat, 09 Oktober 2026 Pkl. 15:00 - 17:00 WIB",
            )],
        );
        let months = vec!["2026-10".to_string()];
        let none: Vec<ClassSession> = Vec::new();
        let m = course_meetings("II4091", &[], Some(&none), &a, &months, &[]);
        assert!(m[0].not_in_six);
        let m = course_meetings("II4091", &[], None, &a, &months, &[]);
        assert!(!m[0].not_in_six);
        let unread: UnreadSession = serde_json::from_value(
            serde_json::json!({ "day": "2026-10-09", "row": "?", "code": null }),
        )
        .unwrap();
        let m = course_meetings("II4091", &[], Some(&none), &a, &months, &[unread]);
        assert!(!m[0].not_in_six);
    }
}
