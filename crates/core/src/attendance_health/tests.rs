//! Ported from test/engine/attendance-logic.test.ts (the parts before "after a class", which
//! `crate::attendance` holds).

use super::*;
use crate::models::{AcademicCalendar, CalendarEvent, ClassSession, PresenceSession};
use serde_json::json;
use std::cell::Cell;

const H: f64 = 3_600_000.0;
const D: f64 = 24.0 * H;

/// "2026-10-08T12:00:00" in WIB.
fn wib(iso: &str) -> f64 {
    let n = |r: std::ops::Range<usize>| js::number(&iso[r]);
    js::date_utc(
        n(0..4),
        n(5..7) - 1.0,
        n(8..10),
        n(11..13),
        n(14..16),
        n(17..19),
    ) - WIB
}

fn event(kind: &str, first: &str, last: &str) -> CalendarEvent {
    serde_json::from_value(json!({
        "id": format!("{kind}-{first}"), "title": kind, "kind": kind, "term": "2026-1",
        "start": wib(&format!("{first}T00:00:00")), "end": wib(&format!("{last}T00:00:00")) + D,
        "allDay": true, "firstDay": first, "lastDay": last,
    }))
    .unwrap()
}

/// ITB's real 2026-1 dates: UTS 12–16 Oct, last lecture day 4 Dec, UAS 7–22 Dec, Christmas.
fn calendar() -> AcademicCalendar {
    AcademicCalendar {
        checked_at: 0.0,
        events: vec![
            event("lecture-start", "2026-08-24", "2026-08-24"),
            event("uts", "2026-10-12", "2026-10-16"),
            event("lecture-end", "2026-12-04", "2026-12-04"),
            event("uas", "2026-12-07", "2026-12-22"),
            event("holiday", "2026-12-24", "2026-12-26"),
        ],
    }
}

thread_local! { static IDS: Cell<u32> = const { Cell::new(0) }; }

fn session(code: &str, start_iso: &str, hours: f64, activity: &str) -> ClassSession {
    let id = IDS.with(|i| {
        i.set(i.get() + 1);
        i.get()
    });
    let start = wib(start_iso);
    ClassSession {
        id: format!("m{id}"),
        course_code: code.into(),
        course_name: code.into(),
        start,
        end: start + hours * H,
        activity: activity.into(),
        room: Some("9134".into()),
        no_meeting: None,
    }
}

fn weekly(code: &str, first: &str, weeks: usize) -> Vec<ClassSession> {
    (0..weeks)
        .map(|i| {
            let mut s = session(code, first, 2.0, "Kuliah");
            s.start += i as f64 * 7.0 * D;
            s.end += i as f64 * 7.0 * D;
            s
        })
        .collect()
}

fn presence(
    id: f64,
    start_iso: &str,
    minutes: f64,
    counts_by: serde_json::Value,
) -> PresenceSession {
    let start = wib(start_iso);
    serde_json::from_value(json!({
        "id": id, "courseId": 95001, "classId": 86778, "start": start, "end": start + minutes * 60_000.0,
        "opensAt": start, "closesAt": start + minutes * 60_000.0, "topic": null, "note": null,
        "countsBy": counts_by, "url": null, "recorded": null,
    }))
    .unwrap()
}

fn six(attended: f64, held: f64) -> SixCourseAttendance {
    SixCourseAttendance { attended, held }
}

fn health_of(
    code: &str,
    six: Option<&SixCourseAttendance>,
    schedule: &[ClassSession],
    period: Option<&LecturePeriod>,
    target: f64,
    now: f64,
) -> AttendanceHealth {
    attendance_health(AttendanceInput {
        code,
        six,
        six_connected: true,
        presence: &[],
        schedule,
        period,
        target,
        now,
    })
}

