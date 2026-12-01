//! After a class (`test/engine/attendance-logic.test.ts`, "after a class" and "what SIX's count did after
//! each class"): counted, marked absent and not recorded told apart; the gate a few hours after class, the
//! same day; nothing for a class from before the app watched, nor for two classes sharing one count; and the
//! count's history kept to its changes.

use edunex_core::attendance::{
    ClassResults, CountLog, after_class, append_count, class_results, result_gate,
    result_needs_student,
};
use edunex_core::models::{
    ClassSession, SixClassResultResult as R, SixCount, SixCourse, SixCourseAttendance,
};
use std::sync::atomic::{AtomicUsize, Ordering};

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 24.0 * HOUR;

/// "2026-10-08T13:00:00" in WIB, as ms.
fn wib(iso: &str) -> f64 {
    let n = |r: std::ops::Range<usize>| iso[r].parse::<f64>().unwrap();
    edunex_core::js::date_utc(
        n(0..4),
        n(5..7) - 1.0,
        n(8..10),
        n(11..13),
        n(14..16),
        n(17..19),
    ) - 7.0 * HOUR
}

static IDS: AtomicUsize = AtomicUsize::new(0);

fn session(code: &str, start_iso: &str, hours: f64) -> ClassSession {
    let start = wib(start_iso);
    ClassSession {
        id: format!("m{}", IDS.fetch_add(1, Ordering::SeqCst) + 1),
        course_code: code.into(),
        course_name: code.into(),
        start,
        end: start + hours * HOUR,
        activity: "Kuliah".into(),
        room: Some("9134".into()),
        no_meeting: None,
    }
}

fn weekly(code: &str, first_iso: &str, weeks: usize) -> Vec<ClassSession> {
    (0..weeks)
        .map(|i| {
            let s = session(code, first_iso, 2.0);
            ClassSession {
                start: s.start + i as f64 * 7.0 * DAY,
                end: s.end + i as f64 * 7.0 * DAY,
                ..s
            }
        })
        .collect()
}

fn count(at: f64, attended: f64, held: f64) -> SixCount {
    SixCount { at, attended, held }
}

fn log(counts: &[(&str, f64, f64)]) -> CountLog {
    CountLog::from([(
        "PL3002".to_string(),
        counts
            .iter()
            .map(|&(iso, a, h)| count(wib(iso), a, h))
            .collect(),
    )])
}

#[test]
fn tells_counted_marked_absent_and_not_recorded_apart() {
    let before = count(0.0, 5.0, 6.0);
    assert_eq!(after_class(&before, &count(0.0, 6.0, 7.0)), R::Counted);
    assert_eq!(after_class(&before, &count(0.0, 5.0, 7.0)), R::Absent);
    assert_eq!(after_class(&before, &count(0.0, 5.0, 6.0)), R::Missing);
}

fn classes() -> (Vec<ClassSession>, ClassSession) {
    // PL3002 Thursdays 08:00–10:00; the app has watched since Wednesday.
    let classes = weekly("PL3002", "2026-10-01T08:00:00", 3);
    let thu = classes[1].clone();
    (classes, thu)
}

#[test]
fn the_gate_a_few_hours_after_class_the_same_day() {
    let (_, thu) = classes();
    assert_eq!(
        result_gate(&thu),
        (wib("2026-10-08T13:00:00"), wib("2026-10-09T00:00:00"))
    );
    let late = session("X", "2026-10-08T20:00:00", 2.0);
    assert_eq!(result_gate(&late).0, wib("2026-10-08T23:00:00"));
}

#[test]
fn counted_as_soon_as_both_numbers_go_up() {
    let (classes, thu) = classes();
    let counted = log(&[
        ("2026-10-07T10:00:00", 6.0, 7.0),
        ("2026-10-08T10:30:00", 7.0, 8.0),
    ]);
    let at = wib("2026-10-08T10:31:00");
    let results = class_results(&ClassResults::new(), &counted, &classes, at, at);
    let r = &results[&thu.id];
    assert_eq!(
        (r.result, r.at, r.course_code.as_str()),
        (R::Counted, wib("2026-10-08T10:30:00"), "PL3002")
    );
    assert_eq!(r.was_at, None);
}

#[test]
fn absent_or_missing_only_once_six_was_read_after_the_gate() {
    let (classes, thu) = classes();
    let none = ClassResults::new();
    let missing = log(&[("2026-10-07T10:00:00", 6.0, 7.0)]);
    let at = |iso: &str| wib(iso);
    assert!(
        class_results(
            &none,
            &missing,
            &classes,
            at("2026-10-08T12:59:00"),
            at("2026-10-08T12:59:00")
        )
        .is_empty()
    );
    // Past the gate, but SIX not read since the class: a quiet SIX isn't one that didn't count.
    assert!(
        class_results(
            &none,
            &missing,
            &classes,
            at("2026-10-08T13:30:00"),
            at("2026-10-08T09:59:00")
        )
        .is_empty()
    );
    // Read after the class ended: said once the gate has passed.
    let said = class_results(
        &none,
        &missing,
        &classes,
        at("2026-10-08T13:30:00"),
        at("2026-10-08T12:00:00"),
    );
    assert_eq!(said[&thu.id].result, R::Missing);
    let now = wib("2026-10-08T13:05:00");
    let said = class_results(&none, &missing, &classes, now, now);
    assert_eq!((said[&thu.id].result, said[&thu.id].at), (R::Missing, now));
    let absent = log(&[
        ("2026-10-07T10:00:00", 6.0, 7.0),
        ("2026-10-08T11:00:00", 6.0, 8.0),
    ]);
    assert_eq!(
        class_results(&none, &absent, &classes, now, now)[&thu.id].result,
        R::Absent
    );
    // The next day is too late to say.
    assert!(
        class_results(
            &none,
            &missing,
            &classes,
            at("2026-10-09T09:00:00"),
            at("2026-10-09T09:00:00")
        )
        .is_empty()
    );
}

