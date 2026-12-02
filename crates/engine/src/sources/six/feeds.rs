//! SIX's feeds (`six/feeds.ts`, #76): the student status page (hourly; also the liveness check) for who the
//! Student is and this term's courses, with each course's count history and what it did after each class,
//! and the timetable (on launch and twice a day) for this month's and next month's meetings. The status page
//! is what the session rests on: SIX changing who the Student is or the term is all of SIX changing, but its
//! course table changing is said where the courses are listed (`part`, ADR 0012), as the timetable changing
//! is where it's shown (`shows`), and a meeting it can't read marks its day (ADR 0013).

use super::client::SixClient;
use super::dates::{HOUR, MINUTE};
use super::pages::{SixPages, paths};
use super::timetable::{next_month, read_month, wib_month};
use crate::errors::EngineError;
use crate::sources::skipped::Skipped;
use crate::sources::source::{Datasets, Feed, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::attendance::{append_count, class_results};
use edunex_core::models::datasets as ds;
use edunex_core::models::{ClassSession, SixCourse, SkippedRow, UnreadSession};
use std::sync::{Arc, Weak};

pub fn register_six_feeds(context: &Arc<dyn SourceContext>, client: &SixClient) {
    // Each run reads and stores through its own view of the two, so the report knows which run got what.
    // The feeds hold the context weakly: it holds them.
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let status_client = client.clone();
    let mut status = Feed::new("six.status", HOUR, 5 * MINUTE, move |current, read| {
        let Some(context) = weak.upgrade() else {
            return Ok(());
        };
        let context = context.for_read(read.clone());
        let client = status_client.noted(read);
        run_status(&*context, &client, current)
    });
    // Whose session this is, and today's attendance counts.
    status.priority = Priority::Now;
    status.part = Some(&["six.courses"]);
    context.feed(status);

    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let schedule_client = client.clone();
    let mut schedule = Feed::new(
        "six.schedule",
        12 * HOUR,
        30 * MINUTE,
        move |_current, read| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let client = schedule_client.noted(read);
            run_schedule(&*context, &client)
        },
    );
    // Today's classes.
    schedule.priority = Priority::Now;
    schedule.shows = Some(&["six.schedule", "six.scheduleMonths", "six.scheduleUnread"]);
    context.feed(schedule);
}

/// One run of "six.status".
pub fn run_status(
    context: &dyn SourceContext,
    client: &SixClient,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let status = client.status()?;
    if !current() {
        return Ok(());
    }
    let student = status.student;
    // A different Student signed in to SIX on this computer: nothing of the last one may show.
    let previous = context.get::<ds::SixStudent>();
    if previous.as_ref().is_some_and(|p| p.nim != student.nim) {
        context.remove("six.")?;
    }
    // The course table alone changed: the last courses stay, and their screens say so. Last term's aren't
    // this term's.
    if status.courses.is_err() && previous.as_ref().is_some_and(|p| p.term != student.term) {
        context.remove("six.courses")?;
    }
    context.set::<ds::SixStudent>(&student, &[])?;
    // A new term (or the saved one was stale): the timetable's address names the term, so it's read again now.
    if previous
        .as_ref()
        .is_some_and(|p| p.term != student.term || p.nim != student.nim)
    {
        context.run_now(Box::new(|feed| feed == "six.schedule"));
    }
    match status.courses {
        Err(changed) => Err(EngineError::part_changed(changed.message)),
        Ok(courses) => save_courses(context, &courses, &status.skipped),
    }
}

/// This term's courses as SIX just showed them, after the count's history and what it did after each class:
/// whoever hears of the new count finds those already up to date.
pub fn save_courses(
    context: &dyn SourceContext,
    courses: &[SixCourse],
    skipped: &[SkippedRow],
) -> Result<(), EngineError> {
    let now = context.clock().now() as f64;
    let log = append_count(
        &context.get::<ds::SixCountLog>().unwrap_or_default(),
        courses,
        now,
    );
    context.set::<ds::SixCountLog>(&log, &[])?;
    let results = class_results(
        &context.get::<ds::SixClassResults>().unwrap_or_default(),
        &log,
        &context.get::<ds::SixSchedule>().unwrap_or_default(),
        now,
        now,
    );
    context.set::<ds::SixClassResults>(&results, &[])?;
    context.set::<ds::SixCourses>(&courses.to_vec(), skipped)?;
    Ok(())
}

/// One run of "six.schedule".
pub fn run_schedule(context: &dyn SourceContext, client: &dyn SixPages) -> Result<(), EngineError> {
    // The days with a meeting it couldn't read, then the meetings, then the months: a day may look busier
    // than it is for a moment, never free, and the months never run ahead of their meetings.
    let store = |schedule: &Schedule| -> Result<(), EngineError> {
        context.set::<ds::SixScheduleUnread>(&schedule.unread, &[])?;
        context.set::<ds::SixSchedule>(&schedule.sessions, &schedule.skipped)?;
        context.set::<ds::SixScheduleMonths>(&schedule.months, &[])?;
        Ok(())
    };
    // This month's page holds today: stored before next month's page is asked for, with what was known of
    // next month until then.
    let mut early =
        |first: &Schedule, following: &str| store(&with_known_month(first, following, context));
    let schedule = read_schedule(client, context.clock().now(), Some(&mut early))?;
    store(&schedule)?;
    // A class on now gets its first look for "Tandai Hadir" at once.
    context.run_now(Box::new(|feed| feed == "six.checkIn"));
    Ok(())
}

