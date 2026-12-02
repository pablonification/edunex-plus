//! A course's attendance as Presensi reasons with it (`src/core/attendance.ts`, everything before "after a
//! class", which is [`crate::attendance`]): where it counts, the usual weekly slots, the lecture period, the
//! meetings left, a course's health against its target, the absence budget, Presensi's groups and their order,
//! which class to go to when two clash, the next class day, the classes SIX shows that the app couldn't read,
//! and what counts in an Edunex Presence window.
//!
//! Nothing here ever calls a meeting an absence on Edunex's word: SIX's count is the official record.

use crate::attendance::is_exam_activity;
use crate::js::{self, sort_by};
use crate::links::{EDUNEX_WEB, edunex_course_url};
use crate::models::{
    AcademicCalendar, CalendarKind, ClassSession, PresenceSession, SixCourseAttendance, Task,
    UnreadSession,
};
use crate::wib::{day_start, wib_day};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
const WIB: f64 = 7.0 * HOUR;
const EPS: f64 = 1e-9;

fn cmp(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// The weekday in WIB, 0 Sunday.
fn wib_weekday(ms: f64) -> i64 {
    (((ms + WIB) / DAY).floor() as i64 + 4).rem_euclid(7)
}

/// Minutes after midnight WIB, rounded as JavaScript rounds (halves up).
fn wib_minutes(ms: f64) -> f64 {
    ((((ms + WIB) % DAY) / MINUTE) + 0.5).floor()
}

/// Noon of a WIB day, the moment to name that day by (`dayNoon`).
pub fn day_noon(day: &str) -> f64 {
    day_start(day) + 12.0 * HOUR
}

// ---------------------------------------------------------------- the target

/// The course's own target when the Student set one (its course contract), else the default. Percent.
pub fn target_for(default: f64, own: &BTreeMap<String, i64>, code: &str) -> f64 {
    own.get(code).map_or(default, |v| *v as f64)
}

// ---------------------------------------------------------------- where it counts

/// six: SIX keeps the count and Edunex has no Presence window. edunex: only Edunex has a record. both: SIX
/// counts and Edunex has windows too. unknown: neither has a record yet. noSix: SIX isn't connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CountedIn {
    Six,
    Edunex,
    Both,
    Unknown,
    NoSix,
}

impl CountedIn {
    /// Its name in `schedule.countedIn.<name>` keys.
    pub fn key(self) -> &'static str {
        match self {
            CountedIn::Six => "six",
            CountedIn::Edunex => "edunex",
            CountedIn::Both => "both",
            CountedIn::Unknown => "unknown",
            CountedIn::NoSix => "noSix",
        }
    }
}

/// SIX's count is official, so wherever SIX has one, SIX counts; a course with Presence windows counts in both.
pub fn counted_in(
    six: Option<&SixCourseAttendance>,
    presence: &[PresenceSession],
    now: f64,
    six_connected: bool,
) -> CountedIn {
    let closed = presence.iter().any(|p| p.closes_at <= now);
    if !six_connected {
        return if closed {
            CountedIn::NoSix
        } else {
            CountedIn::Unknown
        };
    }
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

// ---------------------------------------------------------------- meetings left

/// A weekly slot: weekday from Sunday, minutes after midnight WIB, length in ms.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    pub weekday: i64,
    pub start: f64,
    pub length: f64,
}

fn slot_of(s: &ClassSession) -> Slot {
    Slot {
        weekday: wib_weekday(s.start),
        start: wib_minutes(s.start),
        length: s.end - s.start,
    }
}

