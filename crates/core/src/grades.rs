//! ITB's grade arithmetic (`src/core/models/six-records.ts`), shared by SIX's readers (which check SIX's IP
//! and IPK with it) and the screens (the target calculator's projection, the grade alerts): grade points,
//! an index rounded as SIX shows it, a retaken course's newest grade, and what changed between two reads.

use crate::models::{CheckedIndex, Standing, Transcript};

/// Grade points per letter (Peraturan Akademik ITB). Other marks, such as T (incomplete), carry none.
pub fn grade_points(grade: &str) -> Option<f64> {
    Some(match grade {
        "A" => 4.0,
        "AB" => 3.5,
        "B" => 3.0,
        "BC" => 2.5,
        "C" => 2.0,
        "D" => 1.0,
        "E" => 0.0,
        _ => return None,
    })
}

pub fn is_letter_grade(grade: Option<&str>) -> bool {
    grade.and_then(grade_points).is_some()
}

/// An IP or IPK and what it's made of.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IndexSum {
    pub points: f64,
    pub sks: f64,
    pub value: Option<f64>,
}

/// points / sks rounded half up to two decimals, as SIX shows an index.
pub fn round_index(points: f64, sks: f64) -> Option<f64> {
    if sks <= 0.0 {
        return None;
    }
    // Math.round: halves go up. Exact, since points are multiples of 0.5.
    let doubled = (points * 2.0 + 0.5).floor();
    Some(((doubled * 100.0 + sks) / (2.0 * sks)).floor() / 100.0)
}

fn sum_of<'a>(courses: impl Iterator<Item = (Option<f64>, &'a str)>) -> IndexSum {
    let (mut points, mut sks) = (0.0, 0.0);
    for (course_sks, grade) in courses {
        let Some(course_sks) = course_sks else {
            continue;
        };
        points += grade_points(grade).unwrap_or(0.0) * course_sks;
        sks += course_sks;
    }
    IndexSum {
        points,
        sks,
        value: round_index(points, sks),
    }
}

/// The IP over a set of courses (sks, grade): every letter grade counts once.
pub fn term_index<'a>(courses: impl Iterator<Item = (Option<f64>, Option<&'a str>)>) -> IndexSum {
    sum_of(courses.filter_map(|(sks, grade)| {
        grade
            .filter(|g| grade_points(g).is_some())
            .map(|g| (sks, g))
    }))
}

/// The IPK over attempts (code, sks, grade) listed oldest first: each course counts once, with its newest
/// letter grade.
pub fn cumulative_index<'a>(
    attempts: impl Iterator<Item = (&'a str, Option<f64>, Option<&'a str>)>,
) -> IndexSum {
    let mut newest: Vec<(&str, Option<f64>, &str)> = Vec::new();
    for (code, sks, grade) in attempts {
        let Some(grade) = grade.filter(|g| grade_points(g).is_some()) else {
            continue;
        };
        match newest.iter_mut().find(|(c, _, _)| *c == code) {
            Some(known) => *known = (code, sks, grade),
            None => newest.push((code, sks, grade)),
        }
    }
    sum_of(newest.into_iter().map(|(_, sks, grade)| (sks, grade)))
}

/// Puts SIX's figure next to the app's. `blank`: something it covers can't be read yet, so SIX's stands,
/// unchecked.
pub fn check_index(
    six: Option<f64>,
    six_sks: Option<f64>,
    sum: IndexSum,
    blank: bool,
) -> CheckedIndex {
    if blank {
        return CheckedIndex {
            six,
            six_sks,
            computed: None,
            points: sum.points,
            sks: sum.sks,
            agrees: true,
        };
    }
    let exact = (sum.sks > 0.0).then(|| sum.points / sum.sks);
    let value_agrees = match (six, exact) {
        (Some(six), Some(exact)) => (six - exact).abs() <= 0.005 + 1e-9,
        (six, exact) => six == exact,
    };
    CheckedIndex {
        six,
        six_sks,
        computed: sum.value,
        points: sum.points,
        sks: sum.sks,
        agrees: value_agrees && six_sks.is_none_or(|s| s == sum.sks),
    }
}

/// The IPK with target grades for this term's courses (code, sks, grade): the transcript's counted
/// courses, then the targets, a retake replacing the old grade.
pub fn project_ipk(transcript: &Transcript, targets: &[(&str, f64, &str)]) -> IndexSum {
    let counted = transcript
        .terms
        .iter()
        .flat_map(|t| &t.courses)
        .filter(|c| c.standing == Standing::Counted)
        .map(|c| (c.code.as_str(), c.sks, c.grade.as_deref()));
    cumulative_index(
        counted.chain(
            targets
                .iter()
                .map(|&(code, sks, grade)| (code, Some(sks), Some(grade))),
        ),
    )
}

/// A grade that came or changed between two reads of the transcript.
#[derive(Debug, Clone, PartialEq)]
pub struct GradeChange {
    pub term: String,
    pub code: String,
    pub name: String,
    /// The earlier grade; None when the course had none.
    pub from: Option<String>,
    pub to: String,
}

/// New and changed grades, for the alerts: nothing on the first read (`before` None), nothing for a grade
/// SIX hides again or one the app couldn't read before.
pub fn grade_changes(before: Option<&Transcript>, after: &Transcript) -> Vec<GradeChange> {
    let Some(before) = before else {
        return Vec::new();
    };
    // A Map by "term|code": a later row of the same key wins.
    let mut earlier = std::collections::HashMap::new();
    for term in &before.terms {
        for course in &term.courses {
            earlier.insert(format!("{}|{}", term.term, course.code), course);
        }
    }
    let mut changes = Vec::new();
    for term in &after.terms {
        for course in &term.courses {
            let was = earlier.get(&format!("{}|{}", term.term, course.code));
            let from = was.and_then(|w| w.grade.clone());
            if let Some(to) = &course.grade
                && Some(to) != from.as_ref()
                && was.map(|w| w.standing) != Some(Standing::Unknown)
            {
                changes.push(GradeChange {
                    term: term.term.clone(),
                    code: course.code.clone(),
                    name: course.name.clone(),
                    from,
                    to: to.clone(),
                });
            }
        }
    }
    changes
}
