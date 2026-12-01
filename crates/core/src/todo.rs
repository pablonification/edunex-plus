//! Tugas & Ujian as one list, in order (`src/core/todo.ts`): everything still ahead of the Student (Tasks,
//! take-home exams, exam sittings, Edunex exam windows) at the moment each runs out, grouped by WIB week, one
//! quiet line for each exam period whose exams have no day yet, and Done. The screen, a course's tab and the
//! sidebar's count all read it, so they count the same.

use crate::done::{DoneKey, not_handing_in, task_put_away};
use crate::exams::{
    Exam, ExamKind, ExamPart, PERIOD_NEAR, SittingSource, exam_ahead, exam_dated, exam_mark_on,
    exam_parts,
};
use crate::json::{js_cmp, number_to_string};
use crate::models::{
    CalendarEvent, ClassSession, DoneEntry, ExamMark, SnoozeEntry, Task, TaskStatus,
};
use crate::tasks::{is_late, is_open_status, not_open_yet, submitted_at, task_status};
use crate::wib::{day_start, week_start, wib_day};
use std::collections::HashSet;

const DAY: f64 = 86_400_000.0;

/// An exam period with no day yet for some of its exams: far off, within two weeks, or going on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeriodState {
    Far,
    Near,
    During,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TodoItem {
    /// `put_away`: handed in another way or by the group: listed, not counted.
    Task {
        key: String,
        at: Option<f64>,
        course: String,
        task: Task,
        status: TaskStatus,
        late: bool,
        put_away: bool,
    },
    /// `part` is None for an exam no system dates and with no exam week. `sittings`: SIX lists it more than once.
    Exam {
        key: String,
        at: Option<f64>,
        course: String,
        exam: Box<Exam>,
        part: Option<ExamPart>,
        late: bool,
        sittings: Option<Vec<ClassSession>>,
    },
    Period {
        key: String,
        at: f64,
        exam_kind: ExamKind,
        week: CalendarEvent,
        exams: Vec<Exam>,
        state: PeriodState,
    },
}

impl TodoItem {
    pub fn key(&self) -> &str {
        match self {
            TodoItem::Task { key, .. }
            | TodoItem::Exam { key, .. }
            | TodoItem::Period { key, .. } => key,
        }
    }

    pub fn at(&self) -> Option<f64> {
        match self {
            TodoItem::Task { at, .. } | TodoItem::Exam { at, .. } => *at,
            TodoItem::Period { at, .. } => Some(*at),
        }
    }

    /// The course it's of; None for a period line.
    pub fn course(&self) -> Option<&str> {
        match self {
            TodoItem::Task { course, .. } | TodoItem::Exam { course, .. } => Some(course),
            TodoItem::Period { .. } => None,
        }
    }

