//! Attendance alerts (`alerts/attendance.ts`, #85), from SIX's exact counts: SIX didn't count a class (a few
//! hours after it ends, the same day, judged from the saved count log as Presensi judges it), and a course
//! moved into no absences left or out of reach, against its own target.

use super::data::parse;
use super::shared::attendance::{
    AttendanceState, HealthInput, attendance_health, lecture_period, percent, target_for,
};
use super::shared::time::wib_day;
use super::{AlertDraft, Change, Context, PlannedAlert, text};
use edunex_core::attendance::{ClassResults, CountLog, is_exam_activity, judge_class, result_gate};
use edunex_core::json::number_to_string;
use edunex_core::models::{AlertKind, Route, SixClassResultResult, SixCourse, SourceId};

pub fn six_not_counting(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let courses = ctx.data.six_courses().map_or(&[][..], Vec::as_slice);
    let schedule = ctx.data.schedule().map_or(&[][..], Vec::as_slice);
    let empty_log = Default::default();
    let empty_results = Default::default();
    let log = ctx.data.count_log().unwrap_or(&empty_log);
    let results = ctx.data.class_results().unwrap_or(&empty_results);
    // Only a count read after the class says anything: SIX offline or signed out isn't SIX not counting.
    let Some(read) = ctx.data.fetched_at("six.courses") else {
        return Vec::new();
    };
    let today = wib_day(ctx.now);
    // Core's judge reads them by key: the order they were written in doesn't matter here.
    let log: CountLog = log.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    let results: ClassResults = results
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let sessions: Vec<_> = schedule.iter().collect();
    let mut planned = Vec::new();
    for session in schedule {
        if is_exam_activity(&session.activity) || wib_day(session.start) != today {
            continue;
        }
        let Some(count) = courses
            .iter()
            .find(|c| c.code == session.course_code)
            .and_then(|c| c.attendance.as_ref())
        else {
            continue;
        };
        let Some((judged, _)) = judge_class(session, &sessions, &log, &results, read) else {
            continue;
        };
        if judged == SixClassResultResult::Counted {
            continue;
        }
        let (at, until) = result_gate(session);
        planned.push(PlannedAlert {
            draft: AlertDraft {
                id: format!("six.notCounted:{}", session.id),
                kind: AlertKind::AttendanceRisk,
                source: SourceId::Six,
                title: text(
                    if judged == SixClassResultResult::Absent {
                        "alert.six.absent"
                    } else {
                        "alert.six.missing"
                    },
                    vec![("course", (&session.course_code).into())],
                ),
                body: Some(text(
                    "alert.six.body",
                    vec![
                        ("attended", count.attended.into()),
                        ("held", count.held.into()),
                    ],
                )),
                target: Route::Presence {},
                check_in: None,
                urgent: None,
            },
            at,
            until,
        });
    }
    planned
}

pub fn attendance_budget(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "six.courses" {
        return Vec::new();
    }
    let (Some(previous), Some(next)) = (
        change.previous.and_then(parse::<Vec<SixCourse>>),
        parse::<Vec<SixCourse>>(change.next),
    ) else {
        return Vec::new();
    };
    let schedule = ctx.data.schedule().map_or(&[][..], Vec::as_slice);
    let term = ctx.data.six_student().map(|s| s.term.as_str());
    let period = lecture_period(ctx.data.calendar(), term, ctx.now);
    let health = |course: Option<&SixCourse>, code: &str| {
        attendance_health(HealthInput {
            code,
            six: course.and_then(|c| c.attendance.as_ref()),
            presence: ctx
                .data
                .presence()
                .and_then(|p| p.get(code))
                .map_or(&[][..], Vec::as_slice),
            schedule,
            period: period.as_ref(),
            target: target_for(ctx.settings, code),
            now: ctx.now,
        })
    };
    let mut drafts = Vec::new();
    for course in &next {
        let now = health(Some(course), &course.code);
        let before = health(
            previous.iter().find(|c| c.code == course.code),
            &course.code,
        );
        if !matches!(now.state, AttendanceState::None | AttendanceState::Out)
            || now.state == before.state
        {
            continue;
        }
        let none = now.state == AttendanceState::None;
        // The best case rounded down, as every screen says it: 79.6 % never reads as 80 %.
        let counts = || {
            vec![
                ("course", (&course.code).into()),
                ("attended", now.attended.unwrap_or(0.0).into()),
                ("held", now.held.unwrap_or(0.0).into()),
                ("target", now.target.into()),
                ("best", percent(now.best.unwrap_or(0.0)).into()),
            ]
        };
        let n = |v: Option<f64>| v.map_or("null".to_string(), number_to_string);
        drafts.push(AlertDraft {
            id: format!(
                "attendance.{}:{}:{}/{}",
                now.state.word(),
                course.code,
                n(now.attended),
                n(now.held)
            ),
            kind: AlertKind::AttendanceRisk,
            source: SourceId::Six,
            title: text(
                if none {
                    "alert.attendance.none"
                } else {
                    "alert.attendance.out"
                },
                counts(),
            ),
            body: Some(text(
                if none {
                    "alert.attendance.none.body"
                } else {
                    "alert.attendance.out.body"
                },
                counts(),
            )),
            target: Route::Presence {},
            check_in: None,
            urgent: None,
        });
    }
    drafts
}
