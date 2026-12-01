//! Exams merged per course and kind (`core/exams.ts` `mergeExams`), as far as the exam alerts read them:
//! SIX's exam sessions and Edunex's exams. Copied until `crates/core` has them.

use super::attendance::by_start;
use edunex_core::attendance::is_exam_activity;
use edunex_core::js::{locale_compare, sort_by};
use super::time::wib_day;
use crate::alerts::data::Keyed;
use edunex_core::models::{ClassSession, EdunexExam};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExamKind {
    Uts,
    Uas,
    Kuis,
    Ujian,
}

impl ExamKind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Uts => "UTS",
            Self::Uas => "UAS",
            Self::Kuis => "KUIS",
            Self::Ujian => "UJIAN",
        }
    }
    fn order(self) -> i32 {
        match self {
            Self::Kuis => 0,
            Self::Uts => 1,
            Self::Ujian => 2,
            Self::Uas => 3,
        }
    }
    /// A course has one UTS and one UAS; quizzes and other exams come many to a course.
    fn one_each(self) -> bool {
        matches!(self, Self::Uts | Self::Uas)
    }
}

static KIND: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?-u:\b)(UTS|UAS|Midex|Finex|Kuis|Quiz|Ujian|Exam)(?-u:\b)").unwrap()
});

/// The exam a name speaks of, or None when it isn't one.
pub fn exam_kind(text: Option<&str>) -> Option<ExamKind> {
    let word = KIND.captures(text?)?[1].to_uppercase();
    Some(match word.as_str() {
        "MIDEX" | "UTS" => ExamKind::Uts,
        "FINEX" | "UAS" => ExamKind::Uas,
        "QUIZ" | "KUIS" => ExamKind::Kuis,
        _ => ExamKind::Ujian,
    })
}

/// One exam (`Exam`): its id, course, kind and the sittings the alerts read.
#[derive(Debug, Clone)]
pub struct Exam<'a> {
    pub id: String,
    pub course_code: String,
    pub kind: ExamKind,
    pub six: Vec<&'a ClassSession>,
    pub edunex: Vec<&'a EdunexExam>,
    at: Option<f64>,
}

/// `mergeExams({ schedule, edunexExams, now: 0 })`.
pub fn merge_exams<'a>(
    schedule: Option<&'a [ClassSession]>,
    edunex_exams: Option<&'a Keyed<Vec<EdunexExam>>>,
) -> Vec<Exam<'a>> {
    let mut order: Vec<String> = Vec::new();
    let mut exams: HashMap<String, Exam<'a>> = HashMap::new();
    let mut six_days: HashMap<String, String> = HashMap::new();
    let mut entry =
        |exams: &mut HashMap<String, Exam<'a>>, id: String, code: &str, kind: ExamKind| -> String {
            if !exams.contains_key(&id) {
                order.push(id.clone());
                exams.insert(
                    id.clone(),
                    Exam {
                        id: id.clone(),
                        course_code: code.to_string(),
                        kind,
                        six: Vec::new(),
                        edunex: Vec::new(),
                        at: None,
                    },
                );
            }
            id
        };
    let day_of =
        |code: &str, kind: ExamKind, at: f64| format!("{code}|{}|{}", kind.word(), wib_day(at));

    let mut sessions: Vec<&ClassSession> = schedule.unwrap_or(&[]).iter().collect();
    sort_by(&mut sessions, &by_start);
    for session in sessions {
        if !is_exam_activity(&session.activity) {
            continue;
        }
        let code = &session.course_code;
        let kind = exam_kind(Some(&session.activity)).unwrap_or(ExamKind::Ujian);
        if kind.one_each() {
            let id = entry(&mut exams, format!("{code}-{}", kind.word()), code, kind);
            exams.get_mut(&id).unwrap().six.push(session);
            continue;
        }
        let day = day_of(code, kind, session.start);
        let id = match six_days.get(&day) {
            Some(id) => id.clone(),
            None => entry(
                &mut exams,
                format!("{code}-{}-s{}", kind.word(), session.id),
                code,
                kind,
            ),
        };
        six_days.insert(day, id.clone());
        exams.get_mut(&id).unwrap().six.push(session);
    }
    for (code, list) in edunex_exams.into_iter().flat_map(|e| e.iter()) {
        for item in list {
            let kind = exam_kind(item.title.as_deref()).unwrap_or(ExamKind::Ujian);
            let twin = match (kind.one_each(), item.start) {
                (false, Some(start)) => six_days.get(&day_of(code, kind, start)).cloned(),
                _ => None,
            };
            let id = if kind.one_each() {
                entry(&mut exams, format!("{code}-{}", kind.word()), code, kind)
            } else if let Some(twin) = twin.filter(|id| exams[id].edunex.is_empty()) {
                twin
            } else {
                entry(
                    &mut exams,
                    format!("{code}-{}-e{}", kind.word(), item.id),
                    code,
                    kind,
                )
            };
            exams.get_mut(&id).unwrap().edunex.push(item);
        }
    }
    let mut out: Vec<Exam<'a>> = order.iter().filter_map(|id| exams.remove(id)).collect();
    for exam in &mut out {
        sort_by(&mut exam.six, &by_start);
        let times: Vec<f64> = exam
            .six
            .iter()
            .map(|s| s.start)
            .chain(exam.edunex.iter().filter_map(|e| e.start))
            .collect();
        exam.at = times.iter().copied().reduce(f64::min);
    }
    sort_by(&mut out, &|a: &Exam, b: &Exam| {
        let (x, y) = (a.at.unwrap_or(f64::INFINITY), b.at.unwrap_or(f64::INFINITY));
        // Infinity − Infinity is NaN in JS: falsy, so the next key decides.
        let by_at = if x == y {
            Ordering::Equal
        } else {
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        };
        by_at
            .then_with(|| a.kind.order().cmp(&b.kind.order()))
            .then_with(|| locale_compare(&a.course_code, &b.course_code))
    });
    out
}
