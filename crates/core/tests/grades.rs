//! ITB's grade arithmetic shared by the engine and the screens (`test/engine/six-records-arithmetic.test.ts`,
//! "IP and IPK" and "what changed, for alerts"): rounding as SIX shows an index, the newest grade of a
//! retaken course, the target calculator's projection, and the grade changes the alerts are built on, on the
//! transcript read from SIX's recorded page (`tests/samples/datasets/six.transcript.json`).

use edunex_core::grades::{
    GradeChange, IndexSum, check_index, cumulative_index, grade_changes, project_ipk, round_index,
    term_index,
};
use edunex_core::models::{Standing, Transcript};

fn sum(points: f64, sks: f64, value: Option<f64>) -> IndexSum {
    IndexSum { points, sks, value }
}

fn transcript() -> Transcript {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/samples/datasets/six.transcript.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn rounds_half_up_to_two_decimals_exactly() {
    assert_eq!(round_index(66.5, 18.0), Some(3.69));
    assert_eq!(round_index(25.0, 8.0), Some(3.13)); // 3.125
    assert_eq!(round_index(107.0, 40.0), Some(2.68)); // 2.675, which floating-point rounding gets wrong
    assert_eq!(round_index(0.0, 0.0), None);
}

#[test]
fn a_terms_ip_counts_every_letter_grade_t_and_missing_grades_count_nowhere() {
    let courses = [
        (Some(3.0), Some("A")),
        (Some(2.0), Some("BC")),
        (Some(3.0), Some("T")),
        (Some(2.0), None),
    ];
    assert_eq!(term_index(courses.into_iter()), sum(17.0, 5.0, Some(3.4)));
}

#[test]
fn the_ipk_takes_a_retaken_courses_newest_grade_only() {
    let attempts = [
        ("II3130", Some(3.0), Some("C")),
        ("II3140", Some(3.0), Some("BC")),
        ("II3130", Some(3.0), Some("A")),
    ];
    assert_eq!(
        cumulative_index(attempts.into_iter()),
        sum(19.5, 6.0, Some(3.25))
    );
}

#[test]
fn six_agrees_when_its_two_decimals_are_a_rounding_of_the_exact_value_and_cover_the_same_sks() {
    let s = sum(25.0, 8.0, Some(3.13));
    assert!(check_index(Some(3.13), None, s, false).agrees);
    assert!(check_index(Some(3.12), None, s, false).agrees); // 3.125 rounded down
    #[allow(clippy::approx_constant)] // a figure SIX shows, not pi
    let too_high = Some(3.14);
    assert!(!check_index(too_high, None, s, false).agrees);
    assert!(!check_index(Some(3.13), Some(9.0), s, false).agrees);
    assert!(check_index(None, None, sum(0.0, 0.0, None), false).agrees);
    let unchecked = check_index(None, None, s, false);
    assert_eq!(
        serde_json::to_value(unchecked).unwrap(),
        serde_json::json!({ "six": null, "sixSks": null, "computed": 3.13, "points": 25.0, "sks": 8.0, "agrees": false })
    );
}

#[test]
fn projects_the_ipk_from_target_grades_a_retake_replacing_the_old_grade() {
    let transcript = transcript();
    let counted: f64 = transcript
        .terms
        .iter()
        .flat_map(|t| &t.courses)
        .filter(|c| c.standing == Standing::Counted)
        .filter_map(|c| c.sks)
        .sum();
    let base = project_ipk(&transcript, &[]);
    assert_eq!(base.sks, counted);
    let this_term: Vec<(String, f64)> = transcript
        .terms
        .last()
        .unwrap()
        .courses
        .iter()
        .map(|c| (c.code.clone(), c.sks.unwrap()))
        .collect();
    let targets: Vec<(&str, f64, &str)> = this_term
        .iter()
        .map(|(code, sks)| (code.as_str(), *sks, "A"))
        .collect();
    let projected = project_ipk(&transcript, &targets);
    let added: f64 = this_term.iter().map(|(_, sks)| sks).sum();
    assert_eq!(projected.points, base.points + 4.0 * added);
    assert_eq!(projected.sks, base.sks + added);
    assert_eq!(
        projected.value,
        round_index(projected.points, projected.sks)
    );
    // A counted course again, with an A: it replaces its old grade, the SKS stay.
    let retaken = transcript
        .terms
        .iter()
        .flat_map(|t| &t.courses)
        .find(|c| c.standing == Standing::Counted && c.grade.as_deref() == Some("C"))
        .unwrap();
    let again = project_ipk(
        &transcript,
        &[(retaken.code.as_str(), retaken.sks.unwrap(), "A")],
    );
    assert_eq!(
        (again.points, again.sks),
        (base.points + 2.0 * retaken.sks.unwrap(), base.sks)
    );
}

#[test]
fn new_and_changed_grades_nothing_on_the_first_read_nothing_for_a_grade_six_hides_again() {
    let before = transcript();
    assert_eq!(grade_changes(None, &before), []);
    assert_eq!(grade_changes(Some(&before), &before), []);
    let mut after = before.clone();
    let (mut graded, mut pending) = (None, None);
    for term in &mut after.terms {
        for course in &mut term.courses {
            if graded.is_none() && course.grade.as_deref() == Some("C") {
                course.grade = Some("B".into());
                graded = Some(GradeChange {
                    term: term.term.clone(),
                    code: course.code.clone(),
                    name: course.name.clone(),
                    from: Some("C".into()),
                    to: "B".into(),
                });
            } else if pending.is_none()
                && course.grade.is_none()
                && course.standing == Standing::Pending
            {
                course.grade = Some("A".into());
                course.standing = Standing::Counted;
                pending = Some(GradeChange {
                    term: term.term.clone(),
                    code: course.code.clone(),
                    name: course.name.clone(),
                    from: None,
                    to: "A".into(),
                });
            }
        }
    }
    let expected: Vec<GradeChange> = [graded, pending].into_iter().flatten().collect();
    assert_eq!(
        expected.len(),
        2,
        "the recorded transcript has a C and a course still without a grade"
    );
    let mut changes = grade_changes(Some(&before), &after);
    changes.sort_by(|a, b| a.term.cmp(&b.term));
    let mut expected = expected;
    expected.sort_by(|a, b| a.term.cmp(&b.term));
    assert_eq!(changes, expected);
    // The grade hidden again: no change.
    assert_eq!(
        grade_changes(Some(&after), &before)
            .iter()
            .filter(|c| c.from.is_some())
            .count(),
        1
    );
    // A grade the app couldn't read before isn't news when it reads.
    let mut unknown = before.clone();
    for term in &mut unknown.terms {
        for course in &mut term.courses {
            if course.grade.as_deref() == Some("C") {
                course.standing = Standing::Unknown;
                course.grade = None;
            }
        }
    }
    assert!(
        grade_changes(Some(&unknown), &before)
            .iter()
            .all(|c| c.from.is_some() || c.to != "C")
    );
}
