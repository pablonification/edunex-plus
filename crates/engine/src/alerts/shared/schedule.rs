//! SIX's timetable as the schedule alerts reason with it, from `core/schedule.ts`: a meeting moved off its
//! course's usual slot or on top of it, classes of different courses that overlap, Presence windows counted
//! by handing in a Task (and SIX's roomless copy of them), and what moved between two reads. Copied until
//! `crates/core` has them.

use super::attendance::{Slot, by_start, presence_action, usual_slots};
use edunex_core::attendance::is_exam_activity;
use edunex_core::js::{locale_compare, sort_by};
use super::time::{MINUTE, monday_index, week_start, wib_day, wib_minutes, wib_weekday};
use crate::alerts::data::Keyed;
use edunex_core::models::{ClassSession, PresenceSession, Task};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// A slot as the Student reads it: weekday (0 Monday), minutes after midnight WIB, room.
#[derive(Debug, Clone, PartialEq)]
pub struct UsualSlot {
    pub weekday: i64,
    pub start: f64,
    pub end: f64,
    pub room: Option<String>,
}

#[derive(Debug, Default)]
pub struct SlotMarks {
    /// Meetings that replace the week's meeting at the course's usual slot, by SIX meeting id.
    pub moved: HashMap<String, UsualSlot>,
    /// Meetings on top of the week's usual ones.
    pub extra: HashSet<String>,
}

fn same_slot(s: &ClassSession, slot: &Slot) -> bool {
    wib_weekday(s.start) == slot.weekday
        && wib_minutes(s.start) == slot.start
        && s.end - s.start == slot.length
}

/// The most common room among sessions; None when there's no clear one (fewer than two).
fn usual_room(sessions: &[&ClassSession]) -> Option<String> {
    let mut order: Vec<&str> = Vec::new();
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for s in sessions {
        if let Some(room) = s.room.as_deref().filter(|r| !r.is_empty()) {
            if !counts.contains_key(room) {
                order.push(room);
            }
            *counts.entry(room).or_default() += 1;
        }
    }
    let mut ranked: Vec<(&str, usize)> = order.iter().map(|r| (*r, counts[r])).collect();
    sort_by(&mut ranked, &|a: &(&str, usize), b: &(&str, usize)| {
        b.1.cmp(&a.1)
    });
    ranked
        .first()
        .filter(|best| best.1 >= 2)
        .map(|best| best.0.to_string())
}

/// `groupBy`: groups in the order their first item came.
fn group_by<'a>(
    items: &[&'a ClassSession],
    key: impl Fn(&ClassSession) -> String,
) -> Vec<Vec<&'a ClassSession>> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&'a ClassSession>> = HashMap::new();
    for item in items {
        let k = key(item);
        if !groups.contains_key(&k) {
            order.push(k.clone());
        }
        groups.entry(k).or_default().push(item);
    }
    order
        .into_iter()
        .map(|k| groups.remove(&k).unwrap_or_default())
        .collect()
}

/// `slotMarks`: how SIX's regular meetings sit against their course's usual weekly slot(s).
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
                        wib_weekday(s.start) == slot.weekday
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
            sort_by(&mut regular_week, &by_start);
            let mut off: Vec<&ClassSession> = Vec::new();
            for s in regular_week {
                match slots.iter().find(|slot| same_slot(s, slot)) {
                    None => off.push(s),
                    Some(at) if other_room(s) => {
                        marks.moved.insert(s.id.clone(), usual(at));
                    }
                    Some(_) => {}
                }
            }
            // Another time on a usual day first, so another weekday never takes that day's slot from it.
            let mut elsewhere = Vec::new();
            for s in off {
                match free.iter().position(|x| x.weekday == wib_weekday(s.start)) {
                    Some(i) => {
                        let slot = free.remove(i);
                        marks.moved.insert(s.id.clone(), usual(&slot));
                    }
                    None => elsewhere.push(s),
                }
            }
            // Then another weekday, standing in for the nearest usual meeting that didn't happen.
            for s in elsewhere {
                let distance =
                    |slot: &Slot| (usual(slot).weekday - monday_index(&wib_day(s.start))).abs();
                let mut ranked: Vec<Slot> = free.clone();
                sort_by(&mut ranked, &|a: &Slot, b: &Slot| {
                    distance(a).cmp(&distance(b))
                });
                match ranked.first() {
                    Some(nearest) => {
                        let nearest = *nearest;
                        if let Some(i) = free.iter().position(|x| *x == nearest) {
                            free.remove(i);
                        }
                        marks.moved.insert(s.id.clone(), usual(&nearest));
                    }
                    None => {
                        marks.extra.insert(s.id.clone());
                    }
                }
            }
        }
    }
    marks
}

