//! Meetings a lecturer announced only in Edunex text, and a course's meetings merged across SIX and Edunex,
//! from `core/course-meetings.ts` and `core/course-materials.ts` (`htmlText`), as far as the alerts need
//! them. Copied until `crates/core` has them.

use super::js::{collapse_spaces, sort_by, trim};
use super::time::{wib_day, wib_time};
use edunex_core::models::{Announcement, ClassSession, Material, PresenceSession, UnreadSession};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The text of a lecturer's HTML, roughly (`htmlText`).
pub fn html_text(html: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    static NBSP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&nbsp;|&#160;").unwrap());
    static AMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&amp;").unwrap());
    static LT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&lt;").unwrap());
    static GT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&gt;").unwrap());
    static QUOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&quot;").unwrap());
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#([0-9]+);").unwrap());
    let text = without_scripts(html);
    let text = TAG.replace_all(&text, " ");
    let text = NBSP.replace_all(&text, " ");
    let text = AMP.replace_all(&text, "&");
    let text = LT.replace_all(&text, "<");
    let text = GT.replace_all(&text, ">");
    let text = QUOT.replace_all(&text, "\"");
    let text = CODE.replace_all(&text, |c: &regex::Captures| {
        let n: f64 = c[1].parse().unwrap_or(f64::INFINITY);
        match (n > 0.0 && n <= 0x10ffff as f64)
            .then(|| char::from_u32(n as u32))
            .flatten()
        {
            Some(ch) => ch.to_string(),
            // A lone surrogate: JS keeps it as one unit; the nearest Rust text is the replacement character.
            None if n > 0.0 && n <= 0x10ffff as f64 => "\u{fffd}".to_string(),
            None => " ".to_string(),
        }
    });
    trim(&collapse_spaces(&text)).to_string()
}

/// `html.replace(/<(script|style)\b[\s\S]*?<\/\1>/gi, " ")`, with the backreference by hand.
fn without_scripts(html: &str) -> String {
    static OPEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<(script|style)(?-u:\b)").unwrap());
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    while let Some(open) = OPEN.captures_at(html, at) {
        let whole = open.get(0).unwrap();
        let name = open[1].to_string();
        // The closing tag as written: the backreference matches the name in any case under /i.
        let lower = html[whole.end()..].to_ascii_lowercase();
        let close = format!("</{}>", name.to_ascii_lowercase());
        match lower.find(&close) {
            Some(rel) => {
                out.push_str(&html[at..whole.start()]);
                out.push(' ');
                at = whole.end() + rel + close.len();
            }
            None => {
                // No end: the regex tries the next "<script" further on.
                out.push_str(&html[at..whole.end()]);
                at = whole.end();
            }
        }
    }
    out.push_str(&html[at..]);
    out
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

/// A meeting a lecturer announced: "Pertemuan 03: Jumat, 09 Oktober 2026 Pkl. 15:00 - 17:00 WIB (Online)".
#[derive(Debug, Clone, PartialEq)]
pub struct AnnouncedMeeting {
    pub number: f64,
    pub start: f64,
    pub end: f64,
    pub note: Option<String>,
    pub online: bool,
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
    .unwrap()
});
static ONLINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)online|daring|teams|zoom|meet|webex").unwrap());
static MEETING_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)https://(?:teams\.microsoft\.com|teams\.live\.com|[\w-]+\.zoom\.us|zoom\.us|meet\.google\.com|[\w-]+\.webex\.com)/[^\s<>"')\]]+"#,
    )
    .unwrap()
});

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

