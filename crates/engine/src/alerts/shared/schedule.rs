//! SIX's timetable as the schedule alerts reason with it, from `core/schedule.ts`: a meeting moved off its
//! course's usual slot or on top of it, classes of different courses that overlap, Presence windows counted
//! by handing in a Task (and SIX's roomless copy of them), and what moved between two reads. The moved and
//! extra meetings are core's; the rest is copied until `crates/core` has it.

use super::attendance::presence_action;
use super::time::wib_day;
use crate::alerts::data::Keyed;
use edunex_core::attendance::is_exam_activity;
use edunex_core::js::{locale_compare, sort_by};
use edunex_core::models::{ClassSession, PresenceSession, Task};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Meetings moved off their course's usual slot, and extra ones: core's (`crates/core/src/timetable.rs`).
pub use edunex_core::timetable::{SlotMarks, UsualSlot, slot_marks};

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
