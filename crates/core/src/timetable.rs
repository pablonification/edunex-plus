//! Jadwal's reasoning (`src/core/schedule.ts`): SIX's timetable laid out by week and month, with a class moved
//! off its usual slot or an extra meeting, classes that overlap, exam sessions, lectures inside an exam week or a
//! holiday, meetings announced only in Edunex, Presence windows counted by handing in a Task, Task deadlines and
//! ITB's calendar; the week as a time grid (its hours, items side by side) and the term's week number. Days are
//! WIB days, ITB's own. (`schedule.rs` holds the phone's day; this is the rest of `schedule.ts`.)

use crate::attendance::is_exam_activity;
use crate::course_meetings::{announced_meetings, course_meetings, may_be_in_six};
use crate::js::{locale_compare, sort_by};
use crate::models::{
    Announcement, CalendarEvent, CalendarKind, ClassSession, Material, PresenceSession, Task,
    UnreadSession,
};
use crate::schedule::minute_of_day;
use crate::wib::{day_start, week_start, wib_day};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
const WIB: f64 = 7.0 * HOUR;

fn cmp(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

// ---------------------------------------------------------------- days, weeks, months

/// Noon of a WIB day, the moment to name that day by.
pub fn day_noon(day: &str) -> f64 {
    day_start(day) + 12.0 * HOUR
}

/// The day `n` days after `day` ("2026-10-08", 7 → "2026-10-15").
pub fn shift_day(day: &str, n: i64) -> String {
    wib_day(day_start(day) + n as f64 * DAY + 12.0 * HOUR)
}

/// 0 Monday … 6 Sunday.
pub fn monday_index(day: &str) -> i64 {
    let days = ((day_start(day) + WIB) / DAY).floor() as i64;
    (days + 3).rem_euclid(7)
}

/// The seven days (Monday first) of the week `offset` weeks from the one holding `now`.
pub fn week_days(now: f64, offset: i64) -> Vec<String> {
    let monday = shift_day(&week_start(&wib_day(now)), offset * 7);
    (0..7).map(|i| shift_day(&monday, i)).collect()
}

/// A month as Monday-first weeks covering it, days of the months around it included.
#[derive(Debug, Clone, PartialEq)]
pub struct MonthGrid {
    /// "2026-10".
    pub month: String,
    pub weeks: Vec<Vec<String>>,
}

/// The month `offset` months from the one holding `now`, as a Monday-first grid.
pub fn month_grid(now: f64, offset: i64) -> MonthGrid {
    let today = wib_day(now);
    let year: i64 = today[0..4].parse().unwrap_or(1970);
    let month: i64 = today[5..7].parse().unwrap_or(1);
    let index = year * 12 + (month - 1) + offset;
    let key = format!(
        "{:04}-{:02}",
        index.div_euclid(12),
        index.rem_euclid(12) + 1
    );
    let mut weeks = Vec::new();
    let mut monday = week_start(&format!("{key}-01"));
    while monday[..7] <= *key {
        weeks.push((0..7).map(|i| shift_day(&monday, i)).collect());
        monday = shift_day(&monday, 7);
    }
    MonthGrid { month: key, weeks }
}

/// Whole weeks between the week holding `now` and the one holding `day`.
pub fn week_offset(now: f64, day: &str) -> i64 {
    ((day_start(&week_start(day)) - day_start(&week_start(&wib_day(now)))) / (7.0 * DAY)).round()
        as i64
}

/// The term's week holding `day` ("Minggu ke-7"): the week of the term's first lecture day is week 1, counted
/// through the term's UAS (else its last lecture day). None outside a term, or without ITB's calendar.
pub fn term_week(events: &[CalendarEvent], day: &str) -> Option<i64> {
    let mut starts: Vec<&CalendarEvent> = events
        .iter()
        .filter(|e| e.kind == CalendarKind::LectureStart && *e.first_day <= *day)
        .collect();
    sort_by(&mut starts, &|a: &&CalendarEvent, b: &&CalendarEvent| {
        locale_compare(&b.first_day, &a.first_day)
    });
    let start = starts.first()?;
    let mut ends: Vec<&str> = events
        .iter()
        .filter(|e| {
            (e.kind == CalendarKind::Uas || e.kind == CalendarKind::LectureEnd)
                && e.last_day >= start.first_day
                && (start.term.is_none() || e.term == start.term)
        })
        .map(|e| e.last_day.as_str())
        .collect();
    ends.sort();
    let last = ends.last()?;
    if day > *last {
        return None;
    }
    Some(
        ((day_start(&week_start(day)) - day_start(&week_start(&start.first_day))) / (7.0 * DAY))
            .round() as i64
            + 1,
    )
}

/// "08:00" for minutes after midnight.
pub fn clock_of(minutes: f64) -> String {
    let m = minutes as i64;
    format!("{:02}:{:02}", m / 60, m % 60)
}

// ---------------------------------------------------------------- the week as a time grid

/// The hours a week's grid shows, in minutes after midnight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeAxis {
    pub from: f64,
    pub to: f64,
}