/// Meetings the lecturer announced in a text material or an announcement, one per meeting number.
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
    // By number, in the order first found (a Map in TS).
    let mut order: Vec<i64> = Vec::new();
    let mut found: BTreeMap<i64, (AnnouncedMeeting, f64)> = BTreeMap::new();
    for (text, at) in &texts {
        for hit in ANNOUNCED.captures_iter(text) {
            let n = |i: usize| hit[i].parse::<i64>().unwrap_or(0);
            let Some(month) = month_number(&hit[3]) else {
                continue;
            };
            let (start, end) = (
                wib_time(n(4), month, n(2), n(5), n(6)),
                wib_time(n(4), month, n(2), n(7), n(8)),
            );
            let (Some(start), Some(end)) = (start, end) else {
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
            let own = Regex::new(&format!(r"(?i)(?-u:\b)Pertemuan\s*0*{number}(?-u:\b)"))
                .ok()
                .and_then(|named| vicons.iter().find(|m| named.is_match(&m.title)))
                .and_then(|m| m.content.clone());
            let link = own.or_else(|| {
                if meeting.online {
                    class_link.clone()
                } else {
                    None
                }
            });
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

/// One course's meeting, merged (`Meeting`): the parts `meetingsOutsideSix` reads.
#[derive(Debug, Clone)]
struct Meeting {
    key: String,
    start: f64,
    end: f64,
    six: bool,
    presence: bool,
    announced: Option<AnnouncedMeeting>,
    not_in_six: bool,
}

/// A day SIX shows a class on that the app couldn't read, maybe this course's (ADR 0013).
pub fn may_be_in_six(unread: &[UnreadSession], code: &str, start: f64) -> bool {
    let day = wib_day(start);
    unread
        .iter()
        .any(|one| one.day == day && one.code.as_deref().is_none_or(|c| c == code))
}

fn overlap(start: f64, end: f64, other_start: f64, other_end: f64) -> f64 {
    end.min(other_end) - start.max(other_start)
}

/// `courseMeetings`, as far as which meetings SIX doesn't list.
fn course_meetings(
    code: &str,
    presence: &[PresenceSession],
    six_sessions: &[ClassSession],
    announced: &[AnnouncedMeeting],
    six_months: &[String],
) -> Vec<Meeting> {
    let mut meetings: Vec<Meeting> = presence
        .iter()
        .map(|p| Meeting {
            key: format!("p{}", edunex_core::json::number_to_string(p.id)),
            start: p.start,
            end: p.end,
            six: false,
            presence: true,
            announced: None,
            not_in_six: false,
        })
        .collect();
    let own: Vec<&ClassSession> = six_sessions
        .iter()
        .filter(|s| s.course_code == code)
        .collect();
    for session in &own {
        let day: Vec<&&ClassSession> = own
            .iter()
            .filter(|s| wib_day(s.start) == wib_day(session.start))
            .collect();
        // The class of the day a Presence overlaps most (reduce keeps the earlier one on a tie).
        let closest = |m: &Meeting| -> Option<&ClassSession> {
            let mut best: &ClassSession = day[0];
            for b in &day[1..] {
                if overlap(m.start, m.end, b.start, b.end)
                    > overlap(m.start, m.end, best.start, best.end)
                {
                    best = b;
                }
            }
            (overlap(m.start, m.end, best.start, best.end) > 0.0).then_some(best)
        };
        let mut same_day: Vec<usize> = (0..meetings.len())
            .filter(|&i| {
                let m = &meetings[i];
                !m.six
                    && m.presence
                    && wib_day(m.start) == wib_day(session.start)
                    && (day.len() == 1 || closest(m).is_some_and(|c| c.id == session.id))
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
                m.six = true;
                m.start = session.start;
                m.end = session.end;
            }
            None => meetings.push(Meeting {
                key: format!("s{}", session.id),
                start: session.start,
                end: session.end,
                six: true,
                presence: false,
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
                key: format!("a{}", edunex_core::json::number_to_string(item.start)),
                start: item.start,
                end: item.end,
                six: false,
                presence: false,
                announced: Some(item.clone()),
                not_in_six: false,
            }),
        }
    }
    for meeting in &mut meetings {
        // `unread` isn't passed here by meetingsOutsideSix: it says maybeInSix itself.
        meeting.not_in_six =
            !meeting.six && six_months.iter().any(|m| *m == wib_day(meeting.start)[..7]);
    }
    meetings
}

/// A meeting announced only in Edunex text, on a day SIX doesn't list it (`OutsideMeeting`).
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideMeeting {
    pub code: String,
    pub number: f64,
    pub start: f64,
    pub end: f64,
    pub online: bool,
    pub maybe_in_six: bool,
}

/// `meetingsOutsideSix`.
pub fn meetings_outside_six(
    codes: &[String],
    schedule: Option<&[ClassSession]>,
    months: Option<&[String]>,
    materials: Option<&crate::alerts::data::Keyed<Vec<Material>>>,
    announcements: Option<&crate::alerts::data::Keyed<Vec<Announcement>>>,
    presence: Option<&crate::alerts::data::Keyed<Vec<PresenceSession>>>,
    unread: &[UnreadSession],
) -> Vec<OutsideMeeting> {
    let (Some(schedule), Some(months)) = (schedule, months) else {
        return Vec::new();
    };
    if months.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for code in codes {
        let announced = announced_meetings(
            materials
                .and_then(|m| m.get(code))
                .map_or(&[][..], Vec::as_slice),
            announcements
                .and_then(|a| a.get(code))
                .map_or(&[][..], Vec::as_slice),
        );
        if announced.is_empty() {
            continue;
        }
        let presence = presence
            .and_then(|p| p.get(code))
            .map_or(&[][..], Vec::as_slice);
        let mut meetings = course_meetings(code, presence, schedule, &announced, months);
        sort_by(&mut meetings, &|a: &Meeting, b: &Meeting| {
            (a.start - b.start)
                .partial_cmp(&0.0)
                .unwrap_or(Ordering::Equal)
                .then_with(|| super::js::locale_compare(&a.key, &b.key))
        });
        for meeting in meetings {
            let Some(item) = meeting.announced.filter(|_| meeting.not_in_six) else {
                continue;
            };
            out.push(OutsideMeeting {
                code: code.clone(),
                number: item.number,
                start: item.start,
                end: item.end,
                online: item.online,
                maybe_in_six: may_be_in_six(unread, code, item.start),
            });
        }
    }
    sort_by(&mut out, &|a: &OutsideMeeting, b: &OutsideMeeting| {
        (a.start - b.start)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
    });
    out
}