/// The course's usual weekly slot(s): met at least twice and still in use (last met within a week of the
/// course's latest regular meeting); a course seen once has that one slot.
pub fn usual_slots(sessions: &[&ClassSession]) -> Vec<Slot> {
    let mut regular: Vec<&ClassSession> = sessions
        .iter()
        .copied()
        .filter(|s| !is_exam_activity(&s.activity))
        .collect();
    sort_by(&mut regular, &|a: &&ClassSession, b: &&ClassSession| {
        cmp(a.start, b.start)
    });
    let Some(last) = regular.last() else {
        return Vec::new();
    };
    let mut order: Vec<Slot> = Vec::new();
    let mut seen: Vec<(usize, f64)> = Vec::new();
    for s in &regular {
        let slot = slot_of(s);
        match order.iter().position(|o| *o == slot) {
            Some(i) => {
                seen[i].0 += 1;
                seen[i].1 = s.start;
            }
            None => {
                order.push(slot);
                seen.push((1, s.start));
            }
        }
    }
    let recurring: Vec<(Slot, f64)> = order
        .iter()
        .zip(&seen)
        .filter(|(_, (count, _))| *count >= 2)
        .map(|(slot, (_, last))| (*slot, *last))
        .collect();
    if recurring.is_empty() {
        return vec![slot_of(last)];
    }
    let latest = recurring
        .iter()
        .map(|e| e.1)
        .fold(f64::NEG_INFINITY, f64::max);
    recurring
        .into_iter()
        .filter(|e| latest - e.1 < 7.0 * DAY)
        .map(|e| e.0)
        .collect()
}

/// The session is on one of its course's usual weekly slots: a clash there comes back every week.
pub fn on_usual_slot(session: &ClassSession, sessions: &[&ClassSession]) -> bool {
    let mine = slot_of(session);
    usual_slots(sessions).contains(&mine)
}

/// The term's last lecture day, and the days with no lectures (UTS, UAS, holidays), from ITB's calendar.
#[derive(Debug, Clone, PartialEq)]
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
            sort_by(&mut later, &|a, b| cmp(a.start, b.start));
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