/// The usual teaching day: 07:00–18:00.
pub const USUAL_HOURS: TimeAxis = TimeAxis {
    from: 7.0 * 60.0,
    to: 18.0 * 60.0,
};

/// 07:00–18:00, widened to whole hours around anything that starts earlier or ends later (never past midnight).
pub fn time_axis(items: &[(f64, f64)]) -> TimeAxis {
    let TimeAxis { mut from, mut to } = USUAL_HOURS;
    for (start, end) in items {
        let s = minute_of_day(*start);
        let e = (24.0 * 60.0_f64).min(s + 0.0_f64.max((end - start) / MINUTE));
        from = from.min((s / 60.0).floor() * 60.0);
        to = to.max((e / 60.0).ceil() * 60.0);
    }
    TimeAxis { from, to }
}

/// Where an item sits among those it shares time with: `column` of `columns`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Its index in the items given.
    pub index: usize,
    pub column: usize,
    pub columns: usize,
}

/// Items whose times overlap sit side by side (`sideBySide`): items that overlap, directly or through another,
/// share the width, each in the first column free when it starts. Touching isn't overlapping. In the order of the
/// items sorted by start (longest first on a tie).
pub fn side_by_side(items: &[(f64, f64)]) -> Vec<Placed> {
    let mut sorted: Vec<usize> = (0..items.len()).collect();
    sort_by(&mut sorted, &|a: &usize, b: &usize| {
        cmp(items[*a].0, items[*b].0).then(cmp(items[*b].1, items[*a].1))
    });
    let mut placed: Vec<Placed> = Vec::new();
    let mut group: Vec<usize> = Vec::new();
    let mut ends: Vec<f64> = Vec::new();
    let mut group_end = f64::NEG_INFINITY;
    let close = |placed: &mut Vec<Placed>, group: &mut Vec<usize>, ends: &mut Vec<f64>| {
        for &p in group.iter() {
            placed[p].columns = ends.len();
        }
        group.clear();
        ends.clear();
    };
    for i in sorted {
        let (start, end) = items[i];
        if start >= group_end {
            close(&mut placed, &mut group, &mut ends);
            group_end = f64::NEG_INFINITY;
        }
        let column = match ends.iter().position(|e| *e <= start) {
            Some(c) => {
                ends[c] = end;
                c
            }
            None => {
                ends.push(end);
                ends.len() - 1
            }
        };
        placed.push(Placed {
            index: i,
            column,
            columns: 1,
        });
        group.push(placed.len() - 1);
        group_end = group_end.max(end);
    }
    close(&mut placed, &mut group, &mut ends);
    placed
}

// ---------------------------------------------------------------- moved classes and extra meetings

