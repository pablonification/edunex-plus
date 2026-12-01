//! Where each required course of the curriculum (a "slot") stands for the Student, from
//! `src/core/curriculum-slots.ts` and `curriculum-equivalence.ts`: SIX's own rows, the transcript, the
//! hand-checked equivalence table, then a guess by name; the Student's corrections win over all of it, except
//! "mine" and "program-adds", which only settle what SIX hasn't.

use crate::models::{CourseKind, CurriculumFix, ProgressCourse, ProgressCourseStatus};
use std::collections::{BTreeMap, HashMap, HashSet};

/// passed, failed (E), in-progress (this term), exempt, left, unlisted (SIX's progress doesn't list it), and the
/// Student's not-mine, done and program-adds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandingStatus {
    Passed,
    Failed,
    InProgress,
    Exempt,
    Left,
    Unlisted,
    NotMine,
    Done,
    ProgramAdds,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Via {
    pub code: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatIf {
    Added,
    LeftOut,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlotStanding {
    pub status: StandingStatus,
    pub grade: Option<String>,
    /// The course that fills the slot under another code.
    pub via: Option<Via>,
    /// The Student's correction, when they made one.
    pub fix: Option<CurriculumFix>,
    /// SIX still lists the course as to take (or failed), though the Student's correction says otherwise.
    pub six_left: bool,
    /// `via` is the app's guess by name.
    pub guessed: bool,
    pub what_if: Option<WhatIf>,
}

/// A row of SIX's graduation progress with the semester it sits in.
#[derive(Clone, Debug, PartialEq)]
pub struct ProgressRow {
    pub course: ProgressCourse,
    pub semester: f64,
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub code: String,
    pub name: String,
    pub semester: f64,
}

pub struct SlotInput<'a> {
    pub slots: &'a [Slot],
    /// SIX's graduation progress, row by row; None without the page.
    pub rows: Option<&'a [ProgressRow]>,
    /// Graded courses: code → (name, grade).
    pub graded: &'a [(String, String, String)],
    /// This term's courses: (code, name).
    pub this_term: &'a [(String, String)],
    pub fixes: &'a BTreeMap<String, CurriculumFix>,
    pub d_fails: bool,
}

/// Older courses that stand in for a newer curriculum's slot (ITB's move from Kurikulum 2019 to 2024).
pub fn equivalents_of(slot: &str) -> &'static [&'static str] {
    match slot {
        // Tata Tulis Karya Ilmiah counts as Bahasa Indonesia: confirmed by a Student, Oct 2026.
        "WI2005" => &["KU1011"],
        _ => &[],
    }
}

const STOP: [&str; 18] = [
    "dan",
    "di",
    "untuk",
    "the",
    "and",
    "of",
    "pengantar",
    "pengenalan",
    "dasar",
    "i",
    "ii",
    "iii",
    "ia",
    "iia",
    "ib",
    "a",
    "b",
    "",
];

fn words(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_ascii_lowercase())
        .filter(|w| w.len() > 1 && !STOP.contains(w))
        .map(String::from)
        .collect()
}

fn same_word(a: &str, b: &str) -> bool {
    a == b || (a.len() >= 7 && b.len() >= 7 && a[..7] == b[..7])
}

/// Words two course names share, when they cover every word of the shorter name; else 0.
pub fn name_match(a: &str, b: &str) -> usize {
    let (mut x, mut y) = (words(a), words(b));
    if x.len() > y.len() {
        std::mem::swap(&mut x, &mut y);
    }
    let shared = x
        .iter()
        .filter(|w| y.iter().any(|v| same_word(w, v)))
        .count();
    if shared > 0 && shared == x.len() {
        shared
    } else {
        0
    }
}

/// "WI201X" is any of WI2010–WI2019.
pub fn fills_slot(slot: &str, code: &str) -> bool {
    match slot.strip_suffix('X') {
        Some(stem) => {
            code.len() == slot.len()
                && code.starts_with(stem)
                && code.chars().last().is_some_and(|c| c.is_ascii_digit())
        }
        None => slot == code,
    }
}

/// A grade that fails the course: E, and D too in a program where a D isn't a pass.
pub fn failing_grade(grade: Option<&str>, d_fails: bool) -> bool {
    grade == Some("E") || (d_fails && grade == Some("D"))
}

fn is_letter(grade: Option<&str>) -> bool {
    crate::grades::is_letter_grade(grade)
}