/// One meeting still to come.
#[derive(Debug, Clone, PartialEq)]
pub struct UpcomingMeeting {
    pub start: f64,
    /// SIX's session; None for the weekly slot carried on past SIX's timetable.
    pub session: Option<ClassSession>,
    /// The weekly slot carried on: the date is the app's estimate.
    pub estimated: bool,
    /// Listed by SIX inside an exam week or a holiday: it may not happen, so it isn't counted.
    pub uncertain: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MeetingsLeft {
    /// Meetings sure enough to count on.
    pub count: usize,
    /// Part of it is the usual weekly slot carried on past SIX's timetable.
    pub estimated: bool,
    /// The next meeting on SIX's timetable (it may be uncertain).
    pub next: Option<ClassSession>,
    /// Each meeting to come, in time order, the uncertain ones too.
    pub upcoming: Vec<UpcomingMeeting>,
}

/// Meetings still to come until ITB's last lecture day (`meetingsLeft`): SIX's sessions that haven't started,
/// then the usual weekly slot(s) carried on past the month SIX's timetable covers, skipping UTS, UAS and
/// holidays. One SIX lists inside those is uncertain and not counted, unless the lecturer set an Edunex
/// hand-in for attendance that day.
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
    sort_by(&mut coming, &|a: &&ClassSession, b: &&ClassSession| {
        cmp(a.start, b.start)
    });
    let hand_in: HashSet<String> = presence
        .iter()
        .filter(|p| p.counts_by.iter().any(|l| l.kind == "assignment"))
        .map(|p| wib_day(p.opens_at))
        .collect();
    let uncertain =
        |day: &str| period.is_some_and(|p| p.off_days.contains(day)) && !hand_in.contains(day);
    let mut upcoming: Vec<UpcomingMeeting> = coming
        .iter()
        .map(|s| UpcomingMeeting {
            start: s.start,
            session: Some((*s).clone()),
            estimated: false,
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
        let last_month = wib_day(latest);
        let year = js::number(&last_month[..4]);
        let month = js::number(&last_month[5..7]);
        // Date.UTC(year, month, 1): the first of the month after.
        let covered = js::date_utc(year, month, 1.0, 0.0, 0.0, 0.0) - WIB;
        let slots = usual_slots(&mine);
        let from = covered.max(now);
        let mut day = day_start(&wib_day(from));
        while !day.is_nan() && wib_day(day) <= period.last_day {
            let date = wib_day(day);
            if !period.off_days.contains(&date) {
                for slot in &slots {
                    let at = day + slot.start * MINUTE;
                    if slot.weekday == wib_weekday(day) && at >= from && at > now {
                        upcoming.push(UpcomingMeeting {
                            start: at,
                            session: None,
                            estimated: true,
                            uncertain: false,
                        });
                    }
                }
            }
            day += DAY;
        }
    }
    sort_by(
        &mut upcoming,
        &|a: &UpcomingMeeting, b: &UpcomingMeeting| cmp(a.start, b.start),
    );
    MeetingsLeft {
        count: upcoming.iter().filter(|m| !m.uncertain).count(),
        estimated: upcoming.iter().any(|m| m.estimated),
        next: coming.first().map(|s| (*s).clone()),
        upcoming,
    }
}

// ---------------------------------------------------------------- the budget

/// safe: room to spare. risk: one absence left, or below the target now with some to spare by the end. none:
/// no absences left. out: the target can't be reached. met / missed: lectures over, at or above / below the
/// target. unknown: SIX has no count yet.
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

#[derive(Debug, Clone, PartialEq)]
pub struct AttendanceHealth {
    pub code: String,
    pub counted_in: CountedIn,
    /// SIX's exact count; None until SIX shows one.
    pub attended: Option<f64>,
    pub held: Option<f64>,
    pub left: MeetingsLeft,
    /// Absences still allowed while finishing at the target; negative when out of reach.
    pub absences_left: Option<f64>,
    /// The share if every remaining meeting is attended (0–1).
    pub best: Option<f64>,
    /// No absences left, and the target is in reach only if a class that may not run runs.
    pub needs_uncertain: bool,
    /// Meetings in a row that bring the Student back to the target.
    pub to_recover: Option<f64>,
    pub state: AttendanceState,
    /// The target this course is judged against (percent).
    pub target: f64,
    /// Edunex Presence windows that closed, and how many recorded the Student present.
    pub edunex_closed: usize,
    pub edunex_recorded: usize,
}

pub struct AttendanceInput<'a> {
    pub code: &'a str,
    pub six: Option<&'a SixCourseAttendance>,
    /// false: the Student isn't signed in to SIX.
    pub six_connected: bool,
    pub presence: &'a [PresenceSession],
    /// SIX's whole timetable (every course).
    pub schedule: &'a [ClassSession],
    pub period: Option<&'a LecturePeriod>,
    /// Percent, 50–100.
    pub target: f64,
    pub now: f64,
}

/// Absences the target still allows by the end of term with `remaining` meetings to come:
/// ⌊a + r − t·(h + r)⌋; negative: that many too many already.
pub fn allowed_absences(attended: f64, held: f64, remaining: f64, target: f64) -> f64 {
    (attended + remaining - (target / 100.0) * (held + remaining) + EPS).floor()
}