/// A slot as the Student reads it: weekday (0 Monday), minutes after midnight WIB, room.
#[derive(Debug, Clone, PartialEq)]
pub struct UsualSlot {
    pub weekday: i64,
    pub start: f64,
    pub end: f64,
    pub room: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveKind {
    Time,
    Day,
    Room,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Moved {
    pub kinds: Vec<MoveKind>,
    pub usual: UsualSlot,
}

#[derive(Debug, Clone, Default)]
pub struct SlotMarks {
    /// Meetings that replace the week's meeting at the course's usual slot, by SIX meeting id.
    pub moved: HashMap<String, Moved>,
    /// Meetings on top of the week's usual ones, in the order found.
    pub extra: Vec<String>,
}

/// A weekly slot: weekday from Sunday, minutes after midnight WIB, length in ms (`usualSlots`'s).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    weekday: i64,
    start: f64,
    length: f64,
}

fn sunday_index(ms: f64) -> i64 {
    (((ms + WIB) / DAY).floor() as i64 + 4).rem_euclid(7)
}

fn slot_of(s: &ClassSession) -> Slot {
    Slot {
        weekday: sunday_index(s.start),
        start: minute_of_day(s.start),
        length: s.end - s.start,
    }
}

fn same_slot(s: &ClassSession, slot: &Slot) -> bool {
    slot_of(s) == *slot
}

/// The course's usual weekly slot(s) (`usualSlots`): met at least twice and still in use; one seen once has that.
fn usual_slots(sessions: &[&ClassSession]) -> Vec<Slot> {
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
    // (slot, count, last start), in the order first seen.
    let mut seen: Vec<(Slot, usize, f64)> = Vec::new();
    for s in &regular {
        let slot = slot_of(s);
        match seen.iter_mut().find(|e| e.0 == slot) {
            Some(e) => {
                e.1 += 1;
                e.2 = s.start;
            }
            None => seen.push((slot, 1, s.start)),
        }
    }
    let recurring: Vec<&(Slot, usize, f64)> = seen.iter().filter(|e| e.1 >= 2).collect();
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

/// The most common room among sessions; None when there's no clear one (fewer than two meetings in it).
fn usual_room(sessions: &[&ClassSession]) -> Option<String> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for s in sessions {
        if let Some(room) = s.room.as_deref().filter(|r| !r.is_empty()) {
            match counts.iter_mut().find(|c| c.0 == room) {
                Some(c) => c.1 += 1,
                None => counts.push((room, 1)),
            }
        }
    }
    sort_by(&mut counts, &|a: &(&str, usize), b: &(&str, usize)| {
        b.1.cmp(&a.1)
    });
    counts
        .first()
        .filter(|best| best.1 >= 2)
        .map(|best| best.0.to_string())
}

fn group_by<'a>(
    items: &[&'a ClassSession],
    key: impl Fn(&ClassSession) -> String,
) -> Vec<Vec<&'a ClassSession>> {
    let mut groups: Vec<(String, Vec<&'a ClassSession>)> = Vec::new();
    for item in items {
        let k = key(item);
        match groups.iter_mut().find(|g| g.0 == k) {
            Some(g) => g.1.push(item),
            None => groups.push((k, vec![item])),
        }
    }
    groups.into_iter().map(|g| g.1).collect()
}

/// How SIX's regular meetings sit against their course's usual weekly slot(s) (`slotMarks`), which SIX never
/// marks. A slot is usual once the course met in it at least twice. A meeting off the usual slot is a move only
/// when it stands in for the week's meeting at a usual slot that didn't happen (another time that day first, then
/// another weekday); with the week's usual meetings all held, it's an extra meeting. An exam holds its day's slot.
/// A meeting at its usual slot in another room than the course usually meets in moved room.
pub fn slot_marks(schedule: &[ClassSession]) -> SlotMarks {
    let mut marks = SlotMarks::default();
    let all: Vec<&ClassSession> = schedule.iter().collect();
    for sessions in group_by(&all, |s| s.course_code.clone()) {
        let regular: Vec<&ClassSession> = sessions
            .iter()
            .copied()
            .filter(|s| !is_exam_activity(&s.activity))
            .collect();
        let slots: Vec<Slot> = usual_slots(&regular)
            .into_iter()
            .filter(|slot| regular.iter().filter(|s| same_slot(s, slot)).count() >= 2)
            .collect();
        if slots.is_empty() {
            continue;
        }
        let room = usual_room(&regular);
        let usual = |slot: &Slot| UsualSlot {
            weekday: (slot.weekday + 6) % 7,
            start: slot.start,
            end: slot.start + slot.length / MINUTE,
            room: room.clone(),
        };
        let other_room = |s: &ClassSession| room.is_some() && s.room.is_some() && s.room != room;
        for week in group_by(&sessions, |s| week_start(&wib_day(s.start))) {
            let held = |slot: &Slot| {
                week.iter().any(|s| {
                    if is_exam_activity(&s.activity) {
                        sunday_index(s.start) == slot.weekday
                    } else {
                        same_slot(s, slot)
                    }
                })
            };
            let mut free: Vec<Slot> = slots.iter().copied().filter(|slot| !held(slot)).collect();
            let mut regular_week: Vec<&ClassSession> = week
                .iter()
                .copied()
                .filter(|x| !is_exam_activity(&x.activity))
                .collect();
            sort_by(
                &mut regular_week,
                &|a: &&ClassSession, b: &&ClassSession| cmp(a.start, b.start),
            );
            let mut off: Vec<&ClassSession> = Vec::new();
            for s in regular_week {
                match slots.iter().find(|slot| same_slot(s, slot)) {
                    None => off.push(s),
                    Some(at) if other_room(s) => {
                        marks.moved.insert(
                            s.id.clone(),
                            Moved {
                                kinds: vec![MoveKind::Room],
                                usual: usual(at),
                            },
                        );
                    }
                    Some(_) => {}
                }
            }
            let stand_in = |s: &ClassSession, slot: Slot, kind: MoveKind, free: &mut Vec<Slot>| {
                if let Some(i) = free.iter().position(|x| *x == slot) {
                    free.remove(i);
                }
                let kinds = if other_room(s) {
                    vec![kind, MoveKind::Room]
                } else {
                    vec![kind]
                };
                (
                    s.id.clone(),
                    Moved {
                        kinds,
                        usual: usual(&slot),
                    },
                )
            };
            // Another time on a usual day first, so another weekday never takes that day's slot from it.
            let mut elsewhere = Vec::new();
            for s in off {
                match free
                    .iter()
                    .find(|x| x.weekday == sunday_index(s.start))
                    .copied()
                {
                    Some(slot) => {
                        let (id, moved) = stand_in(s, slot, MoveKind::Time, &mut free);
                        marks.moved.insert(id, moved);
                    }
                    None => elsewhere.push(s),
                }
            }
            // Then another weekday, standing in for the nearest usual meeting that didn't happen.
            for s in elsewhere {
                let distance =
                    |slot: &Slot| ((slot.weekday + 6) % 7 - monday_index(&wib_day(s.start))).abs();
                let mut ranked = free.clone();
                sort_by(&mut ranked, &|a: &Slot, b: &Slot| {
                    distance(a).cmp(&distance(b))
                });
                match ranked.first().copied() {
                    Some(nearest) => {
                        let (id, moved) = stand_in(s, nearest, MoveKind::Day, &mut free);
                        marks.moved.insert(id, moved);
                    }
                    None => marks.extra.push(s.id.clone()),
                }
            }
        }
    }
    marks
}

// ---------------------------------------------------------------- overlaps

/// Sessions of different courses whose times overlap, with the overlapping part (ms).
#[derive(Debug, Clone, PartialEq)]
pub struct Overlap<'a> {
    pub a: &'a ClassSession,
    pub b: &'a ClassSession,
    pub from: f64,
    pub to: f64,
}