pub fn row_status(row: &ProgressCourse, d_fails: bool) -> StandingStatus {
    match row.status {
        ProgressCourseStatus::Exempt => StandingStatus::Exempt,
        ProgressCourseStatus::InProgress => StandingStatus::InProgress,
        ProgressCourseStatus::NotTaken => StandingStatus::Left,
        ProgressCourseStatus::Graded => {
            if failing_grade(row.grade.as_deref(), d_fails) {
                StandingStatus::Failed
            } else if is_letter(row.grade.as_deref()) {
                StandingStatus::Passed
            } else {
                StandingStatus::InProgress
            }
        }
    }
}

fn is_fix(fix: Option<&CurriculumFix>, kind: &str) -> bool {
    matches!(
        (fix, kind),
        (Some(CurriculumFix::Mine { .. }), "mine")
            | (Some(CurriculumFix::ProgramAdds { .. }), "program-adds")
    )
}

/// Every slot's standing, by the slot's code (in the slots' order).
pub fn slot_standings(input: &SlotInput<'_>) -> Vec<(String, SlotStanding)> {
    let empty: [ProgressRow; 0] = [];
    let list = input.rows.unwrap_or(&empty);
    let d_fails = input.d_fails;
    let is_slot_code = |code: &str| input.slots.iter().any(|s| fills_slot(&s.code, code));
    let substitutes: Vec<&ProgressRow> = list
        .iter()
        .filter(|r| r.course.kind == CourseKind::Required && !is_slot_code(&r.course.code))
        .collect();
    let mut claimed: HashSet<String> = HashSet::new();
    let mut guessed: HashSet<String> = HashSet::new();
    let plain = |status, grade: Option<String>, via| SlotStanding {
        status,
        grade,
        via,
        fix: None,
        six_left: false,
        guessed: false,
        what_if: None,
    };
    let graded: HashMap<&str, (&str, &str)> = input
        .graded
        .iter()
        .map(|(c, n, g)| (c.as_str(), (n.as_str(), g.as_str())))
        .collect();

    // A course the Student took, wherever it is: this term, SIX's progress, the transcript.
    let taken = |code: &str| -> Option<(StandingStatus, Option<String>, String)> {
        if let Some((_, name)) = input.this_term.iter().find(|(c, _)| c == code) {
            return Some((StandingStatus::InProgress, None, name.clone()));
        }
        if let Some(row) = list.iter().find(|r| r.course.code == code) {
            return Some((
                row_status(&row.course, d_fails),
                row.course.grade.clone(),
                row.course.name.clone(),
            ));
        }
        graded.get(code).map(|(name, grade)| {
            (
                if failing_grade(Some(grade), d_fails) {
                    StandingStatus::Failed
                } else {
                    StandingStatus::Passed
                },
                Some(grade.to_string()),
                name.to_string(),
            )
        })
    };

    let mut standings: Vec<(String, Option<SlotStanding>)> = Vec::new();
    for slot in input.slots {
        let own = list.iter().find(|r| fills_slot(&slot.code, &r.course.code));
        let fix = input.fixes.get(&slot.code);
        let settled = if let Some(fix) = fix.filter(|f| {
            !matches!(
                f,
                CurriculumFix::Mine { .. } | CurriculumFix::ProgramAdds { .. }
            )
        }) {
            let six_left = own.is_some_and(|o| {
                matches!(
                    row_status(&o.course, d_fails),
                    StandingStatus::Left | StandingStatus::Failed
                )
            });
            match fix {
                CurriculumFix::CountedAs { code, .. } => {
                    claimed.insert(code.clone());
                    let course = taken(code);
                    Some(SlotStanding {
                        status: course.as_ref().map_or(StandingStatus::Done, |c| c.0),
                        grade: course.as_ref().and_then(|c| c.1.clone()),
                        via: Some(Via {
                            code: code.clone(),
                            name: course.map_or(code.clone(), |c| c.2),
                        }),
                        fix: Some(fix.clone()),
                        six_left,
                        guessed: false,
                        what_if: None,
                    })
                }
                other => Some(SlotStanding {
                    status: match other {
                        CurriculumFix::NotMine { .. } => StandingStatus::NotMine,
                        _ => StandingStatus::Done,
                    },
                    grade: None,
                    via: None,
                    fix: Some(other.clone()),
                    six_left,
                    guessed: false,
                    what_if: None,
                }),
            }
        } else if let Some(own) = own {
            Some(plain(
                row_status(&own.course, d_fails),
                own.course.grade.clone(),
                (own.course.code != slot.code).then(|| Via {
                    code: own.course.code.clone(),
                    name: own.course.name.clone(),
                }),
            ))
        } else {
            let mine = input
                .this_term
                .iter()
                .map(|(c, _)| c.as_str())
                .chain(input.graded.iter().map(|(c, _, _)| c.as_str()))
                .find(|code| fills_slot(&slot.code, code));
            let course = mine.and_then(&taken);
            if let (Some(mine), Some(course)) = (mine, course) {
                Some(plain(
                    course.0,
                    course.1,
                    (mine != slot.code).then(|| Via {
                        code: mine.to_string(),
                        name: course.2,
                    }),
                ))
            } else {
                let mut found = None;
                for code in equivalents_of(&slot.code) {
                    if let Some(older) = taken(code) {
                        claimed.insert(code.to_string());
                        found = Some(plain(
                            older.0,
                            older.1,
                            Some(Via {
                                code: code.to_string(),
                                name: older.2,
                            }),
                        ));
                        break;
                    }
                }
                found
            }
        };
        standings.push((slot.code.clone(), settled));
    }

    // Then guesses by name for the rest.
    for (i, slot) in input.slots.iter().enumerate() {
        if standings[i].1.is_some() {
            continue;
        }
        let mut best: Option<(&ProgressRow, f64)> = None;
        for r in &substitutes {
            if claimed.contains(&r.course.code) {
                continue;
            }
            let m = name_match(&slot.name, &r.course.name);
            if m == 0 {
                continue;
            }
            let score = m as f64
                + if r.semester == slot.semester {
                    2.0
                } else {
                    0.0
                }
                - if guessed.contains(&r.course.code) {
                    0.5
                } else {
                    0.0
                };
            if best.is_none_or(|(_, b)| score > b) {
                best = Some((r, score));
            }
        }
        let standing = match best {
            Some((r, _)) => {
                guessed.insert(r.course.code.clone());
                SlotStanding {
                    guessed: true,
                    ..plain(
                        row_status(&r.course, d_fails),
                        r.course.grade.clone(),
                        Some(Via {
                            code: r.course.code.clone(),
                            name: r.course.name.clone(),
                        }),
                    )
                }
            }
            None => plain(
                if input.rows.is_some() {
                    StandingStatus::Unlisted
                } else {
                    StandingStatus::Left
                },
                None,
                None,
            ),
        };
        standings[i].1 = Some(standing);
    }

    // The Student's word where SIX's record has nothing better.
    let mut out: Vec<(String, SlotStanding)> = standings
        .into_iter()
        .map(|(c, s)| (c, s.expect("every slot is settled or guessed")))
        .collect();
    for (code, standing) in out.iter_mut() {
        let fix = input.fixes.get(code);
        if is_fix(fix, "mine") && standing.status == StandingStatus::Unlisted {
            standing.status = StandingStatus::Left;
            standing.fix = fix.cloned();
        }
        if is_fix(fix, "program-adds")
            && matches!(
                standing.status,
                StandingStatus::Left | StandingStatus::Failed | StandingStatus::Unlisted
            )
        {
            let six_left = standing.status != StandingStatus::Unlisted;
            *standing = SlotStanding {
                status: StandingStatus::ProgramAdds,
                grade: None,
                via: None,
                fix: fix.cloned(),
                six_left,
                guessed: false,
                what_if: standing.what_if,
            };
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_names_only_when_every_word_of_the_shorter_one_is_shared() {
        assert_eq!(name_match("Olah Raga", "Olahraga"), 0);
        assert_eq!(name_match("Pancasila", "Pancasila dan Kewarganegaraan"), 1);
        assert_eq!(name_match("Agama dan Etika", "Agama Islam"), 0);
        assert_eq!(name_match("Bahasa Indonesia", "Tata Tulis Karya Ilmiah"), 0);
    }

    #[test]
    fn a_wildcard_slot_takes_any_digit_in_its_place() {
        assert!(fills_slot("WI201X", "WI2011"));
        assert!(!fills_slot("WI201X", "WI2021"));
        assert!(!fills_slot("WI201X", "WI201"));
        assert!(fills_slot("II4090", "II4090"));
    }
}