pub fn attendance_health(input: AttendanceInput<'_>) -> AttendanceHealth {
    let AttendanceInput {
        code,
        six,
        six_connected,
        presence,
        schedule,
        period,
        target,
        now,
    } = input;
    let closed: Vec<&PresenceSession> = presence.iter().filter(|p| p.closes_at <= now).collect();
    let mut health = AttendanceHealth {
        code: code.to_string(),
        counted_in: counted_in(six, presence, now, six_connected),
        attended: six.map(|s| s.attended),
        held: six.map(|s| s.held),
        left: meetings_left(code, schedule, period, now, presence),
        absences_left: None,
        best: None,
        needs_uncertain: false,
        to_recover: None,
        state: AttendanceState::Unknown,
        target,
        edunex_closed: closed.len(),
        edunex_recorded: closed
            .iter()
            .filter(|p| p.recorded.as_ref().is_some_and(|r| r.present))
            .count(),
    };
    let Some(six) = six.filter(|s| s.held != 0.0) else {
        return health;
    };
    let (attended, held) = (six.attended, six.held);
    let t = target / 100.0;
    let allowed = |remaining: f64| allowed_absences(attended, held, remaining, target);
    let over = period.is_some_and(|p| {
        health.left.upcoming.is_empty()
            && !presence.iter().any(|s| s.closes_at > now)
            && (wib_day(now) > p.last_day
                || schedule
                    .iter()
                    .any(|s| s.course_code == code && !is_exam_activity(&s.activity)))
    });
    if over {
        let last = allowed(0.0);
        health.absences_left = Some(last.min(0.0));
        health.best = Some(attended / held);
        health.state = if last < 0.0 {
            AttendanceState::Missed
        } else {
            AttendanceState::Met
        };
        return health;
    }
    let sure = health.left.count as f64;
    let all = health.left.upcoming.len() as f64;
    let at_best = allowed(all);
    let absences_left = if at_best < 0.0 {
        at_best
    } else {
        allowed(sure).max(0.0)
    };
    let below = attended / held < t - EPS;
    let k = if !below {
        0.0
    } else if t >= 1.0 {
        f64::INFINITY
    } else {
        ((t * held - attended) / (1.0 - t) - EPS).ceil()
    };
    health.absences_left = Some(absences_left);
    health.best = Some((attended + all) / (held + all));
    health.needs_uncertain = at_best >= 0.0 && allowed(sure) < 0.0;
    health.to_recover = (below && k <= sure).then_some(k);
    health.state = if absences_left < 0.0 {
        AttendanceState::Out
    } else if absences_left == 0.0 {
        AttendanceState::None
    } else if absences_left == 1.0 || below {
        AttendanceState::Risk
    } else {
        AttendanceState::Safe
    };
    health
}

/// A state that needs the Student: no absences left, or the target out of reach.
pub fn needs_attention(state: AttendanceState) -> bool {
    matches!(state, AttendanceState::None | AttendanceState::Out)
}

/// The absences a course's target allows this term, as the Student spends them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AbsenceBudget {
    pub allowed: f64,
    pub left: f64,
    pub used: f64,
    pub over: f64,
}

/// The budget a Presence row draws; None with no SIX count yet or lectures over.
pub fn absence_budget(health: &AttendanceHealth) -> Option<AbsenceBudget> {
    let (attended, held, absences_left) = (health.attended?, health.held?, health.absences_left?);
    if !matches!(
        health.state,
        AttendanceState::Safe
            | AttendanceState::Risk
            | AttendanceState::None
            | AttendanceState::Out
    ) {
        return None;
    }
    let missed = held - attended;
    if health.state == AttendanceState::Out {
        let allowed = (allowed_absences(
            attended,
            held,
            health.left.upcoming.len() as f64,
            health.target,
        ) + missed)
            .max(0.0);
        return Some(AbsenceBudget {
            allowed,
            left: 0.0,
            used: allowed.min(missed),
            over: (missed - allowed).max(0.0),
        });
    }
    Some(AbsenceBudget {
        allowed: missed + absences_left,
        left: absences_left,
        used: missed,
        over: 0.0,
    })
}

/// Before SIX has a count: the absences the timetable alone allows; None with nothing to come.
pub fn estimated_budget(health: &AttendanceHealth) -> Option<f64> {
    (health.left.count > 0)
        .then(|| allowed_absences(0.0, 0.0, health.left.count as f64, health.target))
}

// ---------------------------------------------------------------- Presensi's groups

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PresenceGroup {
    Out,
    None,
    Edunex,
    Spare,
    Unknown,
    Missed,
    Met,
    Courses,
}

