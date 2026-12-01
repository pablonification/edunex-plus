//! This term's courses as the Student sees them (`src/core/term-courses.ts`): SIX is the truth for enrollment
//! once SIX is connected, Edunex adds its course pages, joined by code, class and term. One name per course in
//! both languages: the official one (SIX's, else ITB's catalog's), else its Edunex page's. When SIX's list may be
//! missing a course (a row it couldn't read), this term's Edunex courses SIX doesn't list stay (ADR 0012).

use crate::models::{
    Course, CourseCatalog, CourseEdunex, SixCourse, SixCourseAttendance, SixStudent, SkippedRow,
    SourceStatus,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub struct TermCourse {
    pub code: String,
    pub class_no: Option<String>,
    pub name: String,
    /// From SIX; None until SIX is connected.
    pub sks: Option<f64>,
    pub attendance: Option<SixCourseAttendance>,
    /// The Edunex course pages, when the course has them.
    pub edunex: Option<CourseEdunex>,
    pub in_six: bool,
    /// Its name is the official one (SIX's or ITB's catalog's), not Edunex's.
    pub official: bool,
}

impl TermCourse {
    /// The TS shape (`TermCourseBase`).
    pub fn to_json(&self) -> Value {
        json!({
            "code": self.code,
            "classNo": self.class_no,
            "name": self.name,
            "sks": self.sks,
            "attendance": self.attendance,
            "edunex": self.edunex,
            "inSix": self.in_six,
            "official": self.official,
        })
    }
}

/// SIX's list of this term's courses. `courses` None: it won't come until SIX's page reads again (its table
/// changed before it was ever read). `incomplete`: it left out a row it couldn't tell the course of.
#[derive(Debug, Clone, PartialEq)]
pub struct SixList {
    pub term: String,
    pub courses: Option<Vec<SixCourse>>,
    pub incomplete: bool,
}

/// SIX's term code ("2026-1"): SIX's once connected, else Edunex's.
pub fn term_of(student: Option<&SixStudent>, edunex: Option<&[Course]>) -> Option<String> {
    student
        .map(|s| s.term.clone())
        .or_else(|| edunex.and_then(|e| e.first()).map(|c| c.term.clone()))
}

/// SIX's course list left out a row it couldn't tell the course of: it may be missing a course.
pub fn six_list_incomplete(skipped: Option<&BTreeMap<String, Vec<SkippedRow>>>) -> bool {
    skipped
        .and_then(|s| s.get("six.courses"))
        .is_some_and(|rows| rows.iter().any(|r| r.blank != Some(true)))
}

/// SIX's list, from what SIX has: None before the Student is known and while the course list is on its way.
pub fn six_list(
    student: Option<&SixStudent>,
    courses: Option<&[SixCourse]>,
    skipped: Option<&BTreeMap<String, Vec<SkippedRow>>>,
    status: Option<&SourceStatus>,
) -> Option<SixList> {
    let student = student?;
    if let Some(courses) = courses {
        return Some(SixList {
            term: student.term.clone(),
            courses: Some(courses.to_vec()),
            incomplete: six_list_incomplete(skipped),
        });
    }
    let changed = status
        .and_then(|s| s.changed_pages.as_ref())
        .is_some_and(|pages| {
            pages
                .iter()
                .any(|p| p.datasets.iter().any(|d| d == "six.courses"))
        });
    changed.then(|| SixList {
        term: student.term.clone(),
        courses: None,
        incomplete: false,
    })
}

pub fn term_courses(
    edunex: Option<&[Course]>,
    catalog: Option<&CourseCatalog>,
    six: Option<&SixList>,
) -> Option<Vec<TermCourse>> {
    let official: HashMap<&str, &str> = catalog
        .map(|c| {
            c.courses
                .iter()
                .map(|c| (c.code.as_str(), c.name.as_str()))
                .collect()
        })
        .unwrap_or_default();
    let from_edunex = |course: &Course| TermCourse {
        code: course.code.clone(),
        class_no: course.class_no.clone(),
        name: official
            .get(course.code.as_str())
            .map_or_else(|| course.name.clone(), |n| n.to_string()),
        sks: None,
        attendance: None,
        edunex: Some(course.edunex.clone()),
        in_six: false,
        official: official.contains_key(course.code.as_str()),
    };
    let Some(six) = six else {
        return edunex.map(|e| e.iter().map(from_edunex).collect());
    };
    let same_term: Vec<&Course> = edunex
        .unwrap_or(&[])
        .iter()
        .filter(|c| c.term == six.term)
        .collect();
    let Some(six_courses) = &six.courses else {
        return Some(same_term.into_iter().map(from_edunex).collect());
    };
    let key = |code: &str, class_no: Option<&str>| format!("{code}|{}", class_no.unwrap_or(""));
    // A Map keeps the last course for a repeated key, as `new Map(entries)` does.
    let mut by_class: HashMap<String, &Course> = HashMap::new();
    for course in &same_term {
        by_class.insert(key(&course.code, course.class_no.as_deref()), course);
    }
    let mut listed: Vec<TermCourse> = six_courses
        .iter()
        .map(|course| {
            let found = by_class
                .get(&key(&course.code, course.class_no.as_deref()))
                .copied()
                .or_else(|| same_term.iter().find(|e| e.code == course.code).copied());
            TermCourse {
                code: course.code.clone(),
                class_no: course.class_no.clone(),
                name: course.name.clone(),
                sks: course.sks,
                attendance: course.attendance.clone(),
                edunex: found.map(|c| c.edunex.clone()),
                in_six: true,
                official: true,
            }
        })
        .collect();
    if six.incomplete {
        listed.extend(
            lost_from_six(&same_term, six_courses)
                .into_iter()
                .map(from_edunex),
        );
    }
    Some(listed)
}

/// This term's Edunex courses that SIX's list doesn't name, one per code.
pub fn lost_from_six<'a>(same_term: &[&'a Course], six: &[SixCourse]) -> Vec<&'a Course> {
    let named: HashSet<&str> = six.iter().map(|c| c.code.as_str()).collect();
    let mut seen = HashSet::new();
    same_term
        .iter()
        .filter(|c| !named.contains(c.code.as_str()) && seen.insert(c.code.clone()))
        .copied()
        .collect()
}
