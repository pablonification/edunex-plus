//! From test/engine/schedule-logic.test.ts.

use super::*;
use crate::tasks::tests::a_task;
use std::cell::Cell;

fn wib(iso: &str) -> f64 {
    let n = |r: std::ops::Range<usize>| crate::js::number(&iso[r]);
    crate::js::date_utc(
        n(0..4),
        n(5..7) - 1.0,
        n(8..10),
        n(11..13),
        n(14..16),
        n(17..19),
    ) - WIB
}

thread_local! {
    static NEXT: Cell<u32> = const { Cell::new(1) };
}

fn session(code: &str, start_iso: &str, minutes: f64) -> ClassSession {
    let start = wib(start_iso);
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    ClassSession {
        id: id.to_string(),
        course_code: code.into(),
        course_name: code.into(),
        start,
        end: start + minutes * MINUTE,
        activity: "Kuliah".into(),
        room: Some("9134".into()),
        no_meeting: None,
    }
}

fn with(mut s: ClassSession, f: impl FnOnce(&mut ClassSession)) -> ClassSession {
    f(&mut s);
    s
}

fn room(s: ClassSession, room: Option<&str>) -> ClassSession {
    with(s, |s| s.room = room.map(String::from))
}

fn weekly(
    code: &str,
    first_iso: &str,
    weeks: usize,
    minutes: f64,
    r: Option<&str>,
) -> Vec<ClassSession> {
    (0..weeks)
        .map(|i| {
            let s = room(session(code, first_iso, minutes), r);
            with(s, |s| {
                s.start += i as f64 * 7.0 * DAY;
                s.end += i as f64 * 7.0 * DAY;
            })
        })
        .collect()
}

fn event(kind: CalendarKind, title: &str, first: &str, last: &str) -> CalendarEvent {
    CalendarEvent {
        id: format!("{kind:?}-{first}"),
        title: title.into(),
        kind,
        term: Some("2026-1".into()),
        start: wib(&format!("{first}T00:00:00")),
        end: wib(&format!("{last}T00:00:00")) + DAY,
        all_day: true,
        first_day: first.into(),
        last_day: last.into(),
    }
}

fn days(list: &[&str]) -> Vec<String> {
    list.iter().map(|d| d.to_string()).collect()
}

#[test]
fn a_week_runs_monday_to_sunday_in_wib_across_a_month_boundary() {
    assert_eq!(
        week_days(wib("2026-10-08T08:12:00"), 0),
        days(&[
            "2026-10-05",
            "2026-10-06",
            "2026-10-07",
            "2026-10-08",
            "2026-10-09",
            "2026-10-10",
            "2026-10-11"
        ])
    );
    assert_eq!(week_days(wib("2026-10-11T23:30:00"), 0)[0], "2026-10-05");
    assert_eq!(week_days(wib("2026-10-08T08:00:00"), 4)[0], "2026-11-02");
    assert_eq!(week_days(wib("2026-10-29T08:00:00"), 0)[6], "2026-11-01");
}

#[test]
fn a_month_is_whole_monday_first_weeks_and_the_next_month_and_year_follow() {
    let october = month_grid(wib("2026-10-08T08:00:00"), 0);
    assert_eq!(october.month, "2026-10");
    assert_eq!(october.weeks.len(), 5);
    assert_eq!(october.weeks[0][0], "2026-09-28");
    assert_eq!(october.weeks[4][6], "2026-11-01");
    assert_eq!(month_grid(wib("2026-10-08T08:00:00"), 3).month, "2027-01");
    assert_eq!(month_grid(wib("2026-10-08T08:00:00"), -10).month, "2025-12");
}

#[test]
fn a_day_in_another_week_is_found_from_today() {
    assert_eq!(week_offset(wib("2026-10-08T08:00:00"), "2026-10-26"), 3);
    assert_eq!(week_offset(wib("2026-10-08T08:00:00"), "2026-10-05"), 0);
    assert_eq!(week_offset(wib("2026-10-08T08:00:00"), "2026-09-30"), -1);
}