#[test]
fn where_attendance_counts() {
    let now = wib("2026-10-08T12:00:00");
    let windows: Vec<PresenceSession> = (0..7)
        .map(|i| {
            let mut p = presence(i as f64, "2026-08-27T08:00:00", 90.0, json!([]));
            p.opens_at += i as f64 * 7.0 * D;
            p.closes_at += i as f64 * 7.0 * D;
            p
        })
        .collect();
    assert_eq!(
        counted_in(Some(&six(6.0, 7.0)), &windows, now, true),
        CountedIn::Both
    );
    assert_eq!(counted_in(None, &windows, now, true), CountedIn::Edunex);
    assert_eq!(
        counted_in(Some(&six(0.0, 0.0)), &windows, now, true),
        CountedIn::Edunex
    );
    assert_eq!(
        counted_in(Some(&six(3.0, 4.0)), &[], now, true),
        CountedIn::Six
    );
    assert_eq!(counted_in(None, &[], now, true), CountedIn::Unknown);
    assert_eq!(counted_in(None, &windows, now, false), CountedIn::NoSix);
    assert_eq!(counted_in(None, &[], now, false), CountedIn::Unknown);
}

#[test]
fn reads_the_last_lecture_day_and_the_days_without_lectures() {
    let period = lecture_period(
        Some(&calendar()),
        Some("2026-1"),
        wib("2026-10-08T12:00:00"),
    )
    .unwrap();
    assert_eq!(period.last_day, "2026-12-04");
    let mut october: Vec<&String> = period
        .off_days
        .iter()
        .filter(|d| d.starts_with("2026-10"))
        .collect();
    october.sort();
    assert_eq!(
        october,
        [
            "2026-10-12",
            "2026-10-13",
            "2026-10-14",
            "2026-10-15",
            "2026-10-16"
        ]
    );
    assert_eq!(
        lecture_period(Some(&calendar()), None, wib("2026-10-08T12:00:00"))
            .unwrap()
            .last_day,
        "2026-12-04"
    );
    assert!(lecture_period(None, Some("2026-1"), 0.0).is_none());
}

#[test]
fn a_lecture_six_lists_in_the_uts_week_is_uncertain_and_not_counted() {
    let period = lecture_period(Some(&calendar()), Some("2026-1"), 0.0).unwrap();
    let schedule = weekly("PL3002", "2026-08-27T08:00:00", 10);
    let left = meetings_left(
        "PL3002",
        &schedule,
        Some(&period),
        wib("2026-10-08T12:00:00"),
        &[],
    );
    assert_eq!(left.count, 7);
    let seen: Vec<(String, bool, bool)> = left
        .upcoming
        .iter()
        .map(|m| (wib_day(m.start), m.estimated, m.uncertain))
        .collect();
    let want = [
        ("2026-10-15", false, true),
        ("2026-10-22", false, false),
        ("2026-10-29", false, false),
        ("2026-11-05", true, false),
        ("2026-11-12", true, false),
        ("2026-11-19", true, false),
        ("2026-11-26", true, false),
        ("2026-12-03", true, false),
    ];
    assert_eq!(
        seen,
        want.iter()
            .map(|(d, e, u)| (d.to_string(), *e, *u))
            .collect::<Vec<_>>()
    );
    assert_eq!(wib_day(left.next.as_ref().unwrap().start), "2026-10-15");
}

#[test]
fn a_meeting_in_an_exam_week_with_a_hand_in_that_day_is_not_uncertain() {
    let period = lecture_period(Some(&calendar()), Some("2026-1"), 0.0).unwrap();
    let schedule = vec![
        session("II4091", "2026-10-16T15:00:00", 8.0, "Kuliah"),
        session("II4091", "2026-10-30T15:00:00", 8.0, "Kuliah"),
    ];
    let hand_in = presence(
        1.0,
        "2026-10-16T15:00:00",
        539.0,
        json!([{ "kind": "assignment", "id": "117003" }]),
    );
    let now = wib("2026-10-08T12:00:00");
    assert!(meetings_left("II4091", &schedule, Some(&period), now, &[]).upcoming[0].uncertain);
    let with = meetings_left("II4091", &schedule, Some(&period), now, &[hand_in]);
    assert!(!with.upcoming[0].uncertain);
    assert_eq!(
        with.count,
        meetings_left("II4091", &schedule, Some(&period), now, &[]).count + 1
    );
}