/// Sessions of different courses whose times overlap, earliest first.
pub fn overlaps<'a>(schedule: &[&'a ClassSession]) -> Vec<Overlap<'a>> {
    let mut sorted: Vec<&ClassSession> = schedule.to_vec();
    sort_by(&mut sorted, &|x: &&ClassSession, y: &&ClassSession| {
        cmp(x.start, y.start).then_with(|| locale_compare(&x.course_code, &y.course_code))
    });
    let mut found = Vec::new();
    for i in 0..sorted.len() {
        let mut j = i + 1;
        while j < sorted.len() && sorted[j].start < sorted[i].end {
            let (a, b) = (sorted[i], sorted[j]);
            if a.course_code != b.course_code {
                found.push(Overlap {
                    a,
                    b,
                    from: b.start,
                    to: a.end.min(b.end),
                });
            }
            j += 1;
        }
    }
    found
}

/// The pair's key, the same whichever comes first ("KU5014+PL3032").
pub fn pair_key(o: &Overlap<'_>) -> String {
    let mut codes = [o.a.course_code.as_str(), o.b.course_code.as_str()];
    codes.sort_by(|a, b| crate::json::js_cmp(a, b));
    codes.join("+")
}

// ---------------------------------------------------------------- meetings outside SIX

/// A meeting a lecturer announced only in Edunex text, on a day SIX's read timetable doesn't list it.
#[derive(Debug, Clone, PartialEq)]
pub struct OutsideMeeting {
    pub code: String,
    pub number: f64,
    pub start: f64,
    pub end: f64,
    pub online: bool,
    pub link: Option<String>,
    /// On a day with a class SIX shows that the app couldn't read, maybe this one: never said to be missing.
    pub maybe_in_six: bool,
}

