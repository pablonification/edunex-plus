//! What the attendance alerts reason with, from `core/attendance.ts`: where a course's attendance counts,
//! its usual weekly slots, the lecture period, a course's health against its target, what counts in a
//! Presence window, and what SIX's count did after a class. Copied until `crates/core` has them.

use super::js::sort_by;
use super::time::{
    DAY, HOUR, MINUTE, WIB, day_start, days_from_civil, wib_day, wib_minutes, wib_weekday,
};
use crate::alerts::data::Keyed;
use edunex_core::models::{
    AcademicCalendar, CalendarKind, ClassSession, PresenceSession, Settings, SixClassResult,
    SixClassResultResult, SixCount, SixCourseAttendance, Task,
};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

pub const EDUNEX_WEB: &str = "https://edunex.itb.ac.id";

pub fn edunex_course_url(course_id: f64) -> String {
    format!(
        "{EDUNEX_WEB}/courses/{}",
        edunex_core::json::number_to_string(course_id)
    )
}

/// The course's own target when the Student set one, else the default. Percent.
pub fn target_for(settings: &Settings, code: &str) -> f64 {
    settings
        .attendance_targets
        .get(code)
        .copied()
        .unwrap_or(settings.attendance_target) as f64
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountedIn {
    Six,
    Edunex,
    Both,
    Unknown,
}

/// SIX's count is official, so wherever SIX has one, SIX counts; a course with Presence windows counts in both.
pub fn counted_in(
    six: Option<&SixCourseAttendance>,
    presence: &[PresenceSession],
    now: f64,
) -> CountedIn {
    let closed = presence.iter().any(|p| p.closes_at <= now);
    let six_counts = six.is_some_and(|s| s.held > 0.0);
    if !six_counts {
        return if closed {
            CountedIn::Edunex
        } else {
            CountedIn::Unknown
        };
    }
    if presence.is_empty() {
        CountedIn::Six
    } else {
        CountedIn::Both
    }
}

static EXAM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(UTS|UAS|Ujian|Kuis|Quiz|Exam)(?-u:\b)").unwrap());

/// Exam sessions take a lecture slot; they aren't meetings.
pub fn is_exam_activity(activity: &str) -> bool {
    EXAM.is_match(activity)
}

/// A weekly slot: weekday from Sunday, minutes after midnight WIB, length in ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub weekday: i64,
    pub start: f64,
    pub length: f64,
}

pub fn slot_of(s: &ClassSession) -> Slot {
    Slot {
        weekday: wib_weekday(s.start),
        start: wib_minutes(s.start),
        length: s.end - s.start,
    }
}

fn slot_key(slot: &Slot) -> String {
    format!(
        "{}|{}|{}",
        slot.weekday,
        edunex_core::json::number_to_string(slot.start),
        edunex_core::json::number_to_string(slot.length)
    )
}

pub fn by_start(a: &&ClassSession, b: &&ClassSession) -> Ordering {
    a.start.partial_cmp(&b.start).unwrap_or(Ordering::Equal)
}

/// The course's usual weekly slot(s): met at least twice and still in use; a course seen once has that one.
pub fn usual_slots(sessions: &[&ClassSession]) -> Vec<Slot> {
    let mut regular: Vec<&ClassSession> = sessions
        .iter()
        .copied()
        .filter(|s| !is_exam_activity(&s.activity))
        .collect();
    sort_by(&mut regular, &by_start);
    let Some(last) = regular.last() else {
        return Vec::new();
    };
    let mut order: Vec<String> = Vec::new();
    let mut seen: HashMap<String, (Slot, usize, f64)> = HashMap::new();
    for s in &regular {
        let slot = slot_of(s);
        let key = slot_key(&slot);
        let entry = seen.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            (slot, 0, 0.0)
        });
        entry.1 += 1;
        entry.2 = s.start;
    }
    let recurring: Vec<&(Slot, usize, f64)> = order
        .iter()
        .map(|k| &seen[k])
        .filter(|e| e.1 >= 2)
        .collect();
    if recurring.is_empty() {
        return vec![slot_of(last)];
    }
    let latest = recurring
        .iter()
        .map(|e| e.2)
        .fold(f64::NEG_INFINITY, f64::max);
    recurring
        .into_iter()
        .filter(|e| latest - e.2 < 7.0 * DAY)
        .map(|e| e.0)
        .collect()
}

