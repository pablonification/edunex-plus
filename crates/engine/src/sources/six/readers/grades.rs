//! ITB's grade arithmetic (`src/core/models/six-records.ts`), as the readers check SIX's IP and IPK with it.
//! The screens' projections share it in TypeScript; this copy is for the readers until `crates/core` has it.

use edunex_core::models::CheckedIndex;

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
    Some((((points * 2.0).round() * 100.0 + sks) / (2.0 * sks)).floor() / 100.0)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_half_up_as_six_does() {
        assert_eq!(round_index(408.0, 125.0), Some(3.26));
        assert_eq!(round_index(3.5 * 2.0, 2.0), Some(3.5));
        assert_eq!(round_index(0.0, 0.0), None);
        // 10/3 = 3.333…; 11/3 = 3.666… → 3.67.
        assert_eq!(round_index(11.0, 3.0), Some(3.67));
    }
}