/// What Edunex holds per course, for the meetings it knows.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdunexCourses<'a> {
    pub materials: Option<&'a BTreeMap<String, Vec<Material>>>,
    pub announcements: Option<&'a BTreeMap<String, Vec<Announcement>>>,
    pub presence: Option<&'a BTreeMap<String, Vec<PresenceSession>>>,
}

impl EdunexCourses<'_> {
    fn materials(&self, code: &str) -> &[Material] {
        self.materials
            .and_then(|m| m.get(code))
            .map_or(&[], Vec::as_slice)
    }
    fn announcements(&self, code: &str) -> &[Announcement] {
        self.announcements
            .and_then(|m| m.get(code))
            .map_or(&[], Vec::as_slice)
    }
    fn presence(&self, code: &str) -> &[PresenceSession] {
        self.presence
            .and_then(|m| m.get(code))
            .map_or(&[], Vec::as_slice)
    }
}

/// Meetings a lecturer announced only in Edunex text in a month whose own SIX timetable page was read, on a day
/// SIX doesn't list for that course (`meetingsOutsideSix`). Nothing while SIX's timetable isn't known.
pub fn meetings_outside_six(
    codes: &[String],
    schedule: Option<&[ClassSession]>,
    months: Option<&[String]>,
    edunex: EdunexCourses<'_>,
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
        let announced = announced_meetings(edunex.materials(code), edunex.announcements(code));
        if announced.is_empty() {
            continue;
        }
        for meeting in course_meetings(
            code,
            edunex.presence(code),
            Some(schedule),
            &announced,
            months,
            &[],
        ) {
            let Some(item) = meeting.announced.filter(|_| meeting.not_in_six) else {
                continue;
            };
            out.push(OutsideMeeting {
                code: code.clone(),
                number: item.number,
                start: item.start,
                end: item.end,
                online: item.online,
                link: item.link,
                maybe_in_six: may_be_in_six(unread, code, item.start),
            });
        }
    }
    sort_by(&mut out, &|a: &OutsideMeeting, b: &OutsideMeeting| {
        cmp(a.start, b.start)
    });
    out
}

// ---------------------------------------------------------------- Presence by handing in a Task

/// An Edunex Presence window counted by handing in a Task: a time to hand something in, not a place to be.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskWindow {
    pub code: String,
    pub presence: PresenceSession,
    /// The Task to hand in, when the app knows it.
    pub task: Option<Task>,
    /// SIX's meeting it stands for that day, when SIX lists one.
    pub six: Option<ClassSession>,
}

/// A Presence window Edunex counts by a handed-in Task.
pub fn is_task_window(presence: &PresenceSession) -> bool {
    presence.counts_by.iter().any(|l| l.kind == "assignment")
}

/// The Task a Presence window counts by (`presenceAction(...).task`): the first link that is a Task the app knows,
/// else the first link, when that's a Task.
pub fn window_task<'t>(session: &PresenceSession, tasks: &'t [Task]) -> Option<&'t Task> {
    let id_of = |t: &Task| crate::json::number_to_string(t.id);
    let known = session
        .counts_by
        .iter()
        .find(|l| l.kind == "assignment" && tasks.iter().any(|t| id_of(t) == l.id));
    let first = known.or(session.counts_by.first())?;
    if first.kind != "assignment" {
        return None;
    }
    tasks.iter().find(|t| id_of(t) == first.id)
}

/// SIX's roomless meetings that stand for a Task window (`handInCopies`): a time to hand in, never a clash.
pub fn hand_in_copies(windows: &[TaskWindow]) -> HashSet<String> {
    windows
        .iter()
        .filter_map(|w| w.six.as_ref())
        .filter(|s| s.room.is_none())
        .map(|s| s.id.clone())
        .collect()
}