    fn late(&self) -> bool {
        match self {
            TodoItem::Task { late, .. } | TodoItem::Exam { late, .. } => *late,
            TodoItem::Period { .. } => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoGroup {
    Overdue,
    ThisWeek,
    NextWeek,
    Later,
    Undated,
}

impl TodoGroup {
    pub const ALL: [TodoGroup; 5] = [
        TodoGroup::Overdue,
        TodoGroup::ThisWeek,
        TodoGroup::NextWeek,
        TodoGroup::Later,
        TodoGroup::Undated,
    ];

    /// Its heading's key.
    pub fn title(self) -> &'static str {
        match self {
            TodoGroup::Overdue => "tasks.group.overdue",
            TodoGroup::ThisWeek => "tasks.group.thisWeek",
            TodoGroup::NextWeek => "tasks.group.nextWeek",
            TodoGroup::Later => "tasks.group.later",
            TodoGroup::Undated => "tasks.group.undated",
        }
    }
}

pub struct TodoInput<'a> {
    pub tasks: &'a [Task],
    pub exams: &'a [Exam],
    pub marks: &'a [ExamMark],
    /// What the Student marked handled (`local.done`).
    pub handled: &'a [DoneEntry],
    pub now: f64,
}

/// Everything still ahead, soonest first (`todoList`).
pub fn todo_list(input: &TodoInput) -> Vec<TodoItem> {
    let now = input.now;
    let mut items: Vec<TodoItem> = Vec::new();
    let take_homes: HashSet<u64> = input
        .exams
        .iter()
        .flat_map(|e| e.tasks.iter().map(|t| t.id.to_bits()))
        .collect();
    for task in input.tasks {
        let status = task_status(task, now);
        if take_homes.contains(&task.id.to_bits())
            || !is_open_status(status)
            || not_handing_in(task, input.handled)
        {
            continue;
        }
        items.push(TodoItem::Task {
            key: format!("task:{}", number_to_string(task.id)),
            at: task.due_at,
            course: task.course_code.clone(),
            task: task.clone(),
            status,
            late: is_late(task, now),
            put_away: task_put_away(task, input.handled).is_some(),
        });
    }
    // Insertion-ordered by week id, as a JS Map.
    let mut periods: Vec<(CalendarEvent, ExamKind, Vec<Exam>)> = Vec::new();
    for exam in input.exams {
        if !exam_dated(exam) {
            if !exam_ahead(exam, now, input.marks) {
                continue;
            }
            match (&exam.week, exam.kind) {
                (Some(week), ExamKind::Uts | ExamKind::Uas) => {
                    match periods.iter_mut().find(|(w, ..)| w.id == week.id) {
                        Some(p) => p.2.push(exam.clone()),
                        None => periods.push((week.clone(), exam.kind, vec![exam.clone()])),
                    }
                }
                _ => items.push(TodoItem::Exam {
                    key: format!("exam:{}", exam.id),
                    at: None,
                    course: exam.course_code.clone(),
                    exam: Box::new(exam.clone()),
                    part: None,
                    late: false,
                    sittings: None,
                }),
            }
            continue;
        }
        // SIX's sittings of one exam are one row, at the first: SIX hasn't said which week it sits.
        let parts = exam_parts(exam, now, input.marks);
        let six: Vec<&ExamPart> = parts
            .iter()
            .filter(|p| {
                matches!(
                    p,
                    ExamPart::Sitting {
                        source: SittingSource::Six,
                        ..
                    }
                )
            })
            .collect();
        let sittings: Option<Vec<ClassSession>> = (six.len() > 1).then(|| {
            exam.six
                .iter()
                .filter(|s| six.iter().any(|p| p.id() == format!("six:{}", s.id)))
                .cloned()
                .collect()
        });
        for part in &parts {
            let index = six.iter().position(|p| std::ptr::eq(*p, part));
            if sittings.is_some() && index.is_some_and(|i| i > 0) {
                continue;
            }
            let late = matches!(
                part,
                ExamPart::TakeHome {
                    status: TaskStatus::Overdue,
                    ..
                }
            );
            items.push(TodoItem::Exam {
                key: format!("exam:{}:{}", exam.id, part.id()),
                at: part.at(),
                course: exam.course_code.clone(),
                exam: Box::new(exam.clone()),
                part: Some(part.clone()),
                late,
                sittings: if index == Some(0) {
                    sittings.clone()
                } else {
                    None
                },
            });
        }
    }
    for (week, exam_kind, exams) in periods {
        let state = if week.start <= now {
            PeriodState::During
        } else if week.start - now <= PERIOD_NEAR {
            PeriodState::Near
        } else {
            PeriodState::Far
        };
        items.push(TodoItem::Period {
            key: format!("period:{}", week.id),
            at: week.start,
            exam_kind,
            week,
            exams,
            state,
        });
    }
    // A stable sort, as Array.prototype.sort is.
    items.sort_by(|a, b| {
        let at = |i: &TodoItem| i.at().unwrap_or(9_007_199_254_740_991.0);
        at(a)
            .total_cmp(&at(b))
            .then((matches!(a, TodoItem::Period { .. })).cmp(&matches!(b, TodoItem::Period { .. })))
            .then(js_cmp(a.course().unwrap_or(""), b.course().unwrap_or("")))
    });
    items
}

/// One course's part of the list: a period line keeps only that course's exams, and goes when it has none.
pub fn todo_for_course(items: &[TodoItem], code: Option<&str>) -> Vec<TodoItem> {
    let Some(code) = code else {
        return items.to_vec();
    };
    items
        .iter()
        .filter_map(|item| match item {
            TodoItem::Period {
                key,
                at,
                exam_kind,
                week,
                exams,
                state,
            } => {
                let mine: Vec<Exam> = exams
                    .iter()
                    .filter(|e| e.course_code == code)
                    .cloned()
                    .collect();
                (!mine.is_empty()).then(|| TodoItem::Period {
                    key: key.clone(),
                    at: *at,
                    exam_kind: *exam_kind,
                    week: week.clone(),
                    exams: mine,
                    state: *state,
                })
            }
            other => (other.course() == Some(code)).then(|| other.clone()),
        })
        .collect()
}

fn week_number(at: f64) -> f64 {
    (day_start(&week_start(&wib_day(at))) / (7.0 * DAY) + 0.5).floor()
}

/// Where a row sits: late, this WIB week (Monday first), next week, later, or no date yet.
pub fn todo_group(item: &TodoItem, now: f64) -> TodoGroup {
    if item.late() {
        return TodoGroup::Overdue;
    }
    let Some(at) = item.at() else {
        return TodoGroup::Undated;
    };
    let weeks = week_number(at) - week_number(now);
    if weeks <= 0.0 {
        TodoGroup::ThisWeek
    } else if weeks == 1.0 {
        TodoGroup::NextWeek
    } else {
        TodoGroup::Later
    }
}

/// A row that counts: a Task (not put away) or an exam with a day.
pub fn todo_counted(item: &TodoItem) -> bool {
    match item {
        TodoItem::Task { put_away, .. } => !put_away,
        TodoItem::Exam { part, .. } => part.is_some(),
        TodoItem::Period { .. } => false,
    }
}

/// "Belum selesai N": the rows that count, and an open period line's exams.
pub fn todo_count(items: &[TodoItem]) -> usize {
    items
        .iter()
        .map(|item| match item {
            TodoItem::Period { state, exams, .. } => {
                if *state == PeriodState::Far {
                    0
                } else {
                    exams.len()
                }
            }
            other => usize::from(todo_counted(other)),
        })
        .sum()
}

/// Something late, or running out (or starting) within a day.
pub fn todo_urgent(items: &[TodoItem], now: f64) -> bool {
    items.iter().any(|item| {
        !matches!(item, TodoItem::Period { .. })
            && todo_counted(item)
            && (item.late() || item.at().is_some_and(|at| at - now < DAY))
    })
}

// ---------------------------------------------------------------- put off

/// The Task a late row is about: a Task, or an exam's take-home.
pub fn late_task(item: &TodoItem) -> Option<&Task> {
    if !item.late() {
        return None;
    }
    match item {
        TodoItem::Task { task, .. } => Some(task),
        TodoItem::Exam {
            part: Some(ExamPart::TakeHome { task, .. }),
            ..
        } => Some(task),
        _ => None,
    }
}

/// The key a late row is put off under, the same as Beranda's item for that Task (`taskNeed` → `snoozeKey`
/// for a late or handed-back Task, both "now").
pub fn late_snooze_key(item: &TodoItem, now: f64) -> Option<DoneKey> {
    let task = late_task(item)?;
    let status = task_status(task, now);
    if !is_open_status(status) || not_open_yet(task, now) {
        return None;
    }
    let n = |v: Option<f64>| v.map(number_to_string).unwrap_or_default();
    let id = format!("task:{}", number_to_string(task.id));
    let facts = match status {
        TaskStatus::Returned => {
            let back = match task.answer.as_ref().map(|a| &a.handed_back) {
                Some(Some(Some(b))) => Some(b.at),
                _ => None,
            };
            format!(
                "returned|{}|{}|{}|{}",
                n(back),
                n(task.due_at),
                task.late_allowed,
                task.closed
            )
        }
        TaskStatus::Overdue => format!(
            "overdue|urgent|{}|{}|{}",
            n(task.due_at),
            task.late_allowed,
            task.closed
        ),
        _ => return None,
    };
    Some(DoneKey { id, facts })
}

/// The list without the late rows put off, and those rows with their entry (`putOffLate`).
pub fn put_off_late(
    items: Vec<TodoItem>,
    entries: &[SnoozeEntry],
    now: f64,
) -> (Vec<TodoItem>, Vec<(TodoItem, SnoozeEntry)>) {
    let mut shown = Vec::new();
    let mut put_off = Vec::new();
    for item in items {
        let entry = late_snooze_key(&item, now).and_then(|key| {
            entries
                .iter()
                .find(|e| e.id == key.id && e.facts == key.facts && e.until > now)
                .cloned()
        });
        match entry {
            Some(entry) => put_off.push((item, entry)),
            None => shown.push(item),
        }
    }
    (shown, put_off)
}

// ---------------------------------------------------------------- Done

/// An exam behind the Student, at its latest moment; with the marks that put its Edunex windows there.
#[derive(Clone, Debug, PartialEq)]
pub struct PastExam {
    pub exam: Exam,
    pub at: f64,
    pub marks: Vec<ExamMark>,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct DoneLists {
    pub handed_in: Vec<Task>,
    pub not_handing_in: Vec<Task>,
    pub past_exams: Vec<PastExam>,
    pub closed: Vec<Task>,
}

/// What's done, each group newest first (`doneList`).
pub fn done_list(input: &TodoInput) -> DoneLists {
    let now = input.now;
    let mut handed_in: Vec<Task> = input
        .tasks
        .iter()
        .filter(|t| submitted_at(t).is_some())
        .cloned()
        .collect();
    handed_in.sort_by(|a, b| {
        submitted_at(b)
            .unwrap_or(0.0)
            .total_cmp(&submitted_at(a).unwrap_or(0.0))
    });
    let mut closed: Vec<Task> = input
        .tasks
        .iter()
        .filter(|t| task_status(t, now) == TaskStatus::Closed)
        .cloned()
        .collect();
    closed.sort_by(|a, b| b.due_at.unwrap_or(0.0).total_cmp(&a.due_at.unwrap_or(0.0)));
    let mut past_exams = Vec::new();
    for exam in input.exams {
        let sat = !exam.six.is_empty()
            || exam
                .edunex
                .iter()
                .any(|e| e.start.is_some() || e.end.is_some());
        if (!sat && exam_dated(exam)) || exam_ahead(exam, now, input.marks) {
            continue;
        }
        let held: Vec<ExamMark> = exam
            .edunex
            .iter()
            .filter_map(|e| exam_mark_on(e, input.marks).cloned())
            .collect();
        let moments: Vec<f64> = exam
            .six
            .iter()
            .map(|s| s.end)
            .chain(exam.edunex.iter().filter_map(|e| {
                exam_mark_on(e, input.marks)
                    .map(|m| m.at)
                    .or(e.end)
                    .or(e.start)
            }))
            .chain(
                exam.tasks
                    .iter()
                    .map(|t| submitted_at(t).or(t.due_at).unwrap_or(0.0)),
            )
            .collect();
        let at = moments
            .into_iter()
            .reduce(f64::max)
            .unwrap_or_else(|| exam.week.as_ref().map_or(0.0, |w| w.end));
        past_exams.push(PastExam {
            exam: exam.clone(),
            at,
            marks: held,
        });
    }
    past_exams.sort_by(|a, b| {
        b.at.total_cmp(&a.at)
            .then(js_cmp(&a.exam.course_code, &b.exam.course_code))
    });
    let mut declined: Vec<Task> = input
        .tasks
        .iter()
        .filter(|t| is_open_status(task_status(t, now)) && not_handing_in(t, input.handled))
        .cloned()
        .collect();
    declined.sort_by(|a, b| a.due_at.unwrap_or(0.0).total_cmp(&b.due_at.unwrap_or(0.0)));
    DoneLists {
        handed_in,
        not_handing_in: declined,
        past_exams,
        closed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::done::task_due_key;
    use crate::exams::tests::{calendar, outline, quiz, six_session, take_home, wib};
    use crate::exams::{ExamSources, exam_mark_key, merge_exams};
    use crate::models::{DoneHow, EdunexExam, TaskAnswer};
    use crate::tasks::tests::a_task;
    use std::collections::BTreeMap;

    const HOUR: f64 = 3_600_000.0;

    fn bab2() -> Task {
        let mut t = a_task(117003.0, "II4091", "Tugas 02 Bab II");
        t.due_at = Some(wib("2026-10-16T23:59:00"));
        t.late_allowed = true;
        t
    }

    fn sent(mut task: Task, at: &str) -> Task {
        task.answer = Some(TaskAnswer {
            id: 1.0,
            sent: true,
            text: None,
            files: vec![],
            created_at: Some(wib(at)),
            updated_at: Some(wib(at)),
            sent_at: Some(wib(at)),
            reviewed_at: None,
            note: None,
            handed_back: None,
        });
        task
    }

    struct Term {
        tasks: Vec<Task>,
        exams: Vec<Exam>,
        now: f64,
    }

    /// The demo's term: DK4073's UTS sat in class on 15 Oct with its take-home due 22 Oct, PL3032's UTS and UAS
    /// named only in its outline.
    fn term(now: f64, tasks: Option<Vec<Task>>, edunex: Option<Vec<EdunexExam>>) -> Term {
        let tasks = tasks.unwrap_or_else(|| vec![take_home(), bab2()]);
        let schedule = [six_session(
            "2179909",
            "DK4073",
            "2026-10-15T11:00:00",
            "UTS",
        )];
        let edunex = edunex.map(|e| BTreeMap::from([("DK4073".to_string(), e)]));
        let outlines =
            BTreeMap::from([("PL3032".to_string(), outline(&["Midex/UTS", "Finex/UAS"]))]);
        let cal = calendar();
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            tasks: Some(&tasks),
            edunex_exams: edunex.as_ref(),
            outline: Some(&outlines),
            calendar: Some(&cal),
            term: Some("2026-1"),
            now,
            ..Default::default()
        });
        Term { tasks, exams, now }
    }

