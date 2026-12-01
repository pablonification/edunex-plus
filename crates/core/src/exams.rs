//! Exams in one place (`src/core/exams.ts`): SIX's exam sessions, Edunex's exams, Edunex's take-home UTS and
//! UAS Tasks, exams named in the course outline, and ITB's exam weeks, merged per course and exam (one
//! "DK4073 UTS" however many systems list it). Two sittings on different days disagree; a sitting in SIX and
//! a take-home due a week later are two parts, not a conflict.

use crate::attendance::is_exam_activity;
use crate::json::js_cmp;
use crate::models::{
    AcademicCalendar, CalendarEvent, CalendarKind, ClassSession, CourseOutline, EdunexExam,
    ExamMark, Task, TaskKind, TaskStatus,
};
use crate::tasks::{is_open_status, task_status};
use crate::wib::{day_start, wib_day};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 24.0 * HOUR;
/// An Edunex exam open longer than this runs out when it closes, like a deadline; a shorter one is sat at its start.
pub const WINDOW_AS_DEADLINE: f64 = 24.0 * HOUR;
/// An exam week this close is worth looking ahead to.
pub const PERIOD_NEAR: f64 = 14.0 * DAY;

/// UTS and UAS keep ITB's words; quizzes and other exams are told apart from them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExamKind {
    Uts,
    Uas,
    Kuis,
    Ujian,
}

impl ExamKind {
    /// As written in an exam's id and `exam.kind.<KIND>`.
    pub fn name(self) -> &'static str {
        match self {
            ExamKind::Uts => "UTS",
            ExamKind::Uas => "UAS",
            ExamKind::Kuis => "KUIS",
            ExamKind::Ujian => "UJIAN",
        }
    }

    fn order(self) -> u8 {
        match self {
            ExamKind::Kuis => 0,
            ExamKind::Uts => 1,
            ExamKind::Ujian => 2,
            ExamKind::Uas => 3,
        }
    }

    /// A course has one UTS and one UAS; quizzes and other exams come many to a course.
    pub fn one_each(self) -> bool {
        matches!(self, ExamKind::Uts | ExamKind::Uas)
    }
}

/// The exam a name speaks of, or None when it isn't one.
pub fn exam_kind(text: Option<&str>) -> Option<ExamKind> {
    static WORD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?-u:\b)(UTS|UAS|Midex|Finex|Kuis|Quiz|Ujian|Exam)(?-u:\b)").unwrap()
    });
    let found = WORD.captures(text?)?[1].to_uppercase();
    Some(match found.as_str() {
        "MIDEX" | "UTS" => ExamKind::Uts,
        "FINEX" | "UAS" => ExamKind::Uas,
        "QUIZ" | "KUIS" => ExamKind::Kuis,
        _ => ExamKind::Ujian,
    })
}