/// Each course's Task windows, with SIX's meeting of that day (the most overlapping) and the Task when known.
pub fn task_windows(
    presence: Option<&BTreeMap<String, Vec<PresenceSession>>>,
    schedule: &[ClassSession],
    tasks: &[Task],
) -> Vec<TaskWindow> {
    let mut windows = Vec::new();
    for (code, sessions) in presence.into_iter().flatten() {
        for p in sessions.iter().filter(|p| is_task_window(p)) {
            let overlap = |s: &ClassSession| s.end.min(p.closes_at) - s.start.max(p.opens_at);
            let mut six: Vec<&ClassSession> = schedule
                .iter()
                .filter(|s| {
                    s.course_code == *code
                        && !is_exam_activity(&s.activity)
                        && wib_day(s.start) == wib_day(p.opens_at)
                        && overlap(s) > 0.0
                })
                .collect();
            sort_by(&mut six, &|a: &&ClassSession, b: &&ClassSession| {
                cmp(overlap(b), overlap(a))
            });
            windows.push(TaskWindow {
                code: code.clone(),
                presence: p.clone(),
                task: window_task(p, tasks).cloned(),
                six: six.first().map(|s| (*s).clone()),
            });
        }
    }
    sort_by(&mut windows, &|a: &TaskWindow, b: &TaskWindow| {
        cmp(a.presence.opens_at, b.presence.opens_at)
    });
    windows
}

// ---------------------------------------------------------------- what Edunex knows without SIX

/// A meeting as Edunex knows it, for a Student not signed in to SIX. No room: that's SIX's.
#[derive(Debug, Clone, PartialEq)]
pub struct EdunexMeeting {
    pub code: String,
    pub start: f64,
    pub end: f64,
    pub number: Option<f64>,
    pub online: bool,
    pub link: Option<String>,
}

/// Every meeting Edunex knows for these courses: its Presence windows (except Task windows) and meetings
/// announced in its text, one per day.
pub fn edunex_meetings(codes: &[String], edunex: EdunexCourses<'_>) -> Vec<EdunexMeeting> {
    let mut out = Vec::new();
    for code in codes {
        let announced = announced_meetings(edunex.materials(code), edunex.announcements(code));
        let windows: Vec<PresenceSession> = edunex
            .presence(code)
            .iter()
            .filter(|p| !is_task_window(p))
            .cloned()
            .collect();
        for meeting in course_meetings(code, &windows, None, &announced, &[], &[]) {
            out.push(EdunexMeeting {
                code: code.clone(),
                start: meeting.start,
                end: meeting.end,
                number: meeting.announced.as_ref().map(|a| a.number),
                online: meeting.announced.as_ref().is_some_and(|a| a.online),
                link: meeting.announced.and_then(|a| a.link),
            });
        }
    }
    sort_by(&mut out, &|a: &EdunexMeeting, b: &EdunexMeeting| {
        cmp(a.start, b.start).then_with(|| locale_compare(&a.code, &b.code))
    });
    out
}

// ---------------------------------------------------------------- days of the schedule

/// ITB calendar events worth marking on a schedule.
pub fn is_schedule_event(kind: CalendarKind) -> bool {
    matches!(
        kind,
        CalendarKind::Uts
            | CalendarKind::Uas
            | CalendarKind::Holiday
            | CalendarKind::LectureStart
            | CalendarKind::LectureEnd
            | CalendarKind::Drs
            | CalendarKind::Urs
    )
}

/// Periods with no regular lectures: a lecture SIX still lists then may not happen.
pub fn is_no_lectures(kind: CalendarKind) -> bool {
    matches!(
        kind,
        CalendarKind::Uts | CalendarKind::Uas | CalendarKind::Holiday
    )
}