    fn list(t: &Term, marks: &[ExamMark], handled: &[DoneEntry]) -> Vec<TodoItem> {
        todo_list(&TodoInput {
            tasks: &t.tasks,
            exams: &t.exams,
            marks,
            handled,
            now: t.now,
        })
    }

    fn done(t: &Term, marks: &[ExamMark]) -> DoneLists {
        done_list(&TodoInput {
            tasks: &t.tasks,
            exams: &t.exams,
            marks,
            handled: &[],
            now: t.now,
        })
    }

    fn titles(items: &[TodoItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                TodoItem::Task { task, .. } => task.title.clone(),
                TodoItem::Period {
                    exam_kind, exams, ..
                } => format!(
                    "{} period ({})",
                    exam_kind.name(),
                    exams
                        .iter()
                        .map(|e| e.course_code.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                TodoItem::Exam { exam, part, .. } => format!(
                    "{} {}",
                    exam.id,
                    match part {
                        Some(ExamPart::Sitting { .. }) => "sitting",
                        Some(ExamPart::Window { .. }) => "window",
                        Some(ExamPart::TakeHome { .. }) => "takehome",
                        None => "undated",
                    }
                ),
            })
            .collect()
    }

    #[test]
    fn every_part_at_its_own_moment_then_the_period_lines() {
        let t = term(wib("2026-10-08T08:12:00"), None, None);
        let items = list(&t, &[], &[]);
        assert_eq!(
            titles(&items),
            [
                "UTS period (PL3032)",
                "DK4073-UTS sitting",
                "Tugas 02 Bab II",
                "DK4073-UTS takehome",
                "UAS period (PL3032)"
            ]
        );
        let groups: Vec<TodoGroup> = items.iter().map(|i| todo_group(i, t.now)).collect();
        assert_eq!(
            groups,
            [
                TodoGroup::NextWeek,
                TodoGroup::NextWeek,
                TodoGroup::NextWeek,
                TodoGroup::Later,
                TodoGroup::Later
            ]
        );
        assert_eq!(todo_count(&items), 4);
        assert!(!todo_urgent(&items, t.now));
    }

    #[test]
    fn a_period_line_says_whether_it_is_far_near_or_on() {
        let states = |iso: &str| -> Vec<PeriodState> {
            list(&term(wib(iso), None, None), &[], &[])
                .into_iter()
                .filter_map(|i| match i {
                    TodoItem::Period { state, .. } => Some(state),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            states("2026-09-20T09:00:00"),
            [PeriodState::Far, PeriodState::Far]
        );
        assert_eq!(
            states("2026-10-08T08:12:00"),
            [PeriodState::Near, PeriodState::Far]
        );
        assert_eq!(
            states("2026-10-13T08:00:00"),
            [PeriodState::During, PeriodState::Far]
        );
        assert_eq!(states("2026-10-17T08:00:00"), [PeriodState::Far]);
        assert_eq!(states("2026-11-25T08:00:00"), [PeriodState::Near]);
        // Far off, the lines count nothing.
        assert_eq!(
            todo_count(&list(
                &term(wib("2026-09-20T09:00:00"), None, None),
                &[],
                &[]
            )),
            3
        );
    }

    #[test]
    fn weeks_are_itbs_monday_first() {
        let now = wib("2026-10-11T23:00:00");
        let mut sunday = a_task(1.0, "PL3002", "Sunday");
        sunday.due_at = Some(wib("2026-10-11T23:30:00"));
        let mut monday = a_task(2.0, "PL3002", "Monday");
        monday.due_at = Some(wib("2026-10-12T00:30:00"));
        let tasks = [sunday, monday];
        let items = todo_list(&TodoInput {
            tasks: &tasks,
            exams: &[],
            marks: &[],
            handled: &[],
            now,
        });
        let groups: Vec<TodoGroup> = items.iter().map(|i| todo_group(i, now)).collect();
        assert_eq!(groups, [TodoGroup::ThisWeek, TodoGroup::NextWeek]);
    }

    #[test]
    fn no_deadline_and_no_exam_week_wait_under_no_date_yet() {
        let now = wib("2026-10-08T08:12:00");
        let tasks = [a_task(3.0, "PL3002", "Refleksi")];
        let outlines = BTreeMap::from([("PL3032".to_string(), outline(&["UAS"]))]);
        let exams = merge_exams(&ExamSources {
            outline: Some(&outlines),
            now,
            ..Default::default()
        });
        let items = todo_list(&TodoInput {
            tasks: &tasks,
            exams: &exams,
            marks: &[],
            handled: &[],
            now,
        });
        assert_eq!(titles(&items), ["Refleksi", "PL3032-UAS undated"]);
        assert!(
            items
                .iter()
                .all(|i| todo_group(i, now) == TodoGroup::Undated)
        );
        assert_eq!(todo_count(&items), 1);
    }

    #[test]
    fn sat_in_class_and_take_home_handed_in_into_past_exams() {
        let t = term(
            wib("2026-10-16T09:00:00"),
            Some(vec![sent(take_home(), "2026-10-16T08:00:00"), bab2()]),
            None,
        );
        assert_eq!(
            titles(&list(&t, &[], &[])),
            [
                "UTS period (PL3032)",
                "Tugas 02 Bab II",
                "UAS period (PL3032)"
            ]
        );
        let d = done(&t, &[]);
        let past: Vec<&str> = d.past_exams.iter().map(|p| p.exam.id.as_str()).collect();
        assert_eq!(past, ["DK4073-UTS"]);
        let handed: Vec<&str> = d.handed_in.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(handed, ["UTS Markom"]);
    }

    #[test]
    fn a_late_take_home_sits_under_overdue_and_a_closed_one_under_closed() {
        let mut late = take_home();
        late.late_allowed = true;
        let t = term(wib("2026-10-24T09:00:00"), Some(vec![late]), None);
        let items = list(&t, &[], &[]);
        assert_eq!(
            titles(&items),
            ["DK4073-UTS takehome", "UAS period (PL3032)"]
        );
        assert_eq!(todo_group(&items[0], t.now), TodoGroup::Overdue);
        assert!(todo_urgent(&items, t.now));
        let closed = term(wib("2026-10-24T09:00:00"), Some(vec![take_home()]), None);
        assert_eq!(titles(&list(&closed, &[], &[])), ["UAS period (PL3032)"]);
        let lists = done(&closed, &[]);
        let c: Vec<&str> = lists.closed.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(c, ["UTS Markom"]);
    }

    #[test]
    fn an_edunex_window_passes_at_its_close() {
        let window = quiz(
            "88002",
            "Kuis Brand Equity",
            Some(wib("2026-10-20T08:00:00")),
            Some(wib("2026-10-30T23:59:00")),
        );
        let before = term(
            wib("2026-10-19T09:00:00"),
            Some(vec![]),
            Some(vec![window.clone()]),
        );
        let item = list(&before, &[], &[])
            .into_iter()
            .find(|i| {
                matches!(
                    i,
                    TodoItem::Exam {
                        part: Some(ExamPart::Window { .. }),
                        ..
                    }
                )
            })
            .unwrap();
        assert_eq!(item.at(), window.end);
        let after = term(wib("2026-10-31T00:30:00"), Some(vec![]), Some(vec![window]));
        assert_eq!(titles(&list(&after, &[], &[])), ["UAS period (PL3032)"]);
    }

    #[test]
    fn a_marked_window_is_behind_and_comes_back_when_edunex_moves_it() {
        let window = quiz(
            "88002",
            "Kuis Brand Equity",
            Some(wib("2026-10-20T08:00:00")),
            Some(wib("2026-10-30T23:59:00")),
        );
        let (id, facts) = exam_mark_key(&window);
        let mark = ExamMark {
            id,
            facts,
            at: wib("2026-10-22T14:10:00"),
        };
        let t = term(
            wib("2026-10-22T14:30:00"),
            Some(vec![]),
            Some(vec![window.clone()]),
        );
        let marks = [mark.clone()];
        assert_eq!(titles(&list(&t, &marks, &[])), ["UAS period (PL3032)"]);
        let ids: Vec<String> = done(&t, &marks)
            .past_exams
            .iter()
            .map(|p| p.exam.id.clone())
            .collect();
        assert_eq!(ids, ["DK4073-KUIS-e88002", "PL3032-UTS", "DK4073-UTS"]);
        let mut moved = window;
        moved.end = Some(wib("2026-11-02T23:59:00"));
        let t = term(wib("2026-10-22T14:30:00"), Some(vec![]), Some(vec![moved]));
        let back = list(&t, &marks, &[]);
        assert!(back.iter().any(|i| matches!(
            i,
            TodoItem::Exam {
                part: Some(ExamPart::Window { moved: true, .. }),
                ..
            }
        )));
    }

    #[test]
    fn a_uas_six_lists_in_both_weeks_is_one_row_carrying_both() {
        let schedule = [
            six_session("2190011", "DK4073", "2026-12-17T11:00:00", "UAS"),
            six_session("2190010", "DK4073", "2026-12-10T11:00:00", "UAS"),
        ];
        let cal = calendar();
        let exams = merge_exams(&ExamSources {
            schedule: Some(&schedule),
            calendar: Some(&cal),
            term: Some("2026-1"),
            now: wib("2026-12-01T08:00:00"),
            ..Default::default()
        });
        let at = |iso: &str| {
            todo_list(&TodoInput {
                tasks: &[],
                exams: &exams,
                marks: &[],
                handled: &[],
                now: wib(iso),
            })
        };
        let before = at("2026-12-01T08:00:00");
        assert_eq!(before.len(), 1);
        assert_eq!(todo_count(&before), 1);
        match &before[0] {
            TodoItem::Exam { sittings, part, .. } => {
                assert_eq!(part.as_ref().map(|p| p.id()), Some("six:2190010"));
                let ids: Vec<&str> = sittings
                    .as_ref()
                    .unwrap()
                    .iter()
                    .map(|s| s.id.as_str())
                    .collect();
                assert_eq!(ids, ["2190010", "2190011"]);
            }
            _ => panic!("an exam row"),
        }
        let after = at("2026-12-11T08:00:00");
        assert!(matches!(&after[0], TodoItem::Exam { sittings: None, .. }));
    }

    #[test]
    fn a_courses_part_its_rows_and_its_own_period_exams() {
        let items = list(&term(wib("2026-10-08T08:12:00"), None, None), &[], &[]);
        assert_eq!(
            titles(&todo_for_course(&items, Some("DK4073"))),
            ["DK4073-UTS sitting", "DK4073-UTS takehome"]
        );
        let pl = todo_for_course(&items, Some("PL3032"));
        assert_eq!(titles(&pl), ["UTS period (PL3032)", "UAS period (PL3032)"]);
        assert_eq!(todo_count(&pl), 1);
    }

    #[test]
    fn not_handing_in_moves_to_done_and_handed_elsewhere_stays_uncounted() {
        let now = wib("2026-10-08T08:12:00");
        let mut essay = a_task(95001.0, "PL3032", "Esai");
        essay.due_at = Some(wib("2026-10-14T23:59:00"));
        let mut report = a_task(95002.0, "PL3032", "Laporan");
        report.due_at = Some(wib("2026-10-15T23:59:00"));
        let tasks = [essay.clone(), report];
        let entry = |how| {
            let key = task_due_key(&essay);
            [DoneEntry {
                id: key.id,
                facts: key.facts,
                at: now,
                how,
            }]
        };
        let input = |handled: &[DoneEntry]| {
            todo_list(&TodoInput {
                tasks: &tasks,
                exams: &[],
                marks: &[],
                handled,
                now,
            })
        };
        assert_eq!(titles(&input(&entry(DoneHow::NotHandingIn))), ["Laporan"]);
        let elsewhere = input(&entry(DoneHow::HandedElsewhere));
        assert_eq!(titles(&elsewhere), ["Esai", "Laporan"]);
        assert_eq!(todo_count(&elsewhere), 1);
        let d = done_list(&TodoInput {
            tasks: &tasks,
            exams: &[],
            marks: &[],
            handled: &entry(DoneHow::NotHandingIn),
            now,
        });
        assert_eq!(d.not_handing_in.len(), 1);
    }

    #[test]
    fn a_late_row_is_put_off_under_its_tasks_key_until_it_changes() {
        let now = wib("2026-10-24T09:00:00");
        let mut late = take_home();
        late.late_allowed = true;
        let t = term(now, Some(vec![late, bab2()]), None);
        let items = list(&t, &[], &[]);
        let bab = items.iter().find(|i| i.key() == "task:117003").unwrap();
        let key = late_snooze_key(bab, now).unwrap();
        assert_eq!(key.id, "task:117003");
        let keyed: Vec<&str> = items
            .iter()
            .filter(|i| late_snooze_key(i, now).is_some())
            .map(|i| i.key())
            .collect();
        assert_eq!(keyed, ["task:117003", "exam:DK4073-UTS:task:117764"]);
        let entry = SnoozeEntry {
            id: key.id,
            facts: key.facts,
            until: now + 24.0 * HOUR,
            reason: None,
        };
        let count = todo_count(&items);
        let (shown, off) = put_off_late(items.clone(), std::slice::from_ref(&entry), now);
        assert_eq!(off.len(), 1);
        assert_eq!(todo_count(&shown), count - 1);
        // Its time is up: back.
        assert!(
            put_off_late(items, &[entry], now + 24.0 * HOUR)
                .1
                .is_empty()
        );
    }
}
