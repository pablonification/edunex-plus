//! After a class (`src/core/attendance.ts`, "after a class"): SIX's count per course over time
//! ([`append_count`]), and what that count did after each class ([`class_results`]), which the status feed
//! keeps and Presensi, its badge and the alert read. The rest of attendance.ts (a course's health, the
//! absence budget, Presensi's groups, a clash's pick, the next class day) isn't ported yet.

use crate::models::{ClassSession, SixClassResult, SixClassResultResult, SixCount, SixCourse};
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
const WIB: i64 = 7 * HOUR;

/// SIX's count per course over time: the changes only, the last 30 per course (`CountLog`).
pub type CountLog = BTreeMap<String, Vec<SixCount>>;
/// What SIX's count did after each class, by SIX's meeting id (`ClassResults`).
pub type ClassResults = BTreeMap<String, SixClassResult>;

const LOG_KEEP: usize = 30;
/// Results are kept this long after their class.
const RESULTS_KEEP: f64 = (14 * DAY) as f64;

static EXAM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(UTS|UAS|Ujian|Kuis|Quiz|Exam)(?-u:\b)").unwrap());

/// An exam, a quiz: not a class whose attendance counts.
pub fn is_exam_activity(activity: &str) -> bool {
    EXAM.is_match(activity)
}

/// The log with each course's count as read at `at`, appended only where it changed, and only for the
/// courses SIX lists now: a course SIX no longer lists (last term's) takes its history with it.
pub fn append_count(log: &CountLog, courses: &[SixCourse], at: f64) -> CountLog {
    let mut next = log.clone();
    if !courses.is_empty() {
        next.retain(|code, _| courses.iter().any(|c| c.code == *code));
    }
    for course in courses {
        let Some(attendance) = &course.attendance else {
            continue;
        };
        let list = next.entry(course.code.clone()).or_default();
        if list.last().is_some_and(|last| {
            last.attended == attendance.attended && last.held == attendance.held
        }) {
            continue;
        }
        list.push(SixCount {
            at,
            attended: attendance.attended,
            held: attendance.held,
        });
        if list.len() > LOG_KEEP {
            list.drain(..list.len() - LOG_KEEP);
        }
    }
    // An empty history the entry above made for a course with none read stays out, as in TS.
    next.retain(|code, list| !list.is_empty() || log.contains_key(code));
    next
}

/// Counted: both went up. Absent: SIX held the meeting but didn't count the Student. Missing: SIX's count
/// didn't move (not recorded yet).
pub fn after_class(before: &SixCount, now: &SixCount) -> SixClassResultResult {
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

/// When the app may say SIX didn't count a class: a few hours after it ends (lecturers fill SIX in after
/// class), and still the same WIB day: (at, until the day's end).
pub fn result_gate(session: &ClassSession) -> (f64, f64) {
    let start = session.start as i64;
    let day_start = (start + WIB).div_euclid(DAY) * DAY - WIB;
    let day_end = (day_start + DAY) as f64;
    let at = (session.end + (30 * MINUTE) as f64)
        .max((session.end + (3 * HOUR) as f64).min(day_end - HOUR as f64));
    (at, day_end)
}

/// What SIX's count says about one class so far, where it can be told apart (`judgeClass`): from the count
/// before it started; only by what changed before the course's next class, never while the class before
/// it is uncounted; counted as soon as both numbers went up; absent or missing only from a count read
/// after the class ended, and never when the next class starts before [`result_gate`]. `read_at`: when
/// SIX's count was last read.
pub fn judge_class(
    session: &ClassSession,
    schedule: &[&ClassSession],
    log: &CountLog,
    previous: &ClassResults,
    read_at: f64,
) -> Option<(SixClassResultResult, f64)> {
    let counts = log.get(&session.course_code).map_or(&[][..], Vec::as_slice);
    let before = counts.iter().rfind(|c| c.at <= session.start)?;
    let mut siblings: Vec<&&ClassSession> = schedule
        .iter()
        .filter(|s| {
            s.course_code == session.course_code
                && s.id != session.id
                && !is_exam_activity(&s.activity)
        })
        .collect();
    crate::js::sort_by(&mut siblings, &|a: &&&ClassSession, b: &&&ClassSession| {
        by_start(a, b)
    });
    let prev = siblings.iter().rfind(|s| s.start < session.start);
    if let Some(prev) = prev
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
        .rfind(|c| c.at > session.start && c.at <= horizon.min(read_at));
    let result = after_class(before, after.unwrap_or(before));
    if result == SixClassResultResult::Counted {
        return Some((result, after.unwrap_or(before).at));
    }
    if read_at <= session.end || horizon <= result_gate(session).0 {
        return None;
    }
    Some((result, after.map_or(read_at, |a| a.at)))
}

/// What SIX's count did after each class, by SIX's meeting id (`classResults`). Kept 14 days.
pub fn class_results(
    previous: &ClassResults,
    log: &CountLog,
    schedule: &[ClassSession],
    now: f64,
    read_at: f64,
) -> ClassResults {
    let mut next: ClassResults = previous
        .iter()
        .filter(|(_, r)| r.start >= now - RESULTS_KEEP)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut classes: Vec<&ClassSession> = schedule
        .iter()
        .filter(|s| !is_exam_activity(&s.activity))
        .collect();
    crate::js::sort_by(&mut classes, &|a: &&ClassSession, b: &&ClassSession| {
        by_start(a, b)
    });
    for session in &classes {
        if session.start > now || session.start < now - RESULTS_KEEP {
            continue;
        }
        let old = next.get(&session.id).cloned();
        if old
            .as_ref()
            .is_some_and(|o| o.result == SixClassResultResult::Counted)
        {
            continue;
        }
        let Some((result, at)) = judge_class(session, &classes, log, &next, read_at) else {
            continue;
        };
        let base = |result, at, was_at| SixClassResult {
            course_code: session.course_code.clone(),
            start: session.start,
            end: session.end,
            result,
            at,
            was_at,
        };
        if result == SixClassResultResult::Counted {
            next.insert(session.id.clone(), base(result, at, old.map(|o| o.at)));
            continue;
        }
        // Missing, then SIX held the class without counting the Student: it says more now.
        if let Some(old) = old {
            if old.result == SixClassResultResult::Missing && result == SixClassResultResult::Absent
            {
                next.insert(session.id.clone(), base(result, at, None));
            }
            continue;
        }
        let (gate_at, until) = result_gate(session);
        if now < gate_at || now >= until {
            continue;
        }
        next.insert(session.id.clone(), base(result, now, None));
    }
    next
}

/// `a.start - b.start` as a sort's answer.
fn by_start(a: &ClassSession, b: &ClassSession) -> std::cmp::Ordering {
    a.start
        .partial_cmp(&b.start)
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// A result that still needs the Student: absent or missing, judged within the last two days, while SIX's
/// count for the course hasn't moved since.
pub fn result_needs_student(result: &SixClassResult, log: &CountLog, now: f64) -> bool {
    if result.result == SixClassResultResult::Counted || now - result.at > (2 * DAY) as f64 {
        return false;
    }
    !log.get(&result.course_code)
        .is_some_and(|counts| counts.iter().any(|c| c.at > result.at))
}
