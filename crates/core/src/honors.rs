//! Graduation honors (Peraturan Akademik ITB, Pasal 49), from `src/core/honors.ts`: cum laude at IPK ≥ 3.50,
//! magna cum laude ≥ 3.75, summa cum laude ≥ 3.85 with no course retaken, all within 9 semesters; the letter
//! grades' order and points; the predicate an IPK earns. Shared by Nilai and the planner.

use crate::models::Letter;

/// Every letter grade, best first (`LETTER_GRADES`).
pub const LETTERS: [Letter; 7] = [
    Letter::A,
    Letter::AB,
    Letter::B,
    Letter::BC,
    Letter::C,
    Letter::D,
    Letter::E,
];

impl Letter {
    /// Grade points (`GRADE_POINTS`).
    pub fn points(self) -> f64 {
        match self {
            Letter::A => 4.0,
            Letter::AB => 3.5,
            Letter::B => 3.0,
            Letter::BC => 2.5,
            Letter::C => 2.0,
            Letter::D => 1.0,
            Letter::E => 0.0,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Letter::A => "A",
            Letter::AB => "AB",
            Letter::B => "B",
            Letter::BC => "BC",
            Letter::C => "C",
            Letter::D => "D",
            Letter::E => "E",
        }
    }

    /// A letter grade as SIX writes it; None for any other mark (T, a blank).
    pub fn parse(text: &str) -> Option<Letter> {
        LETTERS.iter().copied().find(|l| l.as_str() == text)
    }

    /// `isLetterGrade` on an optional grade.
    pub fn of(grade: Option<&str>) -> Option<Letter> {
        grade.and_then(Letter::parse)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HonorLevel {
    Summa,
    Magna,
    Cum,
}

impl HonorLevel {
    /// "summa", "magna", "cum": the strings' keys (`honors.<level>`).
    pub fn key(self) -> &'static str {
        match self {
            HonorLevel::Summa => "summa",
            HonorLevel::Magna => "magna",
            HonorLevel::Cum => "cum",
        }
    }
}

/// Highest first.
pub const HONORS: [(HonorLevel, f64); 3] = [
    (HonorLevel::Summa, 3.85),
    (HonorLevel::Magna, 3.75),
    (HonorLevel::Cum, 3.5),
];

/// Honors need graduating within this many semesters (short semesters don't count).
pub const HONORS_MAX_SEMESTERS: f64 = 9.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    /// Any course taken again, on the transcript or in the plan.
    pub retakes: bool,
    /// The semester the Student graduates in.
    pub semesters: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blocked {
    Time,
    Retake,
}

/// Why a level can't be had whatever the grades.
pub fn blocked_by(level: HonorLevel, path: Path) -> Option<Blocked> {
    if path.semesters.is_some_and(|s| s > HONORS_MAX_SEMESTERS) {
        return Some(Blocked::Time);
    }
    if level == HonorLevel::Summa && path.retakes {
        return Some(Blocked::Retake);
    }
    None
}

/// The honors an IPK (as SIX rounds it) earns on this path.
pub fn honor_for(ipk: Option<f64>, path: Path) -> Option<HonorLevel> {
    let ipk = ipk?;
    HONORS
        .iter()
        .find(|(level, min)| ipk >= min - 1e-9 && blocked_by(*level, path).is_none())
        .map(|(level, _)| *level)
}

/// The lowest letter whose points reach an average: what "about AB" means.
pub fn letter_for_average(average: f64) -> Letter {
    LETTERS
        .iter()
        .rev()
        .copied()
        .find(|l| l.points() >= average - 1e-9)
        .unwrap_or(Letter::A)
}

/// The letter nearest an IP: the default expected grade, as the Student has been doing. Ties go to the higher.
pub fn nearest_letter(ip: Option<f64>) -> Letter {
    let Some(ip) = ip else {
        return Letter::B;
    };
    let mut best = LETTERS[0];
    for l in LETTERS {
        let (d, b) = ((l.points() - ip).abs(), (best.points() - ip).abs());
        if d < b || (d == b && l.points() > best.points()) {
            best = l;
        }
    }
    best
}

/// The graduation predicate: an honors level, else "sangat memuaskan" above 2,75, else "memuaskan" from 2,00.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Predicate {
    Honor(HonorLevel),
    VeryGood,
    Good,
}

impl Predicate {
    /// `predicate.<key>` in the strings.
    pub fn key(self) -> &'static str {
        match self {
            Predicate::Honor(level) => level.key(),
            Predicate::VeryGood => "very-good",
            Predicate::Good => "good",
        }
    }
}

pub fn predicate_for(ipk: Option<f64>, path: Path) -> Option<Predicate> {
    let value = ipk?;
    if let Some(level) = honor_for(ipk, path) {
        return Some(Predicate::Honor(level));
    }
    if value > 2.75 + 1e-9 {
        Some(Predicate::VeryGood)
    } else if value >= 2.0 - 1e-9 {
        Some(Predicate::Good)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cum_from_3_50_magna_from_3_75_summa_from_3_85_without_retakes_all_within_9_semesters() {
        let path = Path {
            retakes: false,
            semesters: Some(8.0),
        };
        assert_eq!(honor_for(Some(3.49), path), None);
        assert_eq!(honor_for(Some(3.5), path), Some(HonorLevel::Cum));
        assert_eq!(honor_for(Some(3.75), path), Some(HonorLevel::Magna));
        assert_eq!(honor_for(Some(3.84), path), Some(HonorLevel::Magna));
        assert_eq!(honor_for(Some(3.85), path), Some(HonorLevel::Summa));
        let p = |retakes, semesters| Path {
            retakes,
            semesters: Some(semesters),
        };
        assert_eq!(honor_for(Some(3.9), p(true, 8.0)), Some(HonorLevel::Magna));
        assert_eq!(honor_for(Some(3.9), p(false, 9.0)), Some(HonorLevel::Summa));
        assert_eq!(honor_for(Some(3.9), p(false, 10.0)), None);
    }

    #[test]
    fn names_the_letter_an_average_means_and_starts_expected_grades_at_the_students_level() {
        assert_eq!(letter_for_average(3.48), Letter::AB);
        assert_eq!(letter_for_average(3.51), Letter::A);
        assert_eq!(letter_for_average(1.74), Letter::C);
        assert_eq!(nearest_letter(Some(3.26)), Letter::AB);
        assert_eq!(nearest_letter(Some(3.1)), Letter::B);
        assert_eq!(nearest_letter(None), Letter::B);
    }

    #[test]
    fn the_predicate_is_one_word_for_an_ipk() {
        let path = Path {
            retakes: false,
            semesters: Some(8.0),
        };
        assert_eq!(predicate_for(Some(3.3), path), Some(Predicate::VeryGood));
        assert_eq!(
            predicate_for(Some(3.6), path),
            Some(Predicate::Honor(HonorLevel::Cum))
        );
        assert_eq!(predicate_for(Some(2.5), path), Some(Predicate::Good));
        let late = Path {
            retakes: false,
            semesters: Some(10.0),
        };
        assert_eq!(predicate_for(Some(3.6), late), Some(Predicate::VeryGood));
    }
}