#[test]
fn follows_the_new_slot_after_a_mid_semester_change() {
    let before = [
        weekly("II3120", "2026-08-25T10:00:00", 6),
        weekly("II3120", "2026-08-27T10:00:00", 6),
    ]
    .concat();
    let after = weekly("II3120", "2026-10-07T13:00:00", 4);
    let all = [before, after].concat();
    let refs: Vec<&ClassSession> = all.iter().collect();
    assert_eq!(
        usual_slots(&refs),
        vec![Slot {
            weekday: 3,
            start: 13.0 * 60.0,
            length: 2.0 * H
        }]
    );
    let period = lecture_period(Some(&calendar()), Some("2026-1"), 0.0).unwrap();
    let left = meetings_left(
        "II3120",
        &all,
        Some(&period),
        wib("2026-10-08T12:00:00"),
        &[],
    );
    assert_eq!(left.count, 7);
    assert_eq!(left.upcoming.len(), 8);
}

#[test]
fn without_the_calendar_only_six_sessions_count() {
    let left = meetings_left(
        "PL3002",
        &weekly("PL3002", "2026-08-27T08:00:00", 10),
        None,
        wib("2026-10-08T12:00:00"),
        &[],
    );
    assert_eq!((left.count, left.estimated), (3, false));
}

/// `remaining` meetings left on SIX's timetable, one a day (no calendar).
fn budget_health(attended: f64, held: f64, remaining: usize, target: f64) -> AttendanceHealth {
    let now = wib("2026-10-08T12:00:00");
    let schedule: Vec<ClassSession> = (0..remaining)
        .map(|i| {
            let mut s = session("X", "2026-10-09T08:00:00", 2.0, "Kuliah");
            s.start += i as f64 * D;
            s.end += i as f64 * D;
            s
        })
        .collect();
    let counted = (held > 0.0).then(|| six(attended, held));
    health_of("X", counted.as_ref(), &schedule, None, target, now)
}

#[test]
fn the_absence_budget() {
    let h = budget_health(4.0, 6.0, 7, 80.0);
    assert_eq!(
        (h.state, h.absences_left, h.to_recover),
        (AttendanceState::None, Some(0.0), Some(4.0))
    );
    assert_eq!((h.best.unwrap() * 100.0).round(), 85.0);
    let out = budget_health(2.0, 6.0, 8, 80.0);
    assert_eq!(out.state, AttendanceState::Out);
    assert!(out.absences_left.unwrap() < 0.0);
    assert_eq!(out.to_recover, None);
    assert_eq!(
        budget_health(7.0, 7.0, 7, 80.0).state,
        AttendanceState::Safe
    );
    assert_eq!(budget_health(7.0, 7.0, 7, 80.0).absences_left, Some(2.0));
    assert_eq!(
        budget_health(6.0, 7.0, 7, 80.0).state,
        AttendanceState::Risk
    );
    assert_eq!(
        budget_health(6.0, 7.0, 7, 75.0).state,
        AttendanceState::Safe
    );
    assert_eq!(
        budget_health(6.0, 7.0, 7, 100.0).state,
        AttendanceState::Out
    );
    let unknown = budget_health(0.0, 0.0, 0, 80.0);
    assert_eq!(
        (unknown.state, unknown.absences_left, unknown.best),
        (AttendanceState::Unknown, None, None)
    );
}

#[test]
fn a_uts_week_lecture_is_no_absence_to_spare_nor_takes_the_target_away() {
    let now = wib("2026-10-08T12:00:00");
    let period = lecture_period(Some(&calendar()), Some("2026-1"), now).unwrap();
    let schedule = weekly("PL3002", "2026-08-27T08:00:00", 10);
    let h = health_of(
        "PL3002",
        Some(&six(6.0, 7.0)),
        &schedule,
        Some(&period),
        80.0,
        now,
    );
    assert_eq!(
        (h.state, h.absences_left, h.needs_uncertain),
        (AttendanceState::Risk, Some(1.0), false)
    );
    let h = health_of(
        "PL3002",
        Some(&six(4.0, 7.0)),
        &schedule,
        Some(&period),
        80.0,
        now,
    );
    assert_eq!(
        (h.state, h.absences_left, h.needs_uncertain),
        (AttendanceState::None, Some(0.0), true)
    );
    assert_eq!(percent(h.best.unwrap(), 1.0), 80.0);
    let without: Vec<ClassSession> = schedule
        .into_iter()
        .filter(|s| wib_day(s.start) != "2026-10-15")
        .collect();
    let h = health_of(
        "PL3002",
        Some(&six(4.0, 7.0)),
        &without,
        Some(&period),
        80.0,
        now,
    );
    assert_eq!((h.state, h.needs_uncertain), (AttendanceState::Out, false));
    assert_eq!(percent(h.best.unwrap(), 1.0), 78.0);
}