#[test]
fn a_busy_day_has_its_classes_in_order_a_deadline_and_the_overlap_on_both() {
    let schedule = vec![
        room(
            session("PL3032", "2026-10-08T15:00:00", 90.0),
            Some("R.SG PWK LT.6"),
        ),
        session("PL3002", "2026-10-08T08:00:00", 90.0),
        session("KU5014", "2026-10-08T16:00:00", 110.0),
        room(
            session("DK4073", "2026-10-08T11:00:00", 119.0),
            Some("TVST C"),
        ),
    ];
    let mut t1 = a_task(1.0, "PL3002", "Tugas 1");
    t1.due_at = Some(wib("2026-10-08T23:59:00"));
    let mut t2 = a_task(2.0, "PL3002", "Tugas 2");
    t2.due_at = Some(wib("2026-10-09T00:00:00"));
    let input = ScheduleInput {
        schedule,
        tasks: vec![t1, t2],
        ..Default::default()
    };
    let day = &schedule_days(&days(&["2026-10-08"]), &input)[0];
    let order: Vec<(&str, &str)> = day
        .classes
        .iter()
        .map(|c| {
            (
                c.session.course_code.as_str(),
                c.session.room.as_deref().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(
        order,
        vec![
            ("PL3002", "9134"),
            ("DK4073", "TVST C"),
            ("PL3032", "R.SG PWK LT.6"),
            ("KU5014", "9134")
        ]
    );
    let clash = |code: &str| ClassOverlap {
        code: code.into(),
        from: wib("2026-10-08T16:00:00"),
        to: wib("2026-10-08T16:30:00"),
    };
    assert_eq!(day.classes[2].overlaps, vec![clash("KU5014")]);
    assert_eq!(day.classes[3].overlaps, vec![clash("PL3032")]);
    assert!(day.classes[0].overlaps.is_empty());
    assert_eq!(day.due.iter().map(|t| t.id).collect::<Vec<_>>(), vec![1.0]);
    assert!(!is_empty_day(day));
}

#[test]
fn holidays_cover_each_of_their_days_and_uts_and_the_last_lecture_day_show_too() {
    let events = vec![
        event(
            CalendarKind::Holiday,
            "Libur Kuliah dalam rangka Hari Raya Natal",
            "2026-12-24",
            "2026-12-25",
        ),
        event(
            CalendarKind::Uts,
            "Masa Ujian Tengah Semester",
            "2026-10-12",
            "2026-10-16",
        ),
        event(
            CalendarKind::LectureEnd,
            "Hari Terakhir",
            "2026-12-04",
            "2026-12-04",
        ),
        event(
            CalendarKind::UktDeadline,
            "Batas Waktu Pembayaran",
            "2026-12-24",
            "2026-12-24",
        ),
    ];
    let input = ScheduleInput {
        events,
        ..Default::default()
    };
    let d = schedule_days(
        &days(&[
            "2026-12-23",
            "2026-12-24",
            "2026-12-25",
            "2026-10-14",
            "2026-12-04",
        ]),
        &input,
    );
    let holidays: Vec<bool> = d.iter().map(|d| d.holiday.is_some()).collect();
    assert_eq!(holidays, vec![false, true, true, false, false]);
    assert_eq!(
        d[1].events.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![CalendarKind::Holiday]
    );
    assert_eq!(d[3].events[0].kind, CalendarKind::Uts);
    assert_eq!(d[4].events[0].kind, CalendarKind::LectureEnd);
}

#[test]
fn exam_sessions_are_marked_and_never_moved() {
    let mut schedule = weekly("DK4073", "2026-10-01T11:00:00", 2, 119.0, Some("9134"));
    schedule.push(with(session("DK4073", "2026-10-15T11:00:00", 119.0), |s| {
        s.activity = "UTS".into()
    }));
    schedule.push(with(session("DK4073", "2026-10-22T08:00:00", 60.0), |s| {
        s.activity = "UTS".into()
    }));
    let input = ScheduleInput {
        schedule,
        ..Default::default()
    };
    for day in schedule_days(&days(&["2026-10-15", "2026-10-22"]), &input) {
        assert!(day.classes[0].exam && day.classes[0].moved.is_none());
    }
}

#[test]
fn another_time_on_the_usual_day_is_a_move_with_the_usual_time_named() {
    let mut all = weekly(
        "PL3002",
        "2026-10-01T08:00:00",
        4,
        90.0,
        Some("R.SG PWK LT.6"),
    );
    let longer = room(
        session("PL3002", "2026-10-29T08:00:00", 120.0),
        Some("R.SG PWK LT.6"),
    );
    all.push(longer.clone());
    let marks = slot_marks(&all);
    assert_eq!(marks.moved.len(), 1);
    assert_eq!(
        marks.moved[&longer.id],
        Moved {
            kinds: vec![MoveKind::Time],
            usual: UsualSlot {
                weekday: 3,
                start: 480.0,
                end: 570.0,
                room: Some("R.SG PWK LT.6".into())
            }
        }
    );
    assert!(marks.extra.is_empty());
}

#[test]
fn another_room_at_the_usual_time_and_another_day_standing_in() {
    let mut all = weekly("KU5014", "2026-10-01T16:00:00", 3, 110.0, Some("9134"));
    let other = room(
        session("KU5014", "2026-10-22T16:00:00", 110.0),
        Some("9009"),
    );
    let day = room(
        session("KU5014", "2026-10-30T13:00:00", 110.0),
        Some("9134"),
    );
    all.push(other.clone());
    all.push(day.clone());
    let marks = slot_marks(&all);
    assert_eq!(marks.moved[&other.id].kinds, vec![MoveKind::Room]);
    assert_eq!(marks.moved[&day.id].kinds, vec![MoveKind::Day]);
    assert_eq!(marks.moved[&day.id].usual.weekday, 3);
    assert_eq!(marks.moved[&day.id].usual.start, 960.0);
    assert_eq!(marks.moved.len(), 2);
    assert!(marks.extra.is_empty());
}

#[test]
fn a_meeting_on_top_of_the_weeks_usual_one_is_extra() {
    let mut all = weekly(
        "PL3002",
        "2026-10-01T08:00:00",
        4,
        90.0,
        Some("R.SG PWK LT.6"),
    );
    let friday = room(session("PL3002", "2026-10-09T13:00:00", 90.0), Some("9009"));
    let afternoon = room(
        session("PL3002", "2026-10-15T13:00:00", 90.0),
        Some("R.SG PWK LT.6"),
    );
    all.push(friday.clone());
    all.push(afternoon.clone());
    let marks = slot_marks(&all);
    assert!(marks.moved.is_empty());
    assert_eq!(marks.extra, vec![friday.id.clone(), afternoon.id.clone()]);
}

#[test]
fn an_exam_takes_its_slot_so_a_lecture_moved_that_week_is_extra() {
    let mut all = weekly("DK4073", "2026-10-01T11:00:00", 2, 119.0, Some("9134"));
    all.push(with(session("DK4073", "2026-10-15T11:00:00", 119.0), |s| {
        s.activity = "UTS".into()
    }));
    let friday = session("DK4073", "2026-10-16T11:00:00", 119.0);
    all.push(friday.clone());
    let marks = slot_marks(&all);
    assert!(marks.moved.is_empty());
    assert_eq!(marks.extra, vec![friday.id]);
}

#[test]
fn one_meeting_is_no_pattern() {
    let marks = slot_marks(&[
        room(session("II4091", "2026-10-16T15:00:00", 480.0), None),
        room(session("II4091", "2026-10-30T15:00:00", 539.0), None),
    ]);
    assert!(marks.moved.is_empty() && marks.extra.is_empty());
}

#[test]
fn overlaps_pair_different_courses_and_touching_is_not_overlapping() {
    let a = session("PL3032", "2026-10-08T15:00:00", 90.0);
    let b = session("KU5014", "2026-10-08T16:00:00", 110.0);
    let c = session("DK4073", "2026-10-08T17:50:00", 60.0);
    let same = session("PL3032", "2026-10-08T15:30:00", 30.0);
    let found = overlaps(&[&c, &b, &a, &same]);
    let keys: Vec<(String, f64)> = found.iter().map(|o| (pair_key(o), o.to - o.from)).collect();
    assert_eq!(keys, vec![("KU5014+PL3032".to_string(), 30.0 * MINUTE)]);
}

fn announcement(text: &str) -> Announcement {
    serde_json::from_value(serde_json::json!({
        "id": 1, "courseId": 95326, "text": text, "author": null, "postedAt": wib("2026-10-01T10:00:00")
    }))
    .unwrap()
}

#[test]
fn a_meeting_announced_on_a_day_six_does_not_list_is_outside_six() {
    let schedule = vec![
        session("II4091", "2026-10-16T15:00:00", 480.0),
        session("II4091", "2026-10-30T15:00:00", 539.0),
    ];
    let months = vec!["2026-10".to_string(), "2026-11".to_string()];
    let codes = vec!["II4091".to_string()];
    let said = |text: &str| {
        let a: BTreeMap<String, Vec<Announcement>> =
            [("II4091".to_string(), vec![announcement(text)])].into();
        a
    };
    let outside = said(
        "Pertemuan 03: Jumat, 09 Oktober 2026 Pkl. 15:00 - 17:00 WIB (Online - Link meeting teams)",
    );
    let edunex = EdunexCourses {
        announcements: Some(&outside),
        ..Default::default()
    };
    let found = meetings_outside_six(&codes, Some(&schedule), Some(&months), edunex, &[]);
    assert_eq!(
        found,
        vec![OutsideMeeting {
            code: "II4091".into(),
            number: 3.0,
            start: wib("2026-10-09T15:00:00"),
            end: wib("2026-10-09T17:00:00"),
            online: true,
            link: None,
            maybe_in_six: false,
        }]
    );
    let listed = said("Pertemuan 04: Jumat, 16 Oktober 2026 Pkl. 15:00 - 17:00 WIB");
    let edunex = EdunexCourses {
        announcements: Some(&listed),
        ..Default::default()
    };
    assert!(meetings_outside_six(&codes, Some(&schedule), Some(&months), edunex, &[]).is_empty());
    assert!(meetings_outside_six(&codes, None, Some(&months), edunex, &[]).is_empty());
    assert!(meetings_outside_six(&codes, Some(&schedule), None, edunex, &[]).is_empty());
}

#[test]
fn the_terms_week_counts_from_the_first_lecture_days_week_through_the_uas() {
    let calendar = vec![
        event(
            CalendarKind::LectureStart,
            "Hari Pertama",
            "2026-08-24",
            "2026-08-24",
        ),
        event(CalendarKind::Uts, "UTS", "2026-10-12", "2026-10-16"),
        event(
            CalendarKind::LectureEnd,
            "Hari Terakhir",
            "2026-12-04",
            "2026-12-04",
        ),
        event(CalendarKind::Uas, "UAS", "2026-12-07", "2026-12-22"),
    ];
    assert_eq!(term_week(&calendar, "2026-08-24"), Some(1));
    assert_eq!(term_week(&calendar, "2026-08-30"), Some(1));
    assert_eq!(term_week(&calendar, "2026-10-05"), Some(7));
    assert_eq!(term_week(&calendar, "2026-10-15"), Some(8));
    assert_eq!(term_week(&calendar, "2026-12-21"), Some(18));
    assert_eq!(term_week(&calendar, "2026-08-20"), None);
    assert_eq!(term_week(&calendar, "2026-12-28"), None);
    assert_eq!(term_week(&[], "2026-10-05"), None);
}

#[test]
fn the_time_axis_is_seven_to_six_widened_to_whole_hours_never_past_midnight() {
    assert_eq!(
        time_axis(&[]),
        TimeAxis {
            from: 420.0,
            to: 1080.0
        }
    );
    let s = |iso: &str, m: f64| (wib(iso), wib(iso) + m * MINUTE);
    assert_eq!(
        time_axis(&[
            s("2026-10-08T08:00:00", 120.0),
            s("2026-10-08T16:00:00", 110.0)
        ]),
        TimeAxis {
            from: 420.0,
            to: 1080.0
        }
    );
    assert_eq!(
        time_axis(&[
            s("2026-10-08T06:30:00", 60.0),
            s("2026-10-08T19:00:00", 90.0)
        ]),
        TimeAxis {
            from: 360.0,
            to: 1260.0
        }
    );
    assert_eq!(time_axis(&[s("2026-10-08T22:00:00", 240.0)]).to, 1440.0);
}

#[test]
fn items_that_share_time_go_side_by_side_in_the_first_column_free() {
    let s = |iso: &str, m: f64| (wib(iso), wib(iso) + m * MINUTE);
    let items = [
        s("2026-10-08T16:00:00", 110.0), // KU5014
        s("2026-10-08T17:50:00", 60.0),  // after, touching
        s("2026-10-08T08:00:00", 120.0), // PL3002
        s("2026-10-08T15:00:00", 90.0),  // PL3032
    ];
    let placed = side_by_side(&items);
    let at = |i: usize| {
        let p = placed.iter().find(|p| p.index == i).unwrap();
        (p.column, p.columns)
    };
    assert_eq!(at(2), (0, 1));
    assert_eq!(at(3), (0, 2));
    assert_eq!(at(0), (1, 2));
    assert_eq!(at(1), (0, 1));
    let chain = side_by_side(&[
        s("2026-10-08T15:00:00", 90.0),
        s("2026-10-08T16:00:00", 110.0),
        s("2026-10-08T16:45:00", 45.0),
    ]);
    let got: Vec<(usize, usize, usize)> = chain
        .iter()
        .map(|p| (p.index, p.column, p.columns))
        .collect();
    assert_eq!(got, vec![(0, 0, 2), (1, 1, 2), (2, 0, 2)]);
}

fn window(id: f64, open: &str, close: &str, links: &[(&str, &str)]) -> PresenceSession {
    serde_json::from_value(serde_json::json!({
        "id": id, "courseId": 95326, "classId": 87103,
        "start": wib(open), "end": wib(close), "opensAt": wib(open), "closesAt": wib(close),
        "topic": "Tugas", "note": null,
        "countsBy": links.iter().map(|(k, i)| serde_json::json!({"kind": k, "id": i})).collect::<Vec<_>>(),
        "url": null, "recorded": null
    }))
    .unwrap()
}

#[test]
fn a_task_window_joins_sixs_meeting_and_its_task_and_leaves_the_grid() {
    let mut tugas = a_task(117003.0, "II4091", "Tugas 02 Bab II");
    tugas.due_at = Some(wib("2026-10-16T23:59:00"));
    let six = room(session("II4091", "2026-10-16T15:00:00", 480.0), None);
    let presence: BTreeMap<String, Vec<PresenceSession>> = [
        (
            "II4091".to_string(),
            vec![window(
                1.0,
                "2026-10-16T15:00:00",
                "2026-10-16T23:59:00",
                &[("module", "450218"), ("assignment", "117003")],
            )],
        ),
        (
            "PL3002".to_string(),
            vec![window(
                9.0,
                "2026-10-08T08:00:00",
                "2026-10-08T09:30:00",
                &[],
            )],
        ),
    ]
    .into();
    let windows = task_windows(
        Some(&presence),
        std::slice::from_ref(&six),
        std::slice::from_ref(&tugas),
    );
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].code, "II4091");
    assert_eq!(windows[0].task.as_ref().map(|t| t.id), Some(117003.0));
    assert_eq!(
        windows[0].six.as_ref().map(|s| s.id.clone()),
        Some(six.id.clone())
    );
    let input = ScheduleInput {
        schedule: vec![six],
        tasks: vec![tugas],
        windows,
        ..Default::default()
    };
    let day = &schedule_days(&days(&["2026-10-16"]), &input)[0];
    assert!(day.classes.is_empty());
    assert_eq!(day.windows.len(), 1);
    assert!(day.due.is_empty());
    assert!(!is_empty_day(day));
}

#[test]
fn a_meeting_with_a_room_stays_on_the_grid_beside_its_window() {
    let in_room = room(
        session("II4091", "2026-10-16T15:00:00", 120.0),
        Some("7602"),
    );
    let presence: BTreeMap<String, Vec<PresenceSession>> = [(
        "II4091".to_string(),
        vec![window(
            1.0,
            "2026-10-16T15:00:00",
            "2026-10-16T23:59:00",
            &[("assignment", "117003")],
        )],
    )]
    .into();
    let windows = task_windows(Some(&presence), std::slice::from_ref(&in_room), &[]);
    let input = ScheduleInput {
        schedule: vec![in_room.clone()],
        windows,
        ..Default::default()
    };
    let day = &schedule_days(&days(&["2026-10-16"]), &input)[0];
    assert_eq!(day.classes[0].session.id, in_room.id);
    assert!(day.windows[0].task.is_none());
}

#[test]
fn lectures_in_an_exam_week_are_uncertain_and_exam_sessions_are_not() {
    let input = ScheduleInput {
        schedule: vec![
            session("PL3002", "2026-10-15T08:00:00", 90.0),
            with(session("DK4073", "2026-10-15T11:00:00", 119.0), |s| {
                s.activity = "UTS".into()
            }),
            session("PL3002", "2026-10-22T08:00:00", 90.0),
        ],
        events: vec![event(CalendarKind::Uts, "UTS", "2026-10-12", "2026-10-16")],
        ..Default::default()
    };
    let d = schedule_days(&days(&["2026-10-15", "2026-10-22"]), &input);
    assert_eq!(
        d[0].classes[0].uncertain.as_ref().map(|e| e.kind),
        Some(CalendarKind::Uts)
    );
    assert!(d[0].classes[1].uncertain.is_none());
    assert!(d[1].classes[0].uncertain.is_none());
}

#[test]
fn without_six_edunex_knows_its_windows_and_announced_meetings_one_per_day() {
    let presence: BTreeMap<String, Vec<PresenceSession>> = [
        (
            "PL3002".to_string(),
            vec![window(
                1.0,
                "2026-10-08T08:00:00",
                "2026-10-08T09:30:00",
                &[],
            )],
        ),
        (
            "II4091".to_string(),
            vec![window(
                2.0,
                "2026-10-16T15:00:00",
                "2026-10-16T23:59:00",
                &[("assignment", "117003")],
            )],
        ),
    ]
    .into();
    let announcements: BTreeMap<String, Vec<Announcement>> = [(
        "II4091".to_string(),
        vec![announcement("Pertemuan 03: Jumat, 09 Oktober 2026 Pkl. 15:00 - 17:00 WIB (Online - Link meeting teams)")],
    )]
    .into();
    let link: Material = serde_json::from_value(serde_json::json!({
        "id": 7, "courseId": 95326, "moduleId": null, "title": "Link Teams Pertemuan 03", "type": "ms-teams",
        "content": "https://teams.microsoft.com/meet/1", "sizeBytes": null, "postedAt": null, "updatedAt": null
    }))
    .unwrap();
    let materials: BTreeMap<String, Vec<Material>> = [("II4091".to_string(), vec![link])].into();
    let found = edunex_meetings(
        &["PL3002".to_string(), "II4091".to_string()],
        EdunexCourses {
            materials: Some(&materials),
            announcements: Some(&announcements),
            presence: Some(&presence),
        },
    );
    assert_eq!(
        found,
        vec![
            EdunexMeeting {
                code: "PL3002".into(),
                start: wib("2026-10-08T08:00:00"),
                end: wib("2026-10-08T09:30:00"),
                number: None,
                online: false,
                link: None,
            },
            EdunexMeeting {
                code: "II4091".into(),
                start: wib("2026-10-09T15:00:00"),
                end: wib("2026-10-09T17:00:00"),
                number: Some(3.0),
                online: true,
                link: Some("https://teams.microsoft.com/meet/1".into()),
            },
        ]
    );
}