#[test]
fn nothing_for_a_class_from_before_the_app_watched() {
    let (classes, _) = classes();
    let late = log(&[("2026-10-08T09:00:00", 6.0, 7.0)]);
    let at = wib("2026-10-08T14:00:00");
    assert!(class_results(&ClassResults::new(), &late, &classes, at, at).is_empty());
}

#[test]
fn two_classes_of_one_course_in_a_day_give_no_per_class_result() {
    let twice = [
        session("PL3002", "2026-10-08T08:00:00", 2.0),
        session("PL3002", "2026-10-08T13:00:00", 2.0),
    ];
    let at = wib("2026-10-08T22:00:00");
    let none = ClassResults::new();
    assert!(
        class_results(
            &none,
            &log(&[("2026-10-07T10:00:00", 6.0, 7.0)]),
            &twice,
            at,
            at
        )
        .is_empty()
    );
    // One count up after both: still can't say which.
    let once = log(&[
        ("2026-10-07T10:00:00", 6.0, 7.0),
        ("2026-10-08T16:00:00", 7.0, 8.0),
    ]);
    assert!(class_results(&none, &once, &twice, at, at).is_empty());
}

#[test]
fn missing_then_counted_later_keeps_when_it_was_first_judged() {
    let (classes, thu) = classes();
    let first = wib("2026-10-08T13:05:00");
    let before = class_results(
        &ClassResults::new(),
        &log(&[("2026-10-07T10:00:00", 6.0, 7.0)]),
        &classes,
        first,
        first,
    );
    let fixed = log(&[
        ("2026-10-07T10:00:00", 6.0, 7.0),
        ("2026-10-08T16:00:00", 7.0, 8.0),
    ]);
    let later = wib("2026-10-08T16:01:00");
    let after = class_results(&before, &fixed, &classes, later, later);
    let r = &after[&thu.id];
    assert_eq!(
        (r.result, r.at, r.was_at),
        (R::Counted, wib("2026-10-08T16:00:00"), Some(first))
    );
}

#[test]
fn a_result_needs_the_student_until_the_count_moves_or_two_days_pass() {
    let (classes, thu) = classes();
    let first = wib("2026-10-08T13:05:00");
    let counts = log(&[("2026-10-07T10:00:00", 6.0, 7.0)]);
    let result =
        class_results(&ClassResults::new(), &counts, &classes, first, first)[&thu.id].clone();
    assert!(result_needs_student(&result, &counts, first));
    assert!(!result_needs_student(&result, &counts, first + 3.0 * DAY));
    let moved = log(&[
        ("2026-10-07T10:00:00", 6.0, 7.0),
        ("2026-10-08T15:00:00", 6.0, 8.0),
    ]);
    assert!(!result_needs_student(&result, &moved, first + HOUR));
}

#[test]
fn results_older_than_14_days_go() {
    let (classes, _) = classes();
    let at = wib("2026-10-08T10:31:00");
    let counted = log(&[
        ("2026-10-07T10:00:00", 6.0, 7.0),
        ("2026-10-08T10:30:00", 7.0, 8.0),
    ]);
    let results = class_results(&ClassResults::new(), &counted, &classes, at, at);
    assert!(
        class_results(
            &results,
            &CountLog::new(),
            &classes,
            at + 15.0 * DAY,
            at + 15.0 * DAY
        )
        .is_empty()
    );
}

fn course(code: &str, attended: f64, held: f64) -> SixCourse {
    SixCourse {
        code: code.into(),
        name: code.into(),
        class_no: None,
        sks: None,
        attendance: Some(SixCourseAttendance { attended, held }),
    }
}

#[test]
fn the_counts_history_drops_a_course_six_no_longer_lists() {
    let log = append_count(
        &CountLog::new(),
        &[course("PL3002", 6.0, 7.0), course("XX1000", 1.0, 1.0)],
        1.0,
    );
    let next = append_count(&log, &[course("PL3002", 6.0, 7.0)], 2.0);
    assert_eq!(next.keys().collect::<Vec<_>>(), ["PL3002"]);
}

#[test]
fn the_counts_history_keeps_the_changes_only_the_last_30_per_course() {
    let first = append_count(&CountLog::new(), &[course("PL3002", 6.0, 7.0)], 1.0);
    assert_eq!(
        append_count(&first, &[course("PL3002", 6.0, 7.0)], 2.0),
        first
    );
    let mut log = first;
    for i in 0..40 {
        log = append_count(
            &log,
            &[course("PL3002", 7.0 + i as f64, 8.0 + i as f64)],
            10.0 + i as f64,
        );
    }
    assert_eq!(log["PL3002"].len(), 30);
    assert_eq!(log["PL3002"].last(), Some(&count(49.0, 46.0, 47.0)));
}
