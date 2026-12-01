//! SIX's "Tandai Hadir" alerts (`alerts/check-in.ts`): the moment the button shows in a class's popup on
//! SIX, one urgent alert that opens SIX there; and 15 minutes before the class ends, another if the button
//! still shows. On the phone only, a reminder at the start of every class SIX counts ([`six_class_start`]):
//! with the app closed nothing reads SIX for the button.

use super::shared::attendance::{CountedIn, counted_in};
use super::shared::schedule::{hand_in_meetings, task_windows};
use super::shared::time::{MINUTE, WIB, clock_time, fields};
use super::{AlertDraft, Context, PlannedAlert, text};
use edunex_core::attendance::is_exam_activity;
use edunex_core::models::{
    AlertCheckIn, AlertKind, ClassSession, Route, SixCheckInState, SixStudent, SourceId,
};
use std::collections::HashMap;

const CLOSING_LEAD: f64 = 15.0 * MINUTE;
/// The popup is read until this long after the class ends (`CHECK_IN_LATE`).
const CHECK_IN_LATE: f64 = 10.0 * MINUTE;

/// SIX's month timetable page, where the Student checks a meeting (`sixTimetableUrl(who, at)`).
pub fn six_timetable_url(who: &SixStudent, at: f64) -> String {
    let (y, m, ..) = fields(at + WIB);
    format!(
        "https://six.itb.ac.id/app/mahasiswa:{}+{}/kelas/jadwal/mahasiswa/{}?bulan={y:04}{m:02}",
        who.nim, who.term, who.student_id
    )
}

pub fn six_check_in(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let Some(who) = ctx.data.six_student() else {
        return Vec::new();
    };
    let sessions: HashMap<&str, &ClassSession> = ctx
        .data
        .schedule()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect();
    let mut planned = Vec::new();
    for (id, check) in ctx.data.check_in().into_iter().flat_map(|c| c.iter()) {
        let Some(session) = sessions.get(id.as_str()) else {
            continue;
        };
        if check.state != SixCheckInState::Open {
            continue;
        }
        let make = |alert_id: String, kind: AlertKind, title: &str| AlertDraft {
            id: alert_id,
            kind,
            source: SourceId::Six,
            title: text(title, vec![("course", (&session.course_code).into())]),
            body: Some(text(
                "alert.checkIn.body",
                vec![("time", clock_time(ctx.zone, session.end).into())],
            )),
            target: Route::Home {},
            check_in: Some(AlertCheckIn {
                meeting_id: id.clone(),
                url: six_timetable_url(who, session.start),
            }),
            urgent: Some(true),
        };
        planned.push(PlannedAlert {
            draft: make(
                format!("six.checkIn:{id}"),
                AlertKind::PresenceOpen,
                "alert.checkIn",
            ),
            at: check.since,
            until: session.end + CHECK_IN_LATE,
        });
        let closing = session.end - CLOSING_LEAD;
        // Shown under 15 minutes before the end: the first alert, which says when it ends, is the reminder.
        if check.since >= closing {
            continue;
        }
        planned.push(PlannedAlert {
            draft: make(
                format!("six.checkInClosing:{id}"),
                AlertKind::PresenceClosing,
                "alert.checkInClosing",
            ),
            at: closing,
            until: session.end,
        });
    }
    planned
}

/// The phone's reminder the minute a class SIX counts starts: none once SIX showed the button.
pub fn six_class_start(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let Some(who) = ctx.data.six_student() else {
        return Vec::new();
    };
    let schedule = ctx.data.schedule().map_or(&[][..], Vec::as_slice);
    let courses = ctx.data.six_courses().map_or(&[][..], Vec::as_slice);
    let presence = ctx.data.presence();
    let tasks = ctx.data.tasks().map_or(&[][..], Vec::as_slice);
    // As the class-soon alert: not an exam, nor SIX's meeting that stands for handing in a Task.
    let hand_in = hand_in_meetings(&task_windows(presence, schedule, tasks));
    let counts_in_six = |code: &str| {
        let six = courses
            .iter()
            .find(|c| c.code == code)
            .and_then(|c| c.attendance.as_ref());
        let sessions = presence
            .and_then(|p| p.get(code))
            .map_or(&[][..], Vec::as_slice);
        matches!(
            counted_in(six, sessions, ctx.now),
            CountedIn::Six | CountedIn::Both
        )
    };
    schedule
        .iter()
        .filter(|s| {
            s.no_meeting.is_none() && !is_exam_activity(&s.activity) && !hand_in.contains(&s.id)
        })
        .filter(|s| {
            let waiting = ctx
                .data
                .check_in()
                .and_then(|c| c.get(&s.id))
                .is_none_or(|c| c.state == SixCheckInState::Waiting);
            waiting && counts_in_six(&s.course_code)
        })
        .map(|s| PlannedAlert {
            draft: AlertDraft {
                id: format!(
                    "six.classStart:{}:{}",
                    s.id,
                    edunex_core::json::number_to_string(s.start)
                ),
                kind: AlertKind::PresenceOpen,
                source: SourceId::Six,
                title: text(
                    "mobile.alert.classStarted",
                    vec![("course", (&s.course_code).into())],
                ),
                body: Some(text(
                    "mobile.alert.classStarted.body",
                    vec![("time", clock_time(ctx.zone, s.end).into())],
                )),
                target: Route::Home {},
                check_in: Some(AlertCheckIn {
                    meeting_id: s.id.clone(),
                    url: six_timetable_url(who, s.start),
                }),
                urgent: Some(true),
            },
            at: s.start,
            until: s.end,
        })
        .collect()
}
