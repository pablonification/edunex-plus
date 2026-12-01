//! test/engine/planner-logic.test.ts's cases that Nilai's parts reason with, on the demo's records (the same
//! scrubbed SIX pages the TS tests read).

use super::*;
use crate::curriculum_slots::StandingStatus;
use serde::de::DeserializeOwned;
use serde_json::Value;

const DEMO: &str = include_str!("../../../../scripts/rust/demo-snapshot.json");

fn dataset<T: DeserializeOwned>(name: &str) -> T {
    let root: Value = serde_json::from_str(DEMO).expect("JSON");
    let value = root["datasets"]
        .as_array()
        .expect("datasets")
        .iter()
        .find(|d| d["name"] == name)
        .expect(name)["value"]
        .clone();
    serde_json::from_value(value).expect(name)
}

struct Data {
    transcript: Transcript,
    progress: Progress,
    curriculum: Curriculum,
    catalog: CourseCatalog,
}

fn data() -> Data {
    Data {
        transcript: dataset("six.transcript"),
        progress: dataset("six.progress"),
        curriculum: dataset("six.curriculum"),
        catalog: dataset("itb.catalog"),
    }
}

fn record_of(d: &Data) -> StudentRecord {
    student_record(RecordInput {
        transcript: Some(&d.transcript),
        progress: Some(&d.progress),
        curriculum: Some(&d.curriculum),
        catalog: Some(&d.catalog),
        term: Some("2026-1".into()),
        ..RecordInput::default()
    })
}

fn plan(terms: &[(&str, Vec<PlannedCourse>)]) -> StudyPlan {
    StudyPlan {
        terms: terms
            .iter()
            .map(|(t, c)| PlannedTerm {
                term: t.to_string(),
                courses: c.clone(),
            })
            .collect(),
        expected: BTreeMap::new(),
        target: None,
        minor: None,
        now: None,
        hidden: None,
    }
}

fn course(record: &StudentRecord, code: &str, grade: Letter, retake: bool) -> PlannedCourse {
    let info = course_info(record, code);
    PlannedCourse {
        code: code.into(),
        name: info.name,
        sks: info.sks as i64,
        grade,
        retake,
    }
}