/// Sessions of different courses whose times overlap (`Overlap`).
#[derive(Debug, Clone)]
pub struct Overlap<'a> {
    pub a: &'a ClassSession,
    pub b: &'a ClassSession,
    pub from: f64,
    pub to: f64,
}

/// `overlaps`: earliest first.
pub fn overlaps<'a>(schedule: &[&'a ClassSession]) -> Vec<Overlap<'a>> {
    let mut sorted: Vec<&ClassSession> = schedule.to_vec();
    sort_by(&mut sorted, &|x: &&ClassSession, y: &&ClassSession| {
        (x.start - y.start)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| locale_compare(&x.course_code, &y.course_code))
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

/// The pair's key, the same whichever comes first (JS's default sort: by UTF-16 code units).
pub fn pair_key(o: &Overlap<'_>) -> String {
    let mut codes = [o.a.course_code.as_str(), o.b.course_code.as_str()];
    codes.sort_by(|a, b| edunex_core::json::js_cmp(a, b));
    codes.join("+")
}

/// A Presence window counted by handing in a Task, with SIX's meeting of that day.
#[derive(Clone)]
pub struct TaskWindow<'a> {
    pub six: Option<&'a ClassSession>,
}

pub fn is_task_window(presence: &PresenceSession) -> bool {
    presence.counts_by.iter().any(|l| l.kind == "assignment")
}

/// `taskWindows`, as far as SIX's meeting each stands for.
pub fn task_windows<'a>(
    presence: Option<&Keyed<Vec<PresenceSession>>>,
    schedule: &'a [ClassSession],
    tasks: &[Task],
) -> Vec<TaskWindow<'a>> {
    let mut windows: Vec<(f64, TaskWindow<'a>)> = Vec::new();
    for (code, sessions) in presence.into_iter().flat_map(|p| p.iter()) {
        for p in sessions {
            if !is_task_window(p) {
                continue;
            }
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
                (overlap(b) - overlap(a))
                    .partial_cmp(&0.0)
                    .unwrap_or(Ordering::Equal)
            });
            // The Task is worked out as TS does, though only SIX's meeting is read here.
            let _ = presence_action(p, tasks);
            windows.push((
                p.opens_at,
                TaskWindow {
                    six: six.first().copied(),
                },
            ));
        }
    }
    sort_by(
        &mut windows,
        &|a: &(f64, TaskWindow), b: &(f64, TaskWindow)| {
            (a.0 - b.0).partial_cmp(&0.0).unwrap_or(Ordering::Equal)
        },
    );
    windows.into_iter().map(|(_, w)| w).collect()
}

/// SIX's meetings that stand for a Task window.
pub fn hand_in_meetings(windows: &[TaskWindow<'_>]) -> HashSet<String> {
    windows
        .iter()
        .filter_map(|w| w.six.map(|s| s.id.clone()))
        .collect()
}

/// SIX's roomless meetings that stand for a Task window (`handInCopies`).
pub fn hand_in_copies(windows: &[TaskWindow<'_>]) -> HashSet<String> {
    windows
        .iter()
        .filter_map(|w| {
            w.six
                .filter(|s| s.room.as_deref().is_none_or(str::is_empty))
                .map(|s| s.id.clone())
        })
        .collect()
}

/// A SIX meeting whose time or room changed between two reads (`SessionChange`).
pub struct SessionChange<'a> {
    pub before: &'a ClassSession,
    pub after: &'a ClassSession,
}

/// `sessionChanges`.
pub fn session_changes<'a>(
    previous: &'a [ClassSession],
    next: &'a [ClassSession],
) -> Vec<SessionChange<'a>> {
    let before: HashMap<&str, &ClassSession> =
        previous.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut changes = Vec::new();
    for after in next {
        let Some(old) = before.get(after.id.as_str()) else {
            continue;
        };
        let time = old.start != after.start || old.end != after.end;
        let new_room = after.room.as_deref().filter(|r| !r.is_empty());
        let room = old.room.as_deref().unwrap_or("") != after.room.as_deref().unwrap_or("")
            && new_room.is_some();
        if time || room {
            changes.push(SessionChange { before: old, after });
        }
    }
    changes
}

/// The schedule's reminders, by alert id prefix.
pub const OVERLAP_ALERT: &str = "schedule.overlap:";
pub const EXAM_WEEK_ALERT: &str = "exam.week:";
pub const EXAM_TOMORROW_ALERT: &str = "exam.tomorrow:";
pub const EXAM_TODAY_ALERT: &str = "exam.today:";