/// Why a Task is an exam's take-home: Edunex files it under UTS or UAS, or its name starts with the exam's word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TakeHomeBy {
    Edunex,
    /// The start as written: "UTS", "Take-home UAS", "Midex".
    Name(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeHome {
    pub kind: ExamKind,
    pub by: TakeHomeBy,
}

/// The exam a Task is the take-home of (`takeHomeOf`).
pub fn take_home_of(task: &Task) -> Option<TakeHome> {
    static NAMES_EXAM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)^[\s\[({"'“‘]*(?:take[\s-]?home\s*[:–-]?\s*)?(UTS|UAS|Midex|Finex|Ujian\s+Tengah\s+Semester|Ujian\s+Akhir\s+Semester)(?-u:\b)"#).unwrap()
    });
    static ABOUT_EXAM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^[\s:(\[–-]*(pra|pre|kisi|latihan|pembahasan|review|remedial|persiapan|simulasi|contoh|practice|mock)(?-u:\b)").unwrap()
    });
    static MID: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(UTS|Midex|Ujian\s+Tengah)").unwrap());
    static LEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^[\s\[({"'“‘]+"#).unwrap());
    match task.kind {
        TaskKind::Uts => {
            return Some(TakeHome {
                kind: ExamKind::Uts,
                by: TakeHomeBy::Edunex,
            });
        }
        TaskKind::Uas => {
            return Some(TakeHome {
                kind: ExamKind::Uas,
                by: TakeHomeBy::Edunex,
            });
        }
        TaskKind::Task => {}
    }
    let found = NAMES_EXAM.captures(&task.title)?;
    let whole = found.get(0)?;
    if ABOUT_EXAM.is_match(&task.title[whole.end()..]) {
        return None;
    }
    let kind = if MID.is_match(&found[1]) {
        ExamKind::Uts
    } else {
        ExamKind::Uas
    };
    Some(TakeHome {
        kind,
        by: TakeHomeBy::Name(LEAD.replace(whole.as_str(), "").into_owned()),
    })
}

pub fn take_home_kind(task: &Task) -> Option<ExamKind> {
    take_home_of(task).map(|t| t.kind)
}

/// A deadline on one of these days: its own, or the day before for one just past midnight.
pub fn due_on(at: f64, days: &HashSet<String>) -> bool {
    days.contains(&wib_day(at)) || days.contains(&wib_day(at - 3.0 * HOUR))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Exam {
    /// The route's examId: "DK4073-UTS"; a quiz carries its first item's id ("PL3002-KUIS-s2194370").
    pub id: String,
    pub course_code: String,
    pub kind: ExamKind,
    pub six: Vec<ClassSession>,
    pub edunex: Vec<EdunexExam>,
    pub tasks: Vec<Task>,
    pub in_outline: bool,
    pub week: Option<CalendarEvent>,
    pub at: Option<f64>,
    pub disagree: bool,
    pub take_home_apart: Option<f64>,
}

#[derive(Default)]
pub struct ExamSources<'a> {
    pub schedule: Option<&'a [ClassSession]>,
    pub edunex_exams: Option<&'a BTreeMap<String, Vec<EdunexExam>>>,
    pub tasks: Option<&'a [Task]>,
    pub outline: Option<&'a BTreeMap<String, CourseOutline>>,
    pub calendar: Option<&'a AcademicCalendar>,
    pub term: Option<&'a str>,
    pub courses: Option<&'a [String]>,
    pub now: f64,
}

/// ITB's exam week of a kind for the term, else the next one still to end.
pub fn exam_week(
    calendar: Option<&AcademicCalendar>,
    kind: ExamKind,
    term: Option<&str>,
    now: f64,
) -> Option<CalendarEvent> {
    let wanted = match kind {
        ExamKind::Uts => CalendarKind::Uts,
        ExamKind::Uas => CalendarKind::Uas,
        _ => return None,
    };
    let weeks: Vec<&CalendarEvent> = calendar
        .map(|c| c.events.iter().filter(|e| e.kind == wanted).collect())
        .unwrap_or_default();
    if let Some(term) = term
        && let Some(week) = weeks.iter().find(|e| e.term.as_deref() == Some(term))
    {
        return Some((*week).clone());
    }
    weeks
        .iter()
        .filter(|e| e.end > now)
        .min_by(|a, b| a.start.total_cmp(&b.start))
        .map(|e| (*e).clone())
}

/// Every exam of the term, dated ones first by date, then the rest in exam order (`mergeExams`).
pub fn merge_exams(sources: &ExamSources) -> Vec<Exam> {
    let mut order: Vec<String> = Vec::new();
    let mut exams: HashMap<String, Exam> = HashMap::new();
    let mut six_days: HashMap<String, String> = HashMap::new();
    let keep = |code: &str| sources.courses.is_none_or(|c| c.iter().any(|x| x == code));
    let mut entry = |exams: &mut HashMap<String, Exam>, id: String, code: &str, kind: ExamKind| {
        if !exams.contains_key(&id) {
            order.push(id.clone());
            exams.insert(
                id.clone(),
                Exam {
                    id: id.clone(),
                    course_code: code.into(),
                    kind,
                    six: vec![],
                    edunex: vec![],
                    tasks: vec![],
                    in_outline: false,
                    week: None,
                    at: None,
                    disagree: false,
                    take_home_apart: None,
                },
            );
        }
        id
    };
    let day_of =
        |code: &str, kind: ExamKind, at: f64| format!("{code}|{}|{}", kind.name(), wib_day(at));

    let mut schedule: Vec<&ClassSession> = sources.schedule.unwrap_or_default().iter().collect();
    schedule.sort_by(|a, b| a.start.total_cmp(&b.start));
    for session in schedule {
        if !is_exam_activity(&session.activity) {
            continue;
        }
        let code = session.course_code.as_str();
        let kind = exam_kind(Some(&session.activity)).unwrap_or(ExamKind::Ujian);
        let id = if kind.one_each() {
            entry(&mut exams, format!("{code}-{}", kind.name()), code, kind)
        } else {
            let day = day_of(code, kind, session.start);
            let id = match six_days.get(&day) {
                Some(id) => id.clone(),
                None => entry(
                    &mut exams,
                    format!("{code}-{}-s{}", kind.name(), session.id),
                    code,
                    kind,
                ),
            };
            six_days.insert(day, id.clone());
            id
        };
        exams.get_mut(&id).unwrap().six.push(session.clone());
    }
    for (code, list) in sources.edunex_exams.into_iter().flatten() {
        if !keep(code) {
            continue;
        }
        for item in list {
            let kind = exam_kind(item.title.as_deref()).unwrap_or(ExamKind::Ujian);
            let id = if kind.one_each() {
                entry(&mut exams, format!("{code}-{}", kind.name()), code, kind)
            } else {
                let twin = item
                    .start
                    .and_then(|start| six_days.get(&day_of(code, kind, start)))
                    .filter(|id| exams[*id].edunex.is_empty())
                    .cloned();
                match twin {
                    Some(id) => id,
                    None => entry(
                        &mut exams,
                        format!("{code}-{}-e{}", kind.name(), item.id),
                        code,
                        kind,
                    ),
                }
            };
            exams.get_mut(&id).unwrap().edunex.push(item.clone());
        }
    }
    for task in sources.tasks.unwrap_or_default() {
        if !keep(&task.course_code) {
            continue;
        }
        if let Some(kind) = take_home_kind(task) {
            let id = entry(
                &mut exams,
                format!("{}-{}", task.course_code, kind.name()),
                &task.course_code,
                kind,
            );
            exams.get_mut(&id).unwrap().tasks.push(task.clone());
        }
    }
    for (code, outline) in sources.outline.into_iter().flatten() {
        if !keep(code) {
            continue;
        }
        for module in &outline.modules {
            if let Some(kind @ (ExamKind::Uts | ExamKind::Uas)) = exam_kind(Some(&module.title)) {
                let id = entry(&mut exams, format!("{code}-{}", kind.name()), code, kind);
                exams.get_mut(&id).unwrap().in_outline = true;
            }
        }
    }

    let mut out: Vec<Exam> = order.iter().map(|id| exams.remove(id).unwrap()).collect();
    for exam in &mut out {
        exam.six.sort_by(|a, b| a.start.total_cmp(&b.start));
        exam.week = exam_week(sources.calendar, exam.kind, sources.term, sources.now);
        let days: HashSet<String> = exam.six.iter().map(|s| wib_day(s.start)).collect();
        let sittings: Vec<f64> = exam.edunex.iter().filter_map(|e| e.start).collect();
        let mut dues: Vec<f64> = exam.tasks.iter().filter_map(|t| t.due_at).collect();
        let times = exam
            .six
            .iter()
            .map(|s| s.start)
            .chain(sittings.iter().copied())
            .chain(dues.iter().copied());
        exam.at = times.reduce(f64::min);
        // A sitting is compared with sittings only: a take-home's deadline isn't the day of an exam.
        exam.disagree = !days.is_empty()
            && !sittings.is_empty()
            && !sittings.iter().any(|t| days.contains(&wib_day(*t)));
        dues.sort_by(f64::total_cmp);
        exam.take_home_apart = if days.is_empty() {
            None
        } else {
            dues.into_iter().find(|t| !due_on(*t, &days))
        };
    }
    out.sort_by(|a, b| {
        a.at.unwrap_or(f64::INFINITY)
            .total_cmp(&b.at.unwrap_or(f64::INFINITY))
            .then(a.kind.order().cmp(&b.kind.order()))
            .then(js_cmp(&a.course_code, &b.course_code))
    });
    out
}

/// The days each source gives, as `label` writes a day (`sourceDays` in exam.tsx): SIX's sittings, Edunex's
/// sittings, and the take-homes' deadlines on another day than SIX's sittings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceDays {
    pub six: String,
    pub edunex: String,
    pub due: String,
}

pub fn dated_days(exam: &Exam, label: impl Fn(f64) -> String) -> SourceDays {
    let days = |mut times: Vec<f64>| {
        times.sort_by(f64::total_cmp);
        let mut seen: Vec<String> = Vec::new();
        for at in times {
            let day = label(at);
            if !seen.contains(&day) {
                seen.push(day);
            }
        }
        seen.join(", ")
    };
    let six_days: HashSet<String> = exam.six.iter().map(|s| wib_day(s.start)).collect();
    SourceDays {
        six: days(exam.six.iter().map(|s| s.start).collect()),
        edunex: days(exam.edunex.iter().filter_map(|e| e.start).collect()),
        due: days(
            exam.tasks
                .iter()
                .filter_map(|t| t.due_at)
                .filter(|at| !due_on(*at, &six_days))
                .collect(),
        ),
    }
}

// ---------------------------------------------------------------- what's still ahead

/// When an Edunex exam is over: its end, else the end of its WIB day when Edunex gives only a start.
fn edunex_end(exam: &EdunexExam) -> f64 {
    exam.end
        .unwrap_or_else(|| day_start(&wib_day(exam.start.unwrap_or(0.0))) + DAY)
}

/// An Edunex exam open longer than a day (a quiz open for a week): it runs out when it closes.
pub fn is_exam_window(exam: &EdunexExam) -> bool {
    match (exam.start, exam.end) {
        (Some(start), Some(end)) => end - start > WINDOW_AS_DEADLINE,
        _ => false,
    }
}

/// What a "Mark as done" is kept by: Edunex's own exam id, and the window it had then.
pub fn exam_mark_key(exam: &EdunexExam) -> (String, String) {
    let n = |v: Option<f64>| v.map(crate::json::number_to_string).unwrap_or_default();
    (
        format!("edunex-exam:{}", exam.id),
        format!("{}|{}", n(exam.start), n(exam.end)),
    )
}

/// The Student's mark on this window, while the window is the one they marked.
pub fn exam_mark_on<'a>(exam: &EdunexExam, marks: &'a [ExamMark]) -> Option<&'a ExamMark> {
    let (id, facts) = exam_mark_key(exam);
    marks.iter().find(|m| m.id == id && m.facts == facts)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SittingSource {
    Six,
    Edunex,
}

/// A part of an exam still ahead of the Student, at the moment it runs out (`ExamPart`).
// A take-home carries its whole Task, as the TS part does; parts are few and short-lived.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum ExamPart {
    Sitting {
        id: String,
        at: f64,
        end: Option<f64>,
        source: SittingSource,
        room: Option<String>,
        title: Option<String>,
    },
    Window {
        id: String,
        at: f64,
        /// None when Edunex gives only its close.
        opens_at: Option<f64>,
        open: bool,
        /// The Student marked it done, then Edunex moved it.
        moved: bool,
        edunex: EdunexExam,
    },
    TakeHome {
        id: String,
        at: Option<f64>,
        task: Task,
        status: TaskStatus,
    },
}

impl ExamPart {
    pub fn id(&self) -> &str {
        match self {
            ExamPart::Sitting { id, .. }
            | ExamPart::Window { id, .. }
            | ExamPart::TakeHome { id, .. } => id,
        }
    }

    pub fn at(&self) -> Option<f64> {
        match self {
            ExamPart::Sitting { at, .. } | ExamPart::Window { at, .. } => Some(*at),
            ExamPart::TakeHome { at, .. } => *at,
        }
    }
}

/// Some system gives it a day.
pub fn exam_dated(exam: &Exam) -> bool {
    !exam.six.is_empty()
        || exam
            .edunex
            .iter()
            .any(|e| e.start.is_some() || e.end.is_some())
        || !exam.tasks.is_empty()
}

/// The exam's parts still ahead, soonest first (a take-home with no deadline last).
pub fn exam_parts(exam: &Exam, now: f64, marks: &[ExamMark]) -> Vec<ExamPart> {
    let mut parts = Vec::new();
    for session in &exam.six {
        if session.end > now {
            parts.push(ExamPart::Sitting {
                id: format!("six:{}", session.id),
                at: session.start,
                end: Some(session.end),
                source: SittingSource::Six,
                room: session.room.clone(),
                title: None,
            });
        }
    }
    let six_days: HashSet<String> = exam.six.iter().map(|s| wib_day(s.start)).collect();
    for item in &exam.edunex {
        let Some(start) = item.start else {
            if let Some(end) = item.end
                && end > now
            {
                parts.push(ExamPart::Window {
                    id: format!("edunex:{}", item.id),
                    at: end,
                    opens_at: None,
                    open: true,
                    moved: false,
                    edunex: item.clone(),
                });
            }
            continue;
        };
        if edunex_end(item) <= now {
            continue;
        }
        if !is_exam_window(item) {
            if six_days.contains(&wib_day(start)) {
                continue;
            }
            parts.push(ExamPart::Sitting {
                id: format!("edunex:{}", item.id),
                at: start,
                end: item.end,
                source: SittingSource::Edunex,
                room: None,
                title: item.title.clone(),
            });
            continue;
        }
        if exam_mark_on(item, marks).is_some() {
            continue;
        }
        let key = exam_mark_key(item).0;
        parts.push(ExamPart::Window {
            id: format!("edunex:{}", item.id),
            at: edunex_end(item),
            opens_at: Some(start),
            open: start <= now,
            moved: marks.iter().any(|m| m.id == key),
            edunex: item.clone(),
        });
    }
    for task in &exam.tasks {
        let status = task_status(task, now);
        if is_open_status(status) {
            parts.push(ExamPart::TakeHome {
                id: format!("task:{}", crate::json::number_to_string(task.id)),
                at: task.due_at,
                task: task.clone(),
                status,
            });
        }
    }
    parts.sort_by(|a, b| {
        a.at()
            .unwrap_or(f64::MAX)
            .total_cmp(&b.at().unwrap_or(f64::MAX))
    });
    parts
}

/// Still ahead of the Student while some part of it is; an undated exam until its week ends (always, with no week).
pub fn exam_ahead(exam: &Exam, now: f64, marks: &[ExamMark]) -> bool {
    if !exam_dated(exam) {
        return exam.week.as_ref().is_none_or(|w| w.end > now);
    }
    !exam_parts(exam, now, marks).is_empty()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::js;
    use crate::models::CourseModule;
    use crate::tasks::tests::a_task;

    pub fn wib(iso: &str) -> f64 {
        let n = |r: std::ops::Range<usize>| js::number(&iso[r]);
        js::date_utc(
            n(0..4),
            n(5..7) - 1.0,
            n(8..10),
            n(11..13),
            n(14..16),
            n(17..19),
        ) - 7.0 * HOUR
    }

    pub fn six_session(id: &str, code: &str, iso: &str, activity: &str) -> ClassSession {
        ClassSession {
            id: id.into(),
            course_code: code.into(),
            course_name: code.into(),
            start: wib(iso),
            end: wib(iso) + 2.0 * HOUR,
            activity: activity.into(),
            room: Some("TVST C".into()),
            no_meeting: None,
        }
    }

    pub fn week(kind: CalendarKind, first: &str, last: &str) -> CalendarEvent {
        CalendarEvent {
            id: if kind == CalendarKind::Uts {
                "uts"
            } else {
                "uas"
            }
            .into(),
            title: "Masa Ujian".into(),
            kind,
            term: Some("2026-1".into()),
            start: wib(&format!("{first}T00:00:00")),
            end: wib(&format!("{last}T00:00:00")) + DAY,
            all_day: true,
            first_day: first.into(),
            last_day: last.into(),
        }
    }

    pub fn calendar() -> AcademicCalendar {
        AcademicCalendar {
            checked_at: 0.0,
            events: vec![
                week(CalendarKind::Uts, "2026-10-12", "2026-10-16"),
                week(CalendarKind::Uas, "2026-12-07", "2026-12-22"),
            ],
        }
    }

    pub fn outline(titles: &[&str]) -> CourseOutline {
        CourseOutline {
            lecturer: None,
            credits: None,
            program: None,
            modules: titles
                .iter()
                .enumerate()
                .map(|(i, t)| CourseModule {
                    id: i as f64 + 1.0,
                    course_id: 95059.0,
                    title: (*t).into(),
                    posted_at: None,
                    number: None,
                })
                .collect(),
            unopened: None,
            grade: None,
        }
    }

    pub fn take_home() -> Task {
        let mut t = a_task(117764.0, "DK4073", "UTS Markom");
        t.kind = TaskKind::Uts;
        t.due_at = Some(wib("2026-10-22T23:50:00"));
        t
    }

    pub fn quiz(id: &str, title: &str, start: Option<f64>, end: Option<f64>) -> EdunexExam {
        EdunexExam {
            id: id.into(),
            course_id: 93409.0,
            title: Some(title.into()),
            start,
            end,
        }
    }

    #[test]
    fn a_sitting_in_six_and_a_take_home_due_a_week_later_are_one_exam_in_two_parts() {
        let schedule = [six_session("1", "DK4073", "2026-10-15T11:00:00", "UTS")];
        let tasks = [take_home()];
        let cal = calendar();
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            tasks: Some(&tasks),
            calendar: Some(&cal),
            term: Some("2026-1"),
            now: wib("2026-10-08T08:00:00"),
            ..Default::default()
        });
        assert_eq!(exams.len(), 1);
        let exam = &exams[0];
        assert_eq!(exam.id, "DK4073-UTS");
        assert!(!exam.disagree);
        assert_eq!(exam.take_home_apart, Some(wib("2026-10-22T23:50:00")));
        assert_eq!(exam.at, Some(wib("2026-10-15T11:00:00")));
        assert_eq!(
            exam.week.as_ref().map(|w| w.first_day.as_str()),
            Some("2026-10-12")
        );
    }

    #[test]
    fn a_take_home_due_on_the_sittings_day_or_at_its_midnight_is_no_second_part() {
        let schedule = [six_session("1", "DK4073", "2026-10-15T11:00:00", "UTS")];
        let mut t = take_home();
        t.due_at = Some(wib("2026-10-16T00:00:00"));
        let tasks = [t];
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            tasks: Some(&tasks),
            now: 0.0,
            ..Default::default()
        });
        assert_eq!(exams[0].take_home_apart, None);
    }

    #[test]
    fn two_sittings_on_different_days_disagree_on_the_same_day_agree() {
        let schedule = [six_session("1", "DK4073", "2026-10-15T11:00:00", "UTS")];
        let other = BTreeMap::from([(
            "DK4073".to_string(),
            vec![quiz(
                "7",
                "UTS Markom",
                Some(wib("2026-10-16T09:00:00")),
                Some(wib("2026-10-16T11:00:00")),
            )],
        )]);
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            edunex_exams: Some(&other),
            now: 0.0,
            ..Default::default()
        });
        assert!(exams[0].disagree);
        let same = BTreeMap::from([(
            "DK4073".to_string(),
            vec![quiz(
                "7",
                "UTS Markom",
                Some(wib("2026-10-15T11:00:00")),
                Some(wib("2026-10-15T13:00:00")),
            )],
        )]);
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            edunex_exams: Some(&same),
            now: 0.0,
            ..Default::default()
        });
        assert!(!exams[0].disagree);
    }

    #[test]
    fn an_exam_only_in_the_outline_has_no_date_itbs_week_and_comes_after_the_dated_ones() {
        let schedule = [six_session("1", "DK4073", "2026-10-15T11:00:00", "UTS")];
        let outlines = BTreeMap::from([(
            "PL3032".to_string(),
            outline(&["Pengantar", "Midex/UTS", "Finex/UAS"]),
        )]);
        let cal = calendar();
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            outline: Some(&outlines),
            calendar: Some(&cal),
            term: Some("2026-1"),
            now: wib("2026-10-08T08:00:00"),
            ..Default::default()
        });
        let ids: Vec<&str> = exams.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["DK4073-UTS", "PL3032-UTS", "PL3032-UAS"]);
        assert!(exams[1].in_outline && exams[1].at.is_none());
        assert_eq!(
            exams[2].week.as_ref().map(|w| w.first_day.as_str()),
            Some("2026-12-07")
        );
    }

    #[test]
    fn quizzes_stay_apart_joined_across_six_and_edunex_only_on_the_same_day() {
        let schedule = [
            six_session("10", "PL3002", "2026-10-20T08:00:00", "Kuis"),
            six_session("11", "PL3002", "2026-10-27T08:00:00", "Kuis"),
        ];
        let edunex = BTreeMap::from([(
            "PL3002".to_string(),
            vec![
                quiz("5", "Kuis 1", Some(wib("2026-10-20T08:30:00")), None),
                quiz("6", "Kuis 3", Some(wib("2026-11-03T08:30:00")), None),
            ],
        )]);
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            edunex_exams: Some(&edunex),
            now: 0.0,
            ..Default::default()
        });
        let ids: Vec<&str> = exams.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            ["PL3002-KUIS-s10", "PL3002-KUIS-s11", "PL3002-KUIS-e6"]
        );
        assert_eq!(exams[0].edunex.len(), 1);
    }

    #[test]
    fn leaves_out_edunex_items_of_courses_not_taken_this_term() {
        let tasks = [take_home()];
        let courses = ["PL3002".to_string()];
        let exams = merge_exams(&ExamSources {
            tasks: Some(&tasks),
            courses: Some(&courses),
            now: 0.0,
            ..Default::default()
        });
        assert!(exams.is_empty());
    }

    #[test]
    fn an_exam_is_behind_the_student_once_every_part_is() {
        let schedule = [six_session("1", "DK4073", "2026-10-15T11:00:00", "UTS")];
        let cal = calendar();
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            calendar: Some(&cal),
            term: Some("2026-1"),
            now: 0.0,
            ..Default::default()
        });
        assert!(exam_ahead(&exams[0], wib("2026-10-15T12:00:00"), &[]));
        assert!(!exam_ahead(&exams[0], wib("2026-10-15T13:30:00"), &[]));
        // Week only: until its week ends; no week: always.
        let outlines = BTreeMap::from([("PL3032".to_string(), outline(&["UTS"]))]);
        let undated = merge_exams(&ExamSources {
            outline: Some(&outlines),
            calendar: Some(&cal),
            term: Some("2026-1"),
            now: 0.0,
            ..Default::default()
        });
        assert!(exam_ahead(&undated[0], wib("2026-10-16T20:00:00"), &[]));
        assert!(!exam_ahead(&undated[0], wib("2026-10-17T00:30:00"), &[]));
        let no_week = merge_exams(&ExamSources {
            outline: Some(&outlines),
            now: 0.0,
            ..Default::default()
        });
        assert!(exam_ahead(&no_week[0], wib("2027-10-17T00:30:00"), &[]));
    }

    #[test]
    fn an_edunex_exam_with_only_its_start_is_behind_once_its_day_is_over() {
        let edunex = BTreeMap::from([(
            "DK4073".to_string(),
            vec![quiz("5", "Kuis", Some(wib("2026-10-21T19:00:00")), None)],
        )]);
        let exams = merge_exams(&ExamSources {
            edunex_exams: Some(&edunex),
            now: 0.0,
            ..Default::default()
        });
        assert!(exam_ahead(&exams[0], wib("2026-10-21T22:00:00"), &[]));
        assert!(!exam_ahead(&exams[0], wib("2026-10-22T00:01:00"), &[]));
    }

    #[test]
    fn which_tasks_are_take_home_exams_and_why() {
        let titled = |title: &str| take_home_of(&a_task(1.0, "X", title));
        assert_eq!(
            take_home_of(&take_home()),
            Some(TakeHome {
                kind: ExamKind::Uts,
                by: TakeHomeBy::Edunex
            })
        );
        assert_eq!(
            titled("Take-home UAS Literature Review"),
            Some(TakeHome {
                kind: ExamKind::Uas,
                by: TakeHomeBy::Name("Take-home UAS".into())
            })
        );
        assert_eq!(
            titled("Midex DK4073").map(|t| t.by),
            Some(TakeHomeBy::Name("Midex".into()))
        );
        assert_eq!(titled("Tugas Pra-UTS"), None);
        assert_eq!(titled("UTS - Pembahasan"), None);
        assert_eq!(titled("UAS Latihan"), None);
    }

    #[test]
    fn what_kind_of_exam_a_name_speaks_of() {
        assert_eq!(exam_kind(Some("Midex/UTS")), Some(ExamKind::Uts));
        assert_eq!(exam_kind(Some("Finex")), Some(ExamKind::Uas));
        assert_eq!(exam_kind(Some("Quiz 2")), Some(ExamKind::Kuis));
        assert_eq!(exam_kind(Some("Final Exam")), Some(ExamKind::Ujian));
        assert_eq!(exam_kind(Some("Kuliah")), None);
        assert_eq!(exam_kind(None), None);
    }
}