#[test]
fn once_lectures_are_over_the_verdict_is_final() {
    let schedule = weekly("PL3002", "2026-08-27T08:00:00", 15);
    let pl = |a: f64, h: f64, now: &str| {
        let period = lecture_period(Some(&calendar()), Some("2026-1"), wib(now));
        health_of(
            "PL3002",
            Some(&six(a, h)),
            &schedule,
            period.as_ref(),
            80.0,
            wib(now),
        )
    };
    for (a, h) in [(4.0, 4.0), (12.0, 15.0), (15.0, 15.0)] {
        let health = pl(a, h, "2026-12-03T12:00:00");
        assert_eq!(
            (health.state, health.absences_left),
            (AttendanceState::Met, Some(0.0))
        );
    }
    assert_ne!(
        pl(4.0, 4.0, "2026-12-03T07:00:00").state,
        AttendanceState::Met
    );
    let missed = pl(11.0, 15.0, "2026-12-03T12:00:00");
    assert_eq!(missed.state, AttendanceState::Missed);
    assert_eq!(percent(missed.best.unwrap(), 1.0), 73.0);
}

#[test]
fn absences_as_a_budget() {
    let b = |a, h, r, t| absence_budget(&budget_health(a, h, r, t));
    let budget = |allowed, left, used, over| {
        Some(AbsenceBudget {
            allowed,
            left,
            used,
            over,
        })
    };
    assert_eq!(b(6.0, 7.0, 8, 80.0), budget(3.0, 2.0, 1.0, 0.0));
    assert_eq!(b(7.0, 7.0, 7, 80.0), budget(2.0, 2.0, 0.0, 0.0));
    assert_eq!(b(4.0, 6.0, 7, 80.0), budget(2.0, 0.0, 2.0, 0.0));
    assert_eq!(b(2.0, 6.0, 8, 80.0), budget(2.0, 0.0, 2.0, 2.0));
    assert_eq!(b(7.0, 7.0, 7, 100.0), budget(0.0, 0.0, 0.0, 0.0));
    assert_eq!(b(6.0, 7.0, 7, 100.0), budget(0.0, 0.0, 0.0, 1.0));
    assert_eq!(b(0.0, 0.0, 7, 80.0), None);
    assert_eq!(estimated_budget(&budget_health(0.0, 0.0, 0, 80.0)), None);
    assert_eq!(
        estimated_budget(&budget_health(0.0, 0.0, 14, 80.0)),
        Some(2.0)
    );
    assert_eq!(
        estimated_budget(&budget_health(0.0, 0.0, 15, 80.0)),
        Some(3.0)
    );
    assert_eq!(
        estimated_budget(&budget_health(0.0, 0.0, 15, 100.0)),
        Some(0.0)
    );
}