pub const GROUP_ORDER: [PresenceGroup; 8] = [
    PresenceGroup::Out,
    PresenceGroup::None,
    PresenceGroup::Edunex,
    PresenceGroup::Spare,
    PresenceGroup::Unknown,
    PresenceGroup::Missed,
    PresenceGroup::Met,
    PresenceGroup::Courses,
];

pub fn presence_group(health: &AttendanceHealth, signed_out: bool) -> PresenceGroup {
    if signed_out && health.held.is_none() {
        return PresenceGroup::Courses;
    }
    match health.state {
        AttendanceState::Safe | AttendanceState::Risk => PresenceGroup::Spare,
        AttendanceState::Unknown => {
            if health.counted_in == CountedIn::Edunex {
                PresenceGroup::Edunex
            } else {
                PresenceGroup::Unknown
            }
        }
        AttendanceState::None => PresenceGroup::None,
        AttendanceState::Out => PresenceGroup::Out,
        AttendanceState::Met => PresenceGroup::Met,
        AttendanceState::Missed => PresenceGroup::Missed,
    }
}

const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

fn next_start(health: &AttendanceHealth) -> f64 {
    health
        .left
        .upcoming
        .first()
        .map(|m| m.start)
        .or(health.left.next.as_ref().map(|s| s.start))
        .unwrap_or(MAX_SAFE)
}

/// The rows of one group in their order (`sortGroup`); ties by course code.
pub fn sort_group<T: Clone>(
    group: PresenceGroup,
    items: &[T],
    health: impl Fn(&T) -> &AttendanceHealth,
    window_at: impl Fn(&T) -> Option<f64>,
) -> Vec<T> {
    let share = |h: &AttendanceHealth| match h.held {
        Some(held) if held != 0.0 => h.attended.unwrap_or(0.0) / held,
        _ => 0.0,
    };
    let by = |x: &T, y: &T| -> Ordering {
        let (a, b) = (health(x), health(y));
        match group {
            PresenceGroup::Out => cmp(a.best.unwrap_or(0.0), b.best.unwrap_or(0.0)),
            PresenceGroup::None => cmp(next_start(a), next_start(b)),
            PresenceGroup::Spare => cmp(
                a.absences_left.unwrap_or(0.0),
                b.absences_left.unwrap_or(0.0),
            )
            .then_with(|| cmp(next_start(a), next_start(b))),
            PresenceGroup::Missed => cmp(share(a), share(b)),
            PresenceGroup::Edunex => cmp(
                window_at(x).unwrap_or(MAX_SAFE),
                window_at(y).unwrap_or(MAX_SAFE),
            ),
            _ => Ordering::Equal,
        }
    };
    let mut out = items.to_vec();
    sort_by(&mut out, &|x: &T, y: &T| {
        by(x, y).then_with(|| js::locale_compare(&health(x).code, &health(y).code))
    });
    out
}