/// Another course a class overlaps that day, with the overlapping part.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassOverlap {
    pub code: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledClass {
    pub session: ClassSession,
    pub exam: bool,
    pub moved: Option<Moved>,
    /// On top of the week's usual meeting(s): an extra meeting, not a move.
    pub extra: bool,
    pub overlaps: Vec<ClassOverlap>,
    /// A lecture inside an exam week or a holiday on ITB's calendar (that event): it may not happen.
    pub uncertain: Option<CalendarEvent>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduleDay {
    pub day: String,
    pub classes: Vec<ScheduledClass>,
    pub outside: Vec<OutsideMeeting>,
    /// Without SIX: the meetings Edunex knows that day.
    pub edunex: Vec<EdunexMeeting>,
    /// Presence windows opening that day that count by a handed-in Task.
    pub windows: Vec<TaskWindow>,
    /// Tasks due that day, by deadline (a Task window's own Task left out: the window speaks for it).
    pub due: Vec<Task>,
    /// ITB calendar events covering that day.
    pub events: Vec<CalendarEvent>,
    pub holiday: Option<CalendarEvent>,
    /// Meetings SIX shows that day that the app couldn't read: the day isn't free, whatever else it holds.
    pub unread: Vec<UnreadSession>,
}

#[derive(Debug, Clone, Default)]
pub struct ScheduleInput {
    pub schedule: Vec<ClassSession>,
    pub outside: Vec<OutsideMeeting>,
    /// The Tasks to show (the caller picks open ones).
    pub tasks: Vec<Task>,
    pub events: Vec<CalendarEvent>,
    pub windows: Vec<TaskWindow>,
    pub edunex: Vec<EdunexMeeting>,
    pub unread: Vec<UnreadSession>,
}

/// What each day holds (`scheduleDays`).
pub fn schedule_days(days: &[String], input: &ScheduleInput) -> Vec<ScheduleDay> {
    let marks = slot_marks(&input.schedule);
    let events: Vec<&CalendarEvent> = input
        .events
        .iter()
        .filter(|e| is_schedule_event(e.kind))
        .collect();
    let hand_in = hand_in_copies(&input.windows);
    let shown: Vec<&ClassSession> = input
        .schedule
        .iter()
        .filter(|s| !hand_in.contains(&s.id))
        .collect();
    let clashes = overlaps(&shown);
    days.iter()
        .map(|day| {
            let covering: Vec<CalendarEvent> = events
                .iter()
                .filter(|e| *e.first_day <= **day && **day <= *e.last_day)
                .map(|e| (*e).clone())
                .collect();
            let no_lectures = covering.iter().find(|e| is_no_lectures(e.kind)).cloned();
            let mut sessions: Vec<&ClassSession> = shown
                .iter()
                .copied()
                .filter(|s| wib_day(s.start) == *day)
                .collect();
            sort_by(&mut sessions, &|a: &&ClassSession, b: &&ClassSession| {
                cmp(a.start, b.start).then_with(|| locale_compare(&a.course_code, &b.course_code))
            });
            let classes = sessions
                .into_iter()
                .map(|session| {
                    let exam = is_exam_activity(&session.activity);
                    ScheduledClass {
                        session: session.clone(),
                        exam,
                        moved: marks.moved.get(&session.id).cloned(),
                        extra: marks.extra.contains(&session.id),
                        overlaps: clashes
                            .iter()
                            .filter(|o| o.a.id == session.id || o.b.id == session.id)
                            .map(|o| ClassOverlap {
                                code: if o.a.id == session.id {
                                    o.b.course_code.clone()
                                } else {
                                    o.a.course_code.clone()
                                },
                                from: o.from,
                                to: o.to,
                            })
                            .collect(),
                        uncertain: if exam { None } else { no_lectures.clone() },
                    }
                })
                .collect();
            let windows: Vec<TaskWindow> = input
                .windows
                .iter()
                .filter(|w| wib_day(w.presence.opens_at) == *day)
                .cloned()
                .collect();
            let window_tasks: HashSet<String> = windows
                .iter()
                .filter_map(|w| w.task.as_ref())
                .map(|t| crate::json::number_to_string(t.id))
                .collect();
            let mut due: Vec<Task> = input
                .tasks
                .iter()
                .filter(|t| {
                    t.due_at.is_some_and(|d| wib_day(d) == *day)
                        && !window_tasks.contains(&crate::json::number_to_string(t.id))
                })
                .cloned()
                .collect();
            sort_by(&mut due, &|a: &Task, b: &Task| {
                cmp(a.due_at.unwrap_or(0.0), b.due_at.unwrap_or(0.0))
            });
            ScheduleDay {
                day: day.clone(),
                classes,
                outside: input
                    .outside
                    .iter()
                    .filter(|m| wib_day(m.start) == *day)
                    .cloned()
                    .collect(),
                edunex: input
                    .edunex
                    .iter()
                    .filter(|m| wib_day(m.start) == *day)
                    .cloned()
                    .collect(),
                windows,
                due,
                holiday: covering
                    .iter()
                    .find(|e| e.kind == CalendarKind::Holiday)
                    .cloned(),
                events: covering,
                unread: input
                    .unread
                    .iter()
                    .filter(|u| u.day == *day)
                    .cloned()
                    .collect(),
            }
        })
        .collect()
}

/// A day with nothing on it: never one with a meeting the app couldn't read.
pub fn is_empty_day(day: &ScheduleDay) -> bool {
    day.classes.is_empty()
        && day.outside.is_empty()
        && day.edunex.is_empty()
        && day.windows.is_empty()
        && day.due.is_empty()
        && day.unread.is_empty()
}

#[cfg(test)]
mod tests;