/// This month's and next month's meetings (the next only when SIX offers it for this term), the months whose
/// own page was read ("2026-10"), and the meetings it couldn't read, by day, with their rows as noted.
#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    pub sessions: Vec<ClassSession>,
    pub months: Vec<String>,
    pub unread: Vec<UnreadSession>,
    pub skipped: Vec<SkippedRow>,
}

fn by_start(a: &ClassSession, b: &ClassSession) -> std::cmp::Ordering {
    a.start
        .total_cmp(&b.start)
        .then_with(|| a.course_code.cmp(&b.course_code))
}

/// `first` (this month's page alone), with what `context` knew of the month after it ("202611").
fn with_known_month(first: &Schedule, following: &str, context: &dyn SourceContext) -> Schedule {
    let month = format!("{}-{}", &following[..4], &following[4..]);
    if !context
        .get::<ds::SixScheduleMonths>()
        .unwrap_or_default()
        .contains(&month)
    {
        return first.clone();
    }
    let mut sessions = first.sessions.clone();
    sessions.extend(
        context
            .get::<ds::SixSchedule>()
            .unwrap_or_default()
            .into_iter()
            .filter(|one| {
                wib_month(one.start as i64) == following
                    && !first.sessions.iter().any(|s| s.id == one.id)
            }),
    );
    sessions.sort_by(by_start);
    let mut unread = first.unread.clone();
    unread.extend(
        context
            .get::<ds::SixScheduleUnread>()
            .unwrap_or_default()
            .into_iter()
            .filter(|one| {
                one.day.starts_with(&month)
                    && !first
                        .unread
                        .iter()
                        .any(|u| u.day == one.day && u.row == one.row)
            }),
    );
    unread.sort_by(|a, b| a.day.cmp(&b.day));
    let mut months = first.months.clone();
    months.push(month);
    Schedule {
        sessions,
        months,
        unread,
        skipped: first.skipped.clone(),
    }
}

type Early<'a> = &'a mut dyn FnMut(&Schedule, &str) -> Result<(), EngineError>;

pub fn read_schedule(
    pages: &dyn SixPages,
    now: i64,
    early: Option<Early<'_>>,
) -> Result<Schedule, EngineError> {
    let skipped = Skipped::new();
    // readSchedule: one async function below the feed's run.
    let who = pages.who_within(1)?;
    let base = paths::timetable(&who);
    let this_month = wib_month(now);
    // The meetings of both months as one list: a month with one meeting it can't read isn't the page changing.
    let mut list = skipped.list();
    let first = read_month(
        &pages.page(&format!("{base}?bulan={this_month}"), false)?,
        &this_month,
        &mut list,
    )?;
    let mut sessions = first.sessions;
    let mut unread = first.unread;
    let mut months = vec![first.month.clone()];
    let following = next_month(&first.month);
    if first.months.contains(&following) {
        // Only a page read whole: one with a meeting it couldn't read is judged with next month's.
        if let Some(early) = early
            && unread.is_empty()
            && skipped.is_empty()
        {
            early(
                &tidy(&sessions, &months, &unread, &skipped.rows()),
                &following,
            )?;
        }
        let second = read_month(
            &pages.page(&format!("{base}?bulan={following}"), false)?,
            &following,
            &mut list,
        )?;
        sessions.extend(second.sessions);
        unread.extend(second.unread);
        months.push(second.month);
    }
    list.done()?;
    Ok(tidy(&sessions, &months, &unread, &skipped.rows()))
}

/// Each item once by `key`: where it first came, as it last came (a JavaScript Map's way).
fn once<T: Clone>(items: &[T], key: impl Fn(&T) -> String) -> Vec<T> {
    let mut keys: Vec<String> = Vec::new();
    let mut out: Vec<T> = Vec::new();
    for item in items {
        let k = key(item);
        match keys.iter().position(|known| *known == k) {
            Some(at) => out[at] = item.clone(),
            None => {
                keys.push(k);
                out.push(item.clone());
            }
        }
    }
    out
}

/// The grid shows the edges of the months around it, so a meeting can appear on both pages, read or not.
fn tidy(
    sessions: &[ClassSession],
    months: &[String],
    unread: &[UnreadSession],
    skipped: &[SkippedRow],
) -> Schedule {
    let mut sessions = once(sessions, |s| s.id.clone());
    sessions.sort_by(by_start);
    let mut unread = once(unread, |u| format!("{}|{}", u.day, u.row));
    unread.sort_by(|a, b| a.day.cmp(&b.day));
    Schedule {
        sessions,
        months: months
            .iter()
            .map(|m| format!("{}-{}", &m[..4.min(m.len())], &m[4.min(m.len())..]))
            .collect(),
        unread,
        skipped: once(skipped, |r| format!("{}|{}", r.row, r.why)),
    }
}