#[test]
fn reads_where_the_student_stands_from_six() {
    let r = record_of(&data());
    assert_eq!(r.term.as_deref(), Some("2026-1"));
    assert_eq!(r.entry_term.as_deref(), Some("2023-1"));
    assert_eq!(r.semester_now, Some(7.0));
    assert_eq!(r.passed_sks, 125.0);
    assert_eq!(r.in_progress_sks, 14.0);
    assert_eq!(r.graduation_sks, 144.0);
    assert_eq!(r.normal_semesters, 8.0);
    assert_eq!(r.elective_need, Some(27.0));
    assert_eq!(r.elective_have, 31.0);
    assert!(!r.retook_before);
    let left: Vec<(&str, f64)> = r
        .required_left
        .iter()
        .map(|c| (c.code.as_str(), c.semester))
        .collect();
    assert_eq!(left, [("II4090", 7.0), ("II4092", 8.0)]);
    assert_eq!(
        r.specialization.as_ref().map(|s| s.name.as_str()),
        Some("Sistem Informasi Cerdas")
    );
    let now: Vec<&str> = r.this_term.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(now, ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"]);
    assert_eq!(
        r.program,
        Some(("182".into(), "Sistem dan Teknologi Informasi".into()))
    );
    assert!(r.unread.is_empty());
}

#[test]
fn without_sixs_progress_page_whats_left_comes_from_the_curriculum_minus_the_transcript() {
    let d = data();
    let bare = student_record(RecordInput {
        transcript: Some(&d.transcript),
        curriculum: Some(&d.curriculum),
        term: Some("2026-1".into()),
        ..RecordInput::default()
    });
    let left: Vec<&str> = bare.required_left.iter().map(|c| c.code.as_str()).collect();
    assert!(left.contains(&"II4090"));
    assert!(left.contains(&"WI1111"));
    assert!(!left.contains(&"WI2005"), "KU1011 stands in for it");
    assert!(!left.contains(&"WI201X"), "WI2011 Agama Islam");
    assert!(!left.contains(&"II4091"));
    assert!(!left.contains(&"II2100"));
    assert_eq!(bare.elective_passed, 40.0);
}

#[test]
fn sks_passed_as_the_screens_say_it() {
    let d = data();
    assert_eq!(passed_sks(&record_of(&d)), Some(125.0));
    let mut progress = d.progress.clone();
    progress.sks_passed = None;
    let none = student_record(RecordInput {
        transcript: Some(&d.transcript),
        progress: Some(&progress),
        curriculum: Some(&d.curriculum),
        catalog: Some(&d.catalog),
        term: Some("2026-1".into()),
        ..RecordInput::default()
    });
    assert_eq!(passed_sks(&none), None);
}

#[test]
fn numbers_semesters_from_the_entry_term_short_semesters_have_none() {
    assert_eq!(semester_of("2023-1", Some("2023-1")), Some(1.0));
    assert_eq!(semester_of("2026-1", Some("2023-1")), Some(7.0));
    assert_eq!(semester_of("2026-2", Some("2023-1")), Some(8.0));
    assert_eq!(semester_of("2026-3", Some("2023-1")), None);
}

#[test]
fn past_terms_carry_sixs_ip_and_the_ipk_the_rows_make_this_term_and_the_plan_at_the_expected_grades()
 {
    let r = record_of(&data());
    let p = project(&r, &default_plan(&r));
    let steps: Vec<(&str, Option<f64>, Option<f64>, bool)> = p
        .steps
        .iter()
        .map(|s| (s.term.as_str(), s.ip, s.ipk, s.projected))
        .collect();
    assert_eq!(
        steps,
        [
            ("2023-1", Some(3.69), Some(3.69), false),
            ("2023-2", Some(3.17), Some(3.43), false),
            ("2024-1", Some(3.17), Some(3.33), false),
            ("2024-2", Some(3.24), Some(3.3), false),
            ("2025-1", Some(3.1), Some(3.26), false),
            ("2025-2", Some(3.27), Some(3.26), false),
            ("2026-1", Some(3.5), Some(3.29), true),
            ("2026-2", Some(3.5), Some(3.3), true),
        ]
    );
    assert_eq!(p.final_ipk, Some(3.3));
    assert_eq!(p.finish_semester, Some(8.0));
    assert_eq!(p.honor, None);
    assert_eq!(p.variable_sks, 26.0);
}

#[test]
fn the_students_expected_grades_move_this_terms_ip_and_every_ipk_after_it() {
    let r = record_of(&data());
    let mut plan = default_plan(&r);
    for code in ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"] {
        plan.expected.insert(code.into(), Letter::A);
    }
    let p = project(&r, &plan);
    let now = p
        .steps
        .iter()
        .find(|s| s.term == "2026-1")
        .expect("this term");
    assert_eq!((now.ip, now.ipk), (Some(4.0), Some(3.34)));
}

#[test]
fn a_retake_replaces_the_older_grade_and_rules_out_summa_cum_laude() {
    let r = record_of(&data());
    let p = project(
        &r,
        &plan(&[("2026-2", vec![course(&r, "II2260", Letter::A, true)])]),
    );
    assert_eq!(p.final_ipk, Some(3.33));
    assert!(p.path.retakes);
    let summa = honors_outlook(&p)
        .into_iter()
        .find(|h| h.level == HonorLevel::Summa)
        .expect("summa");
    assert_eq!(summa.kind, OutlookKind::Blocked(Blocked::Retake));
}

#[test]
fn works_out_the_average_a_target_needs_over_whats_still_to_be_graded() {
    let r = record_of(&data());
    let p = project(&r, &default_plan(&r));
    assert_eq!(p.need(3.5), Need::Out);
    assert_eq!(p.need(3.3), Need::Needs(3.48));
    assert_eq!(p.need(3.0), Need::Needs(1.74));
    assert_eq!(p.need(2.5), Need::Secured);
    let empty = StudentRecord {
        this_term: Vec::new(),
        ..r.clone()
    };
    assert_eq!(project(&empty, &plan(&[])).need(3.0), Need::None);
}