// ---------------------------------------------------------------- two classes at once

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClashWhy {
    None,
    Fewer,
    NoneOut,
    SpareOut,
    BothNone,
    Even,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClashPick {
    pub pick: Option<String>,
    pub why: Option<ClashWhy>,
}

fn in_reach(state: AttendanceState) -> bool {
    matches!(
        state,
        AttendanceState::Safe | AttendanceState::Risk | AttendanceState::None
    )
}

/// Which class to go to when two clash: the one still in reach with fewer absences left.
pub fn clash_pick(a: &AttendanceHealth, b: &AttendanceHealth) -> ClashPick {
    let known = |h: &AttendanceHealth| in_reach(h.state) || h.state == AttendanceState::Out;
    let none = ClashPick {
        pick: None,
        why: None,
    };
    if !known(a)
        || !known(b)
        || (a.state == AttendanceState::Out && b.state == AttendanceState::Out)
    {
        return none;
    }
    if a.state == AttendanceState::Out || b.state == AttendanceState::Out {
        let pick = if a.state == AttendanceState::Out {
            b
        } else {
            a
        };
        return ClashPick {
            pick: Some(pick.code.clone()),
            why: Some(if pick.state == AttendanceState::None {
                ClashWhy::NoneOut
            } else {
                ClashWhy::SpareOut
            }),
        };
    }
    if a.state == AttendanceState::None && b.state == AttendanceState::None {
        return ClashPick {
            pick: None,
            why: Some(ClashWhy::BothNone),
        };
    }
    let left = |h: &AttendanceHealth| h.absences_left.unwrap_or(0.0);
    if left(a) == left(b) {
        return ClashPick {
            pick: None,
            why: Some(ClashWhy::Even),
        };
    }
    let pick = if left(a) < left(b) { a } else { b };
    ClashPick {
        pick: Some(pick.code.clone()),
        why: Some(if pick.state == AttendanceState::None {
            ClashWhy::None
        } else {
            ClashWhy::Fewer
        }),
    }
}

// ---------------------------------------------------------------- the next class day

#[derive(Debug, Clone, PartialEq)]
pub struct Spare {
    pub codes: Vec<String>,
    pub of: usize,
    pub courses: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Day {
    Today,
    Tomorrow,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DayAnswer {
    Day {
        day: Day,
        count: usize,
        spare: Option<Spare>,
        unread: usize,
    },
    Next {
        at: f64,
        unread: usize,
    },
    Ended {
        last_day: String,
    },
}

/// Presensi's first line (`dayAnswer`): the next class day and which of its courses can spare an absence.
pub fn day_answer(
    courses: &[AttendanceHealth],
    schedule: &[ClassSession],
    period: Option<&LecturePeriod>,
    now: f64,
    unread: &[UnreadSession],
) -> Option<DayAnswer> {
    if let Some(p) = period
        && wib_day(now) > p.last_day
    {
        return Some(DayAnswer::Ended {
            last_day: p.last_day.clone(),
        });
    }
    let ahead: Vec<String> = unread_days_ahead(unread, schedule, now)
        .into_iter()
        .filter(|day| period.is_none_or(|p| *day <= p.last_day))
        .collect();
    let unread_on = |day: &str| {
        if ahead.iter().any(|d| d == day) {
            unread.iter().filter(|u| u.day == day).count()
        } else {
            0
        }
    };
    let mine: HashMap<&str, &AttendanceHealth> =
        courses.iter().map(|h| (h.code.as_str(), h)).collect();
    // (code, start, end)
    let mut classes: Vec<(String, f64, f64)> = schedule
        .iter()
        .filter(|s| {
            mine.contains_key(s.course_code.as_str())
                && !is_exam_activity(&s.activity)
                && period.is_none_or(|p| wib_day(s.start) <= p.last_day)
        })
        .map(|s| (s.course_code.clone(), s.start, s.end))
        .collect();
    for h in courses {
        for m in h.left.upcoming.iter().filter(|m| m.estimated) {
            classes.push((h.code.clone(), m.start, m.start + 1.0));
        }
    }
    let today_day = wib_day(now);
    let tomorrow_day = wib_day(now + DAY);
    let today: Vec<_> = classes
        .iter()
        .filter(|c| wib_day(c.1) == today_day && c.2 > now)
        .collect();
    let tomorrow: Vec<_> = classes
        .iter()
        .filter(|c| wib_day(c.1) == tomorrow_day)
        .collect();
    let (unread_today, unread_tomorrow) = (unread_on(&today_day), unread_on(&tomorrow_day));
    let day = if !today.is_empty() || unread_today > 0 {
        Some(Day::Today)
    } else if !tomorrow.is_empty() || unread_tomorrow > 0 {
        Some(Day::Tomorrow)
    } else {
        None
    };
    if let Some(day) = day {
        let (sessions, extra) = match day {
            Day::Today => (today, unread_today),
            Day::Tomorrow => (tomorrow, unread_tomorrow),
        };
        let mut codes: Vec<&str> = Vec::new();
        for s in &sessions {
            if !codes.contains(&s.0.as_str()) {
                codes.push(&s.0);
            }
        }
        let counted: Vec<&AttendanceHealth> = codes
            .iter()
            .map(|c| mine[c])
            .filter(|h| h.state != AttendanceState::Unknown)
            .collect();
        let spare: Vec<String> = counted
            .iter()
            .filter(|h| matches!(h.state, AttendanceState::Safe | AttendanceState::Risk))
            .map(|h| h.code.clone())
            .collect();
        return Some(DayAnswer::Day {
            day,
            count: sessions.len() + extra,
            spare: (!counted.is_empty()).then(|| Spare {
                codes: spare,
                of: counted.len(),
                courses: codes.len() + extra,
            }),
            unread: extra,
        });
    }
    let mut coming: Vec<&UpcomingMeeting> = courses
        .iter()
        .flat_map(|h| h.left.upcoming.iter())
        .collect();
    sort_by(
        &mut coming,
        &|a: &&UpcomingMeeting, b: &&UpcomingMeeting| cmp(a.start, b.start),
    );
    let next = coming
        .iter()
        .find(|m| !m.uncertain)
        .or(coming.first())
        .copied();
    let mut later: Vec<&String> = ahead.iter().filter(|d| **d > tomorrow_day).collect();
    later.sort();
    if let Some(later) = later.first()
        && next.is_none_or(|n| **later <= wib_day(n.start))
    {
        let at = match next {
            Some(n) if **later == wib_day(n.start) => n.start,
            _ => day_noon(later),
        };
        return Some(DayAnswer::Next {
            at,
            unread: unread_on(later),
        });
    }
    next.map(|n| DayAnswer::Next {
        at: n.start,
        unread: 0,
    })
}

/// SIX's classes run until 18:00 WIB most days.
const TEACHING_DAY_ENDS: f64 = 18.0 * HOUR;

/// The days, from now on, with a class SIX shows that the app couldn't read.
pub fn unread_days_ahead(
    unread: &[UnreadSession],
    schedule: &[ClassSession],
    now: f64,
) -> Vec<String> {
    let today = wib_day(now);
    let ends = schedule
        .iter()
        .filter(|s| wib_day(s.start) == today)
        .map(|s| s.end)
        .fold(day_start(&today) + TEACHING_DAY_ENDS, f64::max);
    let mut days: Vec<String> = Vec::new();
    for one in unread {
        if !days.contains(&one.day) && (one.day > today || (one.day == today && now < ends)) {
            days.push(one.day.clone());
        }
    }
    days.sort();
    days
}

/// The first of those days up to the day of `until` (a week ahead without it); `code`: only that course's.
pub fn first_unread_day(
    unread: &[UnreadSession],
    schedule: &[ClassSession],
    now: f64,
    until: Option<f64>,
    code: Option<&str>,
) -> Option<String> {
    let last = wib_day(until.unwrap_or(now + 7.0 * DAY));
    let mine: Vec<UnreadSession> = unread
        .iter()
        .filter(|u| code.is_none_or(|c| u.code.as_deref() == Some(c)))
        .cloned()
        .collect();
    unread_days_ahead(&mine, schedule, now)
        .into_iter()
        .find(|d| *d <= last)
}

// ---------------------------------------------------------------- what counts in an Edunex window

/// A share as a whole percent, rounded down: 79.6 % never reads as the 80 % target.
pub fn percent(part: f64, whole: f64) -> f64 {
    if whole > 0.0 {
        ((part / whole) * 100.0 + 1e-9).floor()
    } else {
        0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresenceActivity {
    Course,
    Module,
    Thread,
    Assignment,
    Exam,
    Vicon,
    Crs,
    Other,
}

impl PresenceActivity {
    pub fn key(self) -> &'static str {
        match self {
            PresenceActivity::Course => "course",
            PresenceActivity::Module => "module",
            PresenceActivity::Thread => "thread",
            PresenceActivity::Assignment => "assignment",
            PresenceActivity::Exam => "exam",
            PresenceActivity::Vicon => "vicon",
            PresenceActivity::Crs => "crs",
            PresenceActivity::Other => "other",
        }
    }
}

fn activity_of(kind: &str) -> PresenceActivity {
    match kind {
        "course" => PresenceActivity::Course,
        "module" => PresenceActivity::Module,
        "thread" => PresenceActivity::Thread,
        "assignment" => PresenceActivity::Assignment,
        "exam" => PresenceActivity::Exam,
        "vicon" => PresenceActivity::Vicon,
        "crs_join" | "crs_chat" | "crs_vote" => PresenceActivity::Crs,
        _ => PresenceActivity::Other,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PresenceAction {
    pub activity: PresenceActivity,
    /// The Task to hand in, for Answer Assignment, when the app knows it.
    pub task: Option<Task>,
    /// The Edunex page where the Student does it.
    pub url: String,
}

/// The activity that counts in a Presence window and the Edunex page to do it on (`presenceAction`).
pub fn presence_action(session: &PresenceSession, tasks: &[Task]) -> PresenceAction {
    let id_of = |t: &Task| crate::json::number_to_string(t.id);
    let known = session
        .counts_by
        .iter()
        .find(|l| l.kind == "assignment" && tasks.iter().any(|t| id_of(t) == l.id));
    let first = known.or(session.counts_by.first());
    let activity = first.map_or(PresenceActivity::Course, |l| activity_of(&l.kind));
    let task = if activity == PresenceActivity::Assignment {
        tasks
            .iter()
            .find(|t| Some(id_of(t).as_str()) == first.map(|l| l.id.as_str()))
            .cloned()
    } else {
        None
    };
    let n = crate::json::number_to_string;
    let fallback = match (activity, first, &task) {
        (PresenceActivity::Module, Some(link), _) => {
            format!(
                "{EDUNEX_WEB}/courses/{}/preview/{}",
                n(session.course_id),
                link.id
            )
        }
        (_, _, Some(task)) if task.module_id.is_some() => format!(
            "{EDUNEX_WEB}/courses/{}/preview/{}",
            n(task.course_id),
            n(task.module_id.unwrap_or_default())
        ),
        (_, _, Some(task)) => edunex_course_url(task.course_id),
        _ => edunex_course_url(session.course_id),
    };
    PresenceAction {
        activity,
        task,
        url: session.url.clone().unwrap_or(fallback),
    }
}

/// Presence windows open right now that haven't recorded the Student yet, soonest closing first.
pub fn open_windows(
    presence: &BTreeMap<String, Vec<PresenceSession>>,
    now: f64,
) -> Vec<(String, PresenceSession)> {
    let mut out: Vec<(String, PresenceSession)> = presence
        .iter()
        .flat_map(|(code, sessions)| {
            sessions
                .iter()
                .filter(|p| {
                    p.opens_at <= now
                        && now < p.closes_at
                        && !p.recorded.as_ref().is_some_and(|r| r.present)
                })
                .map(|p| (code.clone(), p.clone()))
        })
        .collect();
    sort_by(&mut out, &|a: &(String, PresenceSession), b| {
        cmp(a.1.closes_at, b.1.closes_at)
    });
    out
}

/// Classes of other courses that share time with a meeting (`clashes` in course-meetings.ts).
pub fn clashes<'a>(
    start: f64,
    end: f64,
    code: &str,
    schedule: &'a [ClassSession],
) -> Vec<&'a ClassSession> {
    let mut out: Vec<&ClassSession> = schedule
        .iter()
        .filter(|s| s.course_code != code && s.start < end && start < s.end)
        .collect();
    sort_by(&mut out, &|a: &&ClassSession, b: &&ClassSession| {
        cmp(a.start, b.start)
    });
    out
}

#[cfg(test)]
mod tests;