#[test]
fn presensi_groups_and_their_order() {
    let now = wib("2026-10-08T07:00:00");
    let make = |code: &str, counted: Option<SixCourseAttendance>, first: &str| {
        health_of(
            code,
            counted.as_ref(),
            &weekly(code, first, 8),
            None,
            80.0,
            now,
        )
    };
    assert_eq!(
        presence_group(
            &make("A", Some(six(2.0, 6.0)), "2026-10-08T16:00:00"),
            false
        ),
        PresenceGroup::Out
    );
    assert_eq!(
        presence_group(
            &make("B", Some(six(4.0, 6.0)), "2026-10-08T11:00:00"),
            false
        ),
        PresenceGroup::None
    );
    assert_eq!(
        presence_group(
            &make("C", Some(six(6.0, 7.0)), "2026-10-08T08:00:00"),
            false
        ),
        PresenceGroup::Spare
    );
    assert_eq!(
        presence_group(&make("E", None, "2026-10-08T08:00:00"), false),
        PresenceGroup::Unknown
    );
    assert_eq!(
        presence_group(&make("G", None, "2026-10-08T08:00:00"), true),
        PresenceGroup::Courses
    );
    let codes = |v: Vec<AttendanceHealth>| v.into_iter().map(|h| h.code).collect::<Vec<_>>();
    let outs = [
        make("A", Some(six(3.0, 7.0)), "2026-10-08T16:00:00"),
        make("B", Some(six(2.0, 7.0)), "2026-10-08T16:00:00"),
    ];
    assert_eq!(
        codes(sort_group(PresenceGroup::Out, &outs, |h| h, |_| None)),
        ["B", "A"]
    );
    let nones = [
        make("A", Some(six(4.0, 6.0)), "2026-10-09T08:00:00"),
        make("B", Some(six(4.0, 6.0)), "2026-10-08T11:00:00"),
    ];
    assert_eq!(
        codes(sort_group(PresenceGroup::None, &nones, |h| h, |_| None)),
        ["B", "A"]
    );
    let spare = [
        make("A", Some(six(7.0, 7.0)), "2026-10-08T08:00:00"),
        make("B", Some(six(6.0, 7.0)), "2026-10-09T08:00:00"),
        make("C", Some(six(6.0, 7.0)), "2026-10-08T15:00:00"),
    ];
    assert_eq!(
        codes(sort_group(PresenceGroup::Spare, &spare, |h| h, |_| None)),
        ["C", "B", "A"]
    );
}

#[test]
fn two_classes_at_once() {
    let now = wib("2026-10-08T07:00:00");
    let course = |code: &str, attended: Option<f64>, held: f64| {
        let counted = attended.map(|a| six(a, held));
        health_of(
            code,
            counted.as_ref(),
            &weekly(code, "2026-10-08T16:00:00", 8),
            None,
            80.0,
            now,
        )
    };
    let pick = |p: Option<&str>, why: Option<ClashWhy>| ClashPick {
        pick: p.map(String::from),
        why,
    };
    let none = course("PL3032", Some(4.0), 7.0);
    let spare = course("PL3002", Some(6.0), 7.0);
    let out = course("KU5014", Some(2.0), 7.0);
    assert_eq!(
        clash_pick(&none, &out),
        pick(Some("PL3032"), Some(ClashWhy::NoneOut))
    );
    assert_eq!(
        clash_pick(&out, &spare),
        pick(Some("PL3002"), Some(ClashWhy::SpareOut))
    );
    let one = course("DK4073", Some(6.0), 8.0);
    assert_eq!(
        clash_pick(&one, &spare),
        pick(Some("DK4073"), Some(ClashWhy::Fewer))
    );
    assert_eq!(
        clash_pick(&spare, &none),
        pick(Some("PL3032"), Some(ClashWhy::None))
    );
    assert_eq!(
        clash_pick(&none, &course("X", Some(4.0), 7.0)),
        pick(None, Some(ClashWhy::BothNone))
    );
    assert_eq!(
        clash_pick(&spare, &course("Y", Some(6.0), 7.0)),
        pick(None, Some(ClashWhy::Even))
    );
    assert_eq!(
        clash_pick(&course("A", Some(2.0), 7.0), &course("B", Some(1.0), 7.0)),
        pick(None, None)
    );
    assert_eq!(
        clash_pick(&spare, &course("B", None, 7.0)),
        pick(None, None)
    );
}

fn day_schedule() -> Vec<ClassSession> {
    let mut all = [
        weekly("PL3002", "2026-08-27T08:00:00", 15),
        weekly("DK4073", "2026-08-27T11:00:00", 15),
        weekly("KU5014", "2026-08-27T16:00:00", 15),
    ]
    .concat();
    for s in all.iter_mut() {
        if s.start >= wib("2026-10-12T00:00:00")
            && s.start < wib("2026-10-17T00:00:00")
            && s.course_code == "KU5014"
        {
            s.activity = "UTS".into();
        }
    }
    all
}