#[test]
fn the_starting_plan_everything_met_but_kerja_praktik_in_an_odd_semester() {
    let r = record_of(&data());
    let start = default_plan(&r);
    let codes: Vec<(String, Vec<String>)> = start
        .terms
        .iter()
        .map(|t| {
            (
                t.term.clone(),
                t.courses
                    .iter()
                    .map(|c| format!("{}:{}", c.code, c.grade.as_str()))
                    .collect(),
            )
        })
        .collect();
    assert_eq!(
        codes,
        [(
            "2026-2".to_string(),
            vec!["II4090:AB", "II4092:AB", "II4010:AB", "II4011:AB"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        )]
    );
    let list = check_plan(&r, &start, &project(&r, &start));
    let ids: Vec<(&str, RuleLevel)> = list.iter().map(|r| (r.id(), r.level())).collect();
    assert_eq!(
        ids,
        [
            ("total", RuleLevel::Ok),
            ("required", RuleLevel::Ok),
            ("electives", RuleLevel::Ok),
            ("specialization", RuleLevel::Ok),
            ("parity", RuleLevel::Warn),
            ("finish", RuleLevel::Ok),
        ]
    );
    assert!(list.contains(&Rule::Total {
        level: RuleLevel::Ok,
        have: 151.0,
        need: 144.0
    }));
}

#[test]
fn an_empty_plan_sks_short_and_required_courses_missing_so_no_graduation_semester_is_promised() {
    let r = record_of(&data());
    let empty = plan(&[]);
    let list = check_plan(&r, &empty, &project(&r, &empty));
    assert!(list.contains(&Rule::Total {
        level: RuleLevel::Error,
        have: 139.0,
        need: 144.0
    }));
    assert!(list.contains(&Rule::Finish {
        level: RuleLevel::Error,
        semester: 7.0,
        normal: 8.0,
        blocked: Some(Shortfall {
            sks: 5.0,
            required: 2.0,
            electives: 0.0,
            other: 0.0
        })
    }));
}

#[test]
fn finishing_within_8_semesters_9_or_later() {
    let r = record_of(&data());
    let rest: Vec<PlannedCourse> = default_plan(&r).terms[0]
        .courses
        .iter()
        .filter(|c| c.code != "II4092")
        .cloned()
        .collect();
    let ii4092 = course(&r, "II4092", Letter::AB, false);
    let finish = |p: &StudyPlan| {
        check_plan(&r, p, &project(&r, p))
            .into_iter()
            .find(|x| x.id() == "finish")
            .expect("finish")
    };
    let mut all = rest.clone();
    all.push(ii4092.clone());
    assert!(matches!(
        finish(&plan(&[("2026-2", all)])),
        Rule::Finish {
            level: RuleLevel::Ok,
            semester: 8.0,
            blocked: None,
            ..
        }
    ));
    assert!(matches!(
        finish(&plan(&[
            ("2026-2", rest.clone()),
            ("2027-1", vec![ii4092.clone()])
        ])),
        Rule::Finish {
            level: RuleLevel::Warn,
            semester: 9.0,
            blocked: None,
            ..
        }
    ));
    let late = plan(&[
        ("2026-2", rest),
        ("2027-1", vec![]),
        ("2027-2", vec![ii4092]),
    ]);
    assert!(matches!(
        finish(&late),
        Rule::Finish {
            level: RuleLevel::Warn,
            semester: 10.0,
            ..
        }
    ));
    assert!(
        honors_outlook(&project(&r, &late))
            .iter()
            .all(|h| h.kind == OutlookKind::Blocked(Blocked::Time))
    );
}

#[test]
fn one_sks_count_the_starting_plan_144_needed_151_counted() {
    let r = record_of(&data());
    let m = sks_model(&r, &default_plan(&r));
    assert_eq!(
        (
            m.need,
            m.passed,
            m.in_progress,
            m.planned,
            m.total,
            m.short,
            m.extra
        ),
        (144.0, 125.0, 14.0, 12.0, 151.0, 0.0, 7.0)
    );
    assert_eq!(m.electives_have, 37.0);
    let empty = sks_model(&r, &plan(&[]));
    assert_eq!((empty.total, empty.short), (139.0, 5.0));
}

#[test]
fn accepts_targets_from_2_to_4_with_a_comma_or_a_point() {
    assert_eq!(parse_target("3,5"), Target::Ok(3.5));
    assert_eq!(parse_target(" 3.333 "), Target::Ok(3.33));
    assert_eq!(parse_target(""), Target::Empty);
    assert_eq!(parse_target("4,5"), Target::Invalid);
    assert_eq!(parse_target("1.5"), Target::Invalid);
    assert_eq!(parse_target("abc"), Target::Invalid);
}

#[test]
fn the_students_own_target_else_the_next_line_above_the_ipk() {
    let r = record_of(&data());
    assert_eq!(target_of(&r, &plan(&[])), 3.5);
    let own = StudyPlan {
        target: Some(3.0),
        ..plan(&[])
    };
    assert_eq!(target_of(&r, &own), 3.0);
    let wild = StudyPlan {
        target: Some(7.0),
        ..plan(&[])
    };
    assert_eq!(target_of(&r, &wild), 3.5);
}

#[test]
fn the_highest_ipk_still_possible_and_an_honor_is_out_exactly_when_it_is_under_it() {
    let r = record_of(&data());
    let start = project(&r, &default_plan(&r));
    assert_eq!(start.best_ipk, Some(3.39));
    let retake = project(
        &r,
        &plan(&[("2026-2", vec![course(&r, "II2260", Letter::A, true)])]),
    );
    for p in [start, retake] {
        let best = p.best_ipk.expect("best");
        for h in honors_outlook(&p) {
            if let OutlookKind::Need(need) = h.kind {
                assert_eq!(need == Need::Out, best < h.min, "{:?} at {best}", h.level);
                if let Need::Needs(avg) = need {
                    assert!(avg <= 4.0);
                }
            }
        }
        assert_eq!(p.need(best + 0.01), Need::Out);
        assert_ne!(p.need(best), Need::Out);
    }
}

#[test]
fn a_plan_made_last_semester_drops_the_semesters_that_have_started() {
    let r = record_of(&data());
    let old = plan(&[
        ("2026-1", vec![course(&r, "II4021", Letter::AB, false)]),
        ("2026-2", vec![course(&r, "II4022", Letter::AB, false)]),
    ]);
    let terms: Vec<String> = live_plan(&old, &r)
        .terms
        .into_iter()
        .map(|t| t.term)
        .collect();
    assert_eq!(terms, ["2026-2"]);
}

#[test]
fn a_course_planned_for_later_and_then_passed_isnt_counted_twice() {
    let r = record_of(&data());
    let p = plan(&[(
        "2026-2",
        vec![
            course(&r, "II2100", Letter::AB, false),
            course(&r, "II4092", Letter::AB, false),
            course(&r, "II2260", Letter::A, true),
        ],
    )]);
    let live: Vec<String> = live_plan(&p, &r).terms[0]
        .courses
        .iter()
        .map(|c| c.code.clone())
        .collect();
    assert_eq!(live, ["II4092", "II2260"]);
    assert_eq!(sks_model(&r, &p).planned, 4.0);
}

#[test]
fn leaving_out_a_required_course_puts_it_back_among_whats_left() {
    let r = record_of(&data());
    let p = StudyPlan {
        now: Some(StudyPlanNow {
            term: "2026-1".into(),
            added: vec![],
            dropped: vec!["II4091".into()],
        }),
        ..default_plan(&r)
    };
    let w = with_what_if(&r, &p);
    let left: Vec<&str> = w.required_left.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(left, ["II4090", "II4092", "II4091"]);
    assert_eq!(
        w.slots.get("II4091").map(|s| s.status),
        Some(StandingStatus::Left)
    );
    assert!(has_what_ifs(&p, &r));
    // Nilai keeps to SIX's own record.
    assert_eq!(r.this_term.len(), 5);
}

#[test]
fn last_semesters_what_ifs_are_dropped_once_sixs_term_moves_on() {
    let r = record_of(&data());
    let old = StudyPlan {
        now: Some(StudyPlanNow {
            term: "2025-2".into(),
            added: vec![],
            dropped: vec!["PL3032".into()],
        }),
        ..default_plan(&r)
    };
    assert_eq!(with_what_if(&r, &old), r);
    assert!(ahead_plan(&old, &r).now.is_none());
}