/// The term's last lecture day, and the days with no lectures (UTS, UAS, holidays), from ITB's calendar.
pub struct LecturePeriod {
    pub last_day: String,
    pub off_days: HashSet<String>,
}

pub fn lecture_period(
    calendar: Option<&AcademicCalendar>,
    term: Option<&str>,
    now: f64,
) -> Option<LecturePeriod> {
    let calendar = calendar?;
    let today = wib_day(now);
    let ends: Vec<_> = calendar
        .events
        .iter()
        .filter(|e| e.kind == CalendarKind::LectureEnd)
        .collect();
    // An empty term is none, as `term ? … : …` reads it.
    let end = match term.filter(|t| !t.is_empty()) {
        Some(term) => ends
            .iter()
            .find(|e| e.term.as_deref() == Some(term))
            .copied(),
        None => {
            let mut later: Vec<_> = ends
                .iter()
                .filter(|e| e.last_day >= today)
                .copied()
                .collect();
            sort_by(&mut later, &|a, b| {
                a.start.partial_cmp(&b.start).unwrap_or(Ordering::Equal)
            });
            later.first().copied()
        }
    }?;
    let mut off_days = HashSet::new();
    for event in &calendar.events {
        if !matches!(
            event.kind,
            CalendarKind::Uts | CalendarKind::Uas | CalendarKind::Holiday
        ) {
            continue;
        }
        let mut t = day_start(&event.first_day);
        while !t.is_nan() && wib_day(t) <= event.last_day {
            off_days.insert(wib_day(t));
            t += DAY;
        }
    }
    Some(LecturePeriod {
        last_day: end.last_day.clone(),
        off_days,
    })
}

/// A meeting still to come (`UpcomingMeeting`): the parts the alerts read.
#[derive(Clone)]
pub struct Upcoming {
    pub start: f64,
    pub uncertain: bool,
}

pub struct MeetingsLeft {
    pub count: usize,
    pub upcoming: Vec<Upcoming>,
}

/// Meetings still to come until ITB's last lecture day (`meetingsLeft`).
pub fn meetings_left(
    code: &str,
    schedule: &[ClassSession],
    period: Option<&LecturePeriod>,
    now: f64,
    presence: &[PresenceSession],
) -> MeetingsLeft {
    let mine: Vec<&ClassSession> = schedule.iter().filter(|s| s.course_code == code).collect();
    let before = |s: &ClassSession| period.is_none_or(|p| wib_day(s.start) <= p.last_day);
    let mut coming: Vec<&ClassSession> = mine
        .iter()
        .copied()
        .filter(|s| s.start > now && !is_exam_activity(&s.activity) && before(s))
        .collect();
    sort_by(&mut coming, &by_start);
    let hand_in: HashSet<String> = presence
        .iter()
        .filter(|p| p.counts_by.iter().any(|l| l.kind == "assignment"))
        .map(|p| wib_day(p.opens_at))
        .collect();
    let uncertain =
        |day: &str| period.is_some_and(|p| p.off_days.contains(day)) && !hand_in.contains(day);
    let mut upcoming: Vec<Upcoming> = coming
        .iter()
        .map(|s| Upcoming {
            start: s.start,
            uncertain: uncertain(&wib_day(s.start)),
        })
        .collect();
    if let Some(period) = period
        && !schedule.is_empty()
    {
        let latest = schedule
            .iter()
            .map(|s| s.start)
            .fold(f64::NEG_INFINITY, f64::max);
        let last_month = &wib_day(latest)[..7];
        let year: i64 = last_month[..4].parse().unwrap_or(1970);
        let month: i64 = last_month[5..].parse().unwrap_or(1);
        // Date.UTC(year, month, 1): the first of the next month.
        let (y, m) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        let covered = days_from_civil(y, m, 1) as f64 * DAY - WIB;
        let slots = usual_slots(&mine);
        let from = covered.max(now);
        let mut day = day_start(&wib_day(from));
        while wib_day(day) <= period.last_day {
            let date = wib_day(day);
            if !period.off_days.contains(&date) {
                for slot in &slots {
                    let at = day + slot.start * MINUTE;
                    if slot.weekday == wib_weekday(day) && at >= from && at > now {
                        upcoming.push(Upcoming {
                            start: at,
                            uncertain: false,
                        });
                    }
                }
            }
            day += DAY;
        }
    }
    sort_by(&mut upcoming, &|a: &Upcoming, b: &Upcoming| {
        a.start.partial_cmp(&b.start).unwrap_or(Ordering::Equal)
    });
    MeetingsLeft {
        count: upcoming.iter().filter(|m| !m.uncertain).count(),
        upcoming,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttendanceState {
    Safe,
    Risk,
    None,
    Out,
    Met,
    Missed,
    Unknown,
}

impl AttendanceState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Safe => "safe",
            Self::Risk => "risk",
            Self::None => "none",
            Self::Out => "out",
            Self::Met => "met",
            Self::Missed => "missed",
            Self::Unknown => "unknown",
        }
    }
}