#[cfg(test)]
mod ledger {
    use super::tests::{six_session, take_home, wib};
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// fa6de4ff0b, fix(exams): stop a take-home due later reading as a date conflict (#95). A take-home's
        /// deadline is never compared with a sitting: only two sittings on different days disagree, and a
        /// take-home due on another day than SIX's sitting is a second part.
        #[test]
        fn fix_fa6de4ff0b_a_take_home_due_another_day_is_never_a_conflict(due_hours in -200i64..400, edunex_hours in proptest::option::of(-48i64..48)) {
            let sitting = six_session("1", "DK4073", "2026-10-15T11:00:00", "UTS");
            let mut task = take_home();
            task.due_at = Some(sitting.start + due_hours as f64 * 3_600_000.0);
            let edunex = edunex_hours.map(|h| BTreeMap::from([(
                "DK4073".to_string(),
                vec![EdunexExam { id: "7".into(), course_id: 1.0, title: Some("UTS".into()), start: Some(sitting.start + h as f64 * 3_600_000.0), end: None }],
            )]));
            let schedule = [sitting.clone()];
            let tasks = [task.clone()];
            let exams = merge_exams(&ExamSources {
                schedule: Some(&schedule),
                tasks: Some(&tasks),
                edunex_exams: edunex.as_ref(),
                now: wib("2026-10-01T00:00:00"),
                ..Default::default()
            });
            prop_assert_eq!(exams.len(), 1);
            let exam = &exams[0];
            let edunex_other_day = edunex_hours.is_some_and(|h| wib_day(sitting.start + h as f64 * 3_600_000.0) != wib_day(sitting.start));
            prop_assert_eq!(exam.disagree, edunex_other_day);
            let days: HashSet<String> = [wib_day(sitting.start)].into();
            prop_assert_eq!(exam.take_home_apart.is_some(), !due_on(task.due_at.unwrap(), &days));
        }
    }
}