#[test]
fn the_next_class_day() {
    let schedule = day_schedule();
    let period = lecture_period(Some(&calendar()), Some("2026-1"), 0.0).unwrap();
    let health = |code: &str, attended: Option<f64>, now: f64| {
        let counted = attended.map(|a| six(a, 7.0));
        health_of(code, counted.as_ref(), &schedule, Some(&period), 80.0, now)
    };
    let courses = |now: f64| {
        vec![
            health("PL3002", Some(6.0), now),
            health("DK4073", Some(4.0), now),
            health("KU5014", Some(2.0), now),
        ]
    };
    let answer = |now: f64, unread: &[UnreadSession]| {
        day_answer(&courses(now), &schedule, Some(&period), now, unread)
    };
    let now = wib("2026-10-08T08:07:00");
    assert_eq!(
        answer(now, &[]),
        Some(DayAnswer::Day {
            day: Day::Today,
            count: 3,
            spare: Some(Spare {
                codes: vec!["PL3002".into()],
                of: 3,
                courses: 3
            }),
            unread: 0
        })
    );
    assert!(matches!(
        answer(wib("2026-10-07T22:00:00"), &[]),
        Some(DayAnswer::Day {
            day: Day::Tomorrow,
            count: 3,
            ..
        })
    ));
    assert_eq!(
        answer(wib("2026-10-09T09:00:00"), &[]),
        Some(DayAnswer::Next {
            at: wib("2026-10-22T08:00:00"),
            unread: 0
        })
    );
    assert!(matches!(
        answer(wib("2026-10-15T07:00:00"), &[]),
        Some(DayAnswer::Day {
            day: Day::Today,
            count: 2,
            ..
        })
    ));
    assert_eq!(
        answer(wib("2026-12-07T09:00:00"), &[]),
        Some(DayAnswer::Ended {
            last_day: "2026-12-04".into()
        })
    );
    let unread = |day: &str| UnreadSession {
        day: day.into(),
        row: "10.00-12.00 PL3032".into(),
        code: Some("PL3032".into()),
    };
    assert_eq!(
        answer(now, &[unread("2026-10-08")]),
        Some(DayAnswer::Day {
            day: Day::Today,
            count: 4,
            spare: Some(Spare {
                codes: vec!["PL3002".into()],
                of: 3,
                courses: 4
            }),
            unread: 1
        })
    );
    let friday = wib("2026-10-09T09:00:00");
    assert_eq!(
        answer(friday, &[unread("2026-10-19")]),
        Some(DayAnswer::Next {
            at: wib("2026-10-19T12:00:00"),
            unread: 1
        })
    );
    assert_eq!(
        answer(friday, &[unread("2026-10-22")]),
        Some(DayAnswer::Next {
            at: wib("2026-10-22T08:00:00"),
            unread: 1
        })
    );
    assert_eq!(
        answer(friday, &[unread("2026-10-29")]),
        Some(DayAnswer::Next {
            at: wib("2026-10-22T08:00:00"),
            unread: 0
        })
    );
}

#[test]
fn what_counts_in_an_edunex_window() {
    let p = presence(1.0, "2026-10-15T08:00:00", 90.0, json!([]));
    let a = presence_action(&p, &[]);
    assert_eq!(
        (a.activity, a.url.as_str()),
        (
            PresenceActivity::Course,
            "https://edunex.itb.ac.id/courses/95001"
        )
    );
    let module = presence(
        3.0,
        "2026-10-15T08:00:00",
        90.0,
        json!([{ "kind": "module", "id": "473251" }]),
    );
    assert_eq!(
        presence_action(&module, &[]).url,
        "https://edunex.itb.ac.id/courses/95001/preview/473251"
    );
    let kind = |k: &str| {
        presence_action(
            &presence(
                4.0,
                "2026-10-15T08:00:00",
                90.0,
                json!([{ "kind": k, "id": "1" }]),
            ),
            &[],
        )
        .activity
    };
    use PresenceActivity::*;
    assert_eq!(
        [
            "thread",
            "exam",
            "vicon",
            "crs_join",
            "crs_chat",
            "crs_vote",
            "course",
            "something_new"
        ]
        .map(kind),
        [Thread, Exam, Vicon, Crs, Crs, Crs, Course, Other]
    );
    assert_eq!(percent(79.6, 100.0), 79.0);
    assert_eq!(percent(1.0, 0.0), 0.0);
    let own = BTreeMap::from([("DK4073".to_string(), 75)]);
    assert_eq!(target_for(80.0, &own, "DK4073"), 75.0);
    assert_eq!(target_for(80.0, &own, "constructor"), 80.0);
}