/// The parts of `AttendanceHealth` the alerts read.
pub struct Health {
    pub attended: Option<f64>,
    pub held: Option<f64>,
    pub best: Option<f64>,
    pub state: AttendanceState,
    pub target: f64,
}

const EPS: f64 = 1e-9;

pub fn allowed_absences(attended: f64, held: f64, remaining: f64, target: f64) -> f64 {
    (attended + remaining - (target / 100.0) * (held + remaining) + EPS).floor()
}

pub struct HealthInput<'a> {
    pub code: &'a str,
    pub six: Option<&'a SixCourseAttendance>,
    pub presence: &'a [PresenceSession],
    pub schedule: &'a [ClassSession],
    pub period: Option<&'a LecturePeriod>,
    pub target: f64,
    pub now: f64,
}

/// `attendanceHealth`, for a Student signed in to SIX.
pub fn attendance_health(input: HealthInput<'_>) -> Health {
    let HealthInput {
        code,
        six,
        presence,
        schedule,
        period,
        target,
        now,
    } = input;
    let left = meetings_left(code, schedule, period, now, presence);
    let six = match six {
        Some(six) if six.held != 0.0 => six,
        _ => {
            return Health {
                attended: six.map(|s| s.attended),
                held: six.map(|s| s.held),
                best: None,
                state: AttendanceState::Unknown,
                target,
            };
        }
    };
    let (attended, held) = (six.attended, six.held);
    let t = target / 100.0;
    let allowed = |remaining: f64| allowed_absences(attended, held, remaining, target);
    let over = period.is_some_and(|p| {
        left.upcoming.is_empty()
            && !presence.iter().any(|s| s.closes_at > now)
            && (wib_day(now) > p.last_day
                || schedule
                    .iter()
                    .any(|s| s.course_code == code && !is_exam_activity(&s.activity)))
    });
    if over {
        let last = allowed(0.0);
        return Health {
            attended: Some(attended),
            held: Some(held),
            best: Some(attended / held),
            state: if last < 0.0 {
                AttendanceState::Missed
            } else {
                AttendanceState::Met
            },
            target,
        };
    }
    let sure = left.count as f64;
    let all = left.upcoming.len() as f64;
    let at_best = allowed(all);
    let absences_left = if at_best < 0.0 {
        at_best
    } else {
        allowed(sure).max(0.0)
    };
    let best = (attended + all) / (held + all);
    let below = attended / held < t - EPS;
    let state = if absences_left < 0.0 {
        AttendanceState::Out
    } else if absences_left == 0.0 {
        AttendanceState::None
    } else if absences_left == 1.0 || below {
        AttendanceState::Risk
    } else {
        AttendanceState::Safe
    };
    Health {
        attended: Some(attended),
        held: Some(held),
        best: Some(best),
        state,
        target,
    }
}

/// A share as a whole percent, rounded down: 79.6 % never reads as 80 %.
pub fn percent(part: f64) -> f64 {
    (part * 100.0 + 1e-9).floor()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Course,
    Module,
    Thread,
    Assignment,
    Exam,
    Vicon,
    Crs,
    Other,
}

fn activity_of(kind: &str) -> Activity {
    match kind {
        "course" => Activity::Course,
        "module" => Activity::Module,
        "thread" => Activity::Thread,
        "assignment" => Activity::Assignment,
        "exam" => Activity::Exam,
        "vicon" => Activity::Vicon,
        "crs_join" | "crs_chat" | "crs_vote" => Activity::Crs,
        _ => Activity::Other,
    }
}

/// What counts in a Presence window, and the Task to hand in when the app knows it (`presenceAction`).
pub fn presence_action<'t>(
    session: &PresenceSession,
    tasks: &'t [Task],
) -> (Activity, Option<&'t Task>) {
    let id_of = |t: &Task| edunex_core::json::number_to_string(t.id);
    let known = session
        .counts_by
        .iter()
        .find(|l| l.kind == "assignment" && tasks.iter().any(|t| id_of(t) == l.id));
    let first = known.or(session.counts_by.first());
    let activity = first.map_or(Activity::Course, |l| activity_of(&l.kind));
    let task = if activity == Activity::Assignment {
        tasks
            .iter()
            .find(|t| Some(id_of(t).as_str()) == first.map(|l| l.id.as_str()))
    } else {
        None
    };
    (activity, task)
}

// ---------------------------------------------------------------- after a class

/// When the app may say SIX didn't count a class: (at, until the day's end).
pub fn result_gate(session: &ClassSession) -> (f64, f64) {
    let day_end = day_start(&wib_day(session.start)) + DAY;
    let at = (session.end + 30.0 * MINUTE).max((session.end + 3.0 * HOUR).min(day_end - HOUR));
    (at, day_end)
}

fn after_class(before: &SixCount, now: &SixCount) -> SixClassResultResult {
    if now.held > before.held {
        if now.attended > before.attended {
            SixClassResultResult::Counted
        } else {
            SixClassResultResult::Absent
        }
    } else if now.attended > before.attended {
        SixClassResultResult::Counted
    } else {
        SixClassResultResult::Missing
    }
}

/// What SIX's count says about one class so far (`judgeClass`).
pub fn judge_class(
    session: &ClassSession,
    schedule: &[ClassSession],
    log: &Keyed<Vec<SixCount>>,
    previous: &Keyed<SixClassResult>,
    read_at: f64,
) -> Option<SixClassResultResult> {
    let counts = log.get(&session.course_code).map_or(&[][..], Vec::as_slice);
    let before = counts.iter().rfind(|c| c.at <= session.start)?;
    let mut siblings: Vec<&ClassSession> = schedule
        .iter()
        .filter(|s| {
            s.course_code == session.course_code
                && s.id != session.id
                && !is_exam_activity(&s.activity)
        })
        .collect();
    sort_by(&mut siblings, &by_start);
    if let Some(prev) = siblings.iter().rfind(|s| s.start < session.start)
        && prev.end > before.at
        && previous.get(&prev.id).map(|r| r.result) != Some(SixClassResultResult::Counted)
    {
        return None;
    }
    let horizon = siblings
        .iter()
        .find(|s| s.start > session.start)
        .map_or(f64::INFINITY, |s| s.start);
    let after = counts
        .iter()
        .rfind(|c| c.at > session.start && c.at <= horizon.min(read_at))
        .unwrap_or(before);
    let result = after_class(before, after);
    if result == SixClassResultResult::Counted {
        return Some(result);
    }
    if read_at <= session.end || horizon <= result_gate(session).0 {
        return None;
    }
    Some(result)
}
