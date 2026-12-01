//! The rows of Tugas & Ujian, as words and states (`TaskRow`, `ExamPartRow`, `PeriodRow`, `PastExamRow`,
//! `DueWhen`, `TaskDate` and `useSignal` in `src/app/screens/tasks.tsx` and `exam.tsx`). Toolkit-free, so the
//! tests read exactly what the window shows.

use super::world::{TermCourse, Words, World, facts_label};
use crate::vm::ColorId;
use edunex_core::exams::{Exam, ExamKind, ExamPart, SittingSource, dated_days, is_exam_window};
use edunex_core::json::number_to_string;
use edunex_core::models::{DoneHow, Task, TaskStatus};
use edunex_core::strings::Var;
use edunex_core::task_edits::{EditState, edit_view};
use edunex_core::tasks::{
    attendance_window, is_late, is_open_status, module_name, not_open_yet, short_window,
    submitted_at, task_status,
};
use edunex_core::todo::{PastExam, PeriodState, TodoItem, late_snooze_key};

const DAY: f64 = 86_400_000.0;

/// How loud a word is (docs/design-system.md, Color).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Muted,
    Faint,
    Warning,
    Danger,
    Success,
}

/// The small marks in front of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Check,
    Pen,
    Hand,
    Zap,
    Alert,
    CheckCircle,
}

/// A line under a row's facts: a signal, a late note, a disagreement.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub mark: Option<Mark>,
    pub tone: Tone,
    /// Medium weight (the warning lines).
    pub strong: bool,
}

/// The list's one date column: a day and time over how long until it, amber within a day, red once late.
#[derive(Clone, Debug, PartialEq)]
pub struct When {
    pub main: String,
    pub sub: Option<String>,
    pub tone: Tone,
    /// The second line in the faint grey (nothing urgent).
    pub sub_faint: bool,
}

/// A quiet control beside a row.
#[derive(Clone, Debug, PartialEq)]
pub enum RowAction {
    /// "Ingatkan nanti" on a late row: its snooze key.
    Snooze { label: String, key: String },
    /// An Edunex window open now: "Tandai selesai".
    MarkDone { label: String, tip: String },
    /// A past exam marked done: "Batalkan tanda".
    Unmark { label: String, tip: String },
    /// The rule behind a signal, a tooltip away.
    Why { label: String, why: String },
    /// A late Task put off: "Ingatkan sekarang", its snooze entry's id.
    Wake {
        label: String,
        text: String,
        key: String,
    },
}

/// Where a row goes when pressed: a route (screen, key).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Go {
    pub screen: &'static str,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub go: Option<Go>,
    /// The exam's kind, a quiet word in front ("UTS").
    pub tag: Option<String>,
    pub title: String,
    /// The course's code with its dot, first of the facts.
    pub code: Option<String>,
    pub color: ColorId,
    pub facts: Vec<String>,
    pub notes: Vec<Note>,
    /// A status worth a chip.
    pub chip: Option<(TaskStatus, String)>,
    pub when: Option<When>,
    pub action: Option<RowAction>,
    /// What a screen reader hears for the row.
    pub said: String,
}

/// An exam period whose exams have no day yet: one quiet line, opening to list them.
#[derive(Clone, Debug, PartialEq)]
pub struct Period {
    pub key: String,
    pub title: String,
    pub fact: String,
    pub when: When,
    pub open: bool,
    pub exams: Vec<Row>,
}

// A list holds few items, made once per change: boxing rows buys nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Row(Row),
    Period(Period),
}

/// A name as the window draws it: runs of spaces as one, as Electron's HTML shows it.
pub fn shown(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where a row sits: the whole list (with the course), or a course's own tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meta {
    Course,
    Module,
}

/// Statuses worth a chip in a list: the rest are said by the segment and the date.
const LOUD: [TaskStatus; 4] = [
    TaskStatus::Draft,
    TaskStatus::Overdue,
    TaskStatus::InReview,
    TaskStatus::Returned,
];

pub fn status_key(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::NotStarted => "taskStatus.not_started",
        TaskStatus::Draft => "taskStatus.draft",
        TaskStatus::Submitted => "taskStatus.submitted",
        TaskStatus::Overdue => "taskStatus.overdue",
        TaskStatus::Closed => "taskStatus.closed",
        TaskStatus::InReview => "taskStatus.in_review",
        TaskStatus::Returned => "taskStatus.returned",
    }
}

pub fn exam_kind_word(w: &Words, kind: ExamKind) -> String {
    w.t(&format!("exam.kind.{}", kind.name()))
}

/// The course's name as the sidebar has it, else SIX's for its sitting, else its code.
pub fn exam_course_name(world: &World, exam: &Exam) -> String {
    world
        .course(&exam.course_code)
        .map(|c: &TermCourse| c.name.clone())
        .or_else(|| exam.six.first().map(|s| s.course_name.clone()))
        .unwrap_or_else(|| exam.course_code.clone())
}

/// "Modul 5 · Tugas": a Task's module, its name unless it only repeats the number.
pub fn module_label(w: &Words, task: &Task) -> Option<String> {
    let module = task.module.as_ref()?;
    let n = w.tv("task.module", &[("n", Var::Num(module.index))]);
    Some(facts_label(&[&n, module_name(module).unwrap_or("")]))
}

/// A score as Edunex shows it: whole, or up to two decimals without trailing zeros.
pub fn format_score(w: &Words, score: f64) -> String {
    if score.fract() == 0.0 {
        return number_to_string(score);
    }
    let text = w.f.number(score, 2);
    let trimmed = text.trim_end_matches('0');
    trimmed
        .strip_suffix(['.', ','])
        .unwrap_or(trimmed)
        .to_string()
}

/// `DueWhen`: a deadline's day and time over how long until it (dropped when it only repeats "Besok").
pub fn due_when(w: &Words, now: f64, at: f64, late: bool, under: Option<String>) -> When {
    let soon = !late && at > now && at - now < DAY;
    let repeats = under.is_none() && w.f.day_offset(at).abs() == 1.0 && (at - now).abs() >= DAY;
    When {
        main: w.f.due_label(at),
        sub: if repeats {
            None
        } else {
            Some(under.unwrap_or_else(|| w.f.from_now(at)))
        },
        tone: if late {
            Tone::Danger
        } else if soon {
            Tone::Warning
        } else {
            Tone::Plain
        },
        sub_faint: !late && !soon,
    }
}

/// `TaskDate`: the deadline, or "Dikumpulkan 24 Sep" once handed in (with its score over it once graded).
pub fn task_date(w: &Words, now: f64, task: &Task, status: TaskStatus) -> When {
    if let Some(sent) = submitted_at(task) {
        let on = w.tv(
            "task.submittedOnDate",
            &[("date", Var::Str(w.f.day_month(sent)))],
        );
        return match task.score {
            Some(score) => When {
                main: w.tv(
                    "task.scoreValue",
                    &[("score", Var::Str(format_score(w, score)))],
                ),
                sub: Some(on),
                tone: Tone::Plain,
                sub_faint: true,
            },
            None => When {
                main: on,
                sub: None,
                tone: Tone::Plain,
                sub_faint: true,
            },
        };
    }
    let Some(due) = task.due_at else {
        return When {
            main: w.t("task.noDeadline"),
            sub: None,
            tone: Tone::Faint,
            sub_faint: true,
        };
    };
    let closed = status == TaskStatus::Closed;
    due_when(
        w,
        now,
        due,
        is_late(task, now) || closed,
        closed.then(|| w.t("task.notHandedIn")),
    )
}

/// An attendance window in a few words: its times on the deadline's day, its day too on another.
pub fn attendance_when(w: &Words, opens: f64, closes: f64, due: Option<f64>) -> String {
    let range = w.f.time_range(opens, closes);
    if due.is_some_and(|due| w.f.day_offset(opens) == w.f.day_offset(due)) {
        range
    } else {
        format!("{}, {range}", w.f.relative_day(opens))
    }
}

fn marked_key(how: DoneHow) -> Option<&'static str> {
    match how {
        DoneHow::HandedElsewhere => Some("task.marked.handedElsewhere"),
        DoneHow::NotHandingIn => Some("task.marked.notHandingIn"),
        DoneHow::GroupDone => Some("task.marked.groupDone"),
        _ => None,
    }
}

/// `useSignal`: at most one thing Edunex's list doesn't say, the one that changes what to do; and the rule
/// behind it for the row's info button.
pub fn signal(
    world: &World,
    w: &Words,
    now: f64,
    task: &Task,
    status: TaskStatus,
) -> Option<(Note, Option<String>)> {
    let note = |text: String, mark, tone, strong| Note {
        text,
        mark: Some(mark),
        tone,
        strong,
    };
    let open = is_open_status(status);
    if open
        && let Some(entry) = edunex_core::done::task_put_away(task, &world.done)
        && let Some(key) = marked_key(entry.how)
    {
        return Some((note(w.t(key), Mark::Check, Tone::Muted, false), None));
    }
    let edit = edit_view(task, &world.edits, &world.done);
    if let (Some(edit), Some(edited)) = (&edit, task.edited_at)
        && edit.after_submit
        && edit.checked.is_none()
        && edit.state != EditState::None
    {
        let text = w.tv(
            "task.editedAfterSubmitLine",
            &[("date", Var::Str(w.f.day_month(edited)))],
        );
        return Some((note(text, Mark::Pen, Tone::Warning, true), None));
    }
    let sessions = world
        .presence
        .get(&task.course_code)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if open && let Some(window) = attendance_window(task, sessions, now) {
        let text = w.tv(
            "task.attendanceLine",
            &[(
                "when",
                Var::Str(attendance_when(
                    w,
                    window.opens_at,
                    window.closes_at,
                    task.due_at,
                )),
            )],
        );
        let why = w.tv(
            "task.note.attendance",
            &[
                ("date", Var::Str(w.f.relative_day(window.opens_at))),
                (
                    "time",
                    Var::Str(w.f.time_range(window.opens_at, window.closes_at)),
                ),
            ],
        );
        return Some((note(text, Mark::Hand, Tone::Muted, false), Some(why)));
    }
    if let Some(opens) = task.opens_at
        && not_open_yet(task, now)
    {
        let text = w.tv("task.opens", &[("when", Var::Str(w.f.due_label(opens)))]);
        return Some((
            Note {
                text,
                mark: None,
                tone: Tone::Muted,
                strong: false,
            },
            None,
        ));
    }
    if short_window(task).is_some()
        && let (Some(opens), Some(due)) = (task.opens_at, task.due_at)
    {
        let text = facts_label(&[&w.t("task.shortWindow"), &w.f.time_range(opens, due)]);
        return Some((note(text, Mark::Zap, Tone::Muted, false), None));
    }
    None
}

/// "UTS Komunikasi Pemasaran" for a control's label.
fn exam_name(w: &Words, world: &World, exam: &Exam) -> String {
    format!(
        "{} {}",
        exam_kind_word(w, exam.kind),
        exam_course_name(world, exam)
    )
}

fn said(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

fn when_said(when: &Option<When>) -> String {
    when.as_ref()
        .map(|w| facts_label(&[&w.main, w.sub.as_deref().unwrap_or("")]))
        .unwrap_or_default()
}

/// A Task as a row (`TaskRow`). Under "Terlambat" the heading says it's late (no chip), and the row says it's
/// still taken. A take-home in Done keeps its exam's look.
#[allow(clippy::too_many_arguments)]
pub fn task_row(
    world: &World,
    w: &Words,
    now: f64,
    task: &Task,
    status: TaskStatus,
    meta: Meta,
    late: bool,
    exam: Option<&Exam>,
    snooze: Option<RowAction>,
) -> Row {
    let chip = (LOUD.contains(&status) && !(late && status == TaskStatus::Overdue))
        .then(|| (status, w.t(status_key(status))));
    let signal = signal(world, w, now, task, status);
    let mut notes = Vec::new();
    if late {
        notes.push(Note {
            text: w.t("home.need.task.overdue"),
            mark: None,
            tone: Tone::Muted,
            strong: false,
        });
    }
    let mut action = snooze;
    if let Some((note, why)) = &signal {
        notes.push(note.clone());
        if let Some(why) = why
            && action.is_none()
        {
            action = Some(RowAction::Why {
                label: w.tv("action.why", &[("what", Var::Str(why.clone()))]),
                why: why.clone(),
            });
        }
    }
    let when = Some(task_date(w, now, task, status));
    let (tag, title, code, facts) = match exam {
        Some(exam) => (
            Some(exam_kind_word(w, exam.kind)),
            exam_course_name(world, exam),
            (meta == Meta::Course).then(|| task.course_code.clone()),
            vec![w.t("exam.takeHome"), shown(&task.title)],
        ),
        None => (
            None,
            shown(&task.title),
            (meta == Meta::Course).then(|| task.course_code.clone()),
            match meta {
                Meta::Module => module_label(w, task).into_iter().collect(),
                Meta::Course => vec![],
            },
        ),
    };
    // The status, said only when nothing on screen says it.
    let status_said = if chip.is_none() && !late {
        w.t(status_key(status))
    } else {
        chip.as_ref().map(|c| c.1.clone()).unwrap_or_default()
    };
    let notes_said: Vec<&str> = notes.iter().map(|n| n.text.as_str()).collect();
    Row {
        key: format!("task:{}", number_to_string(task.id)),
        go: Some(Go {
            screen: "task",
            key: number_to_string(task.id),
        }),
        said: said(&[
            tag.as_deref().unwrap_or(""),
            &title,
            code.as_deref().unwrap_or(""),
            &facts.join(", "),
            &notes_said.join(", "),
            &when_said(&when),
            &status_said,
        ]),
        tag,
        title,
        color: world.color(&task.course_code),
        code,
        facts: facts.into_iter().filter(|f| !f.trim().is_empty()).collect(),
        notes,
        chip,
        when,
        action,
    }
}

/// A sitting's day over its time range: amber within a day, green "Sekarang / sampai 12:59" while it's on.
pub fn sitting_when(w: &Words, now: f64, at: f64, end: Option<f64>) -> When {
    let on = at <= now && end.unwrap_or(at) > now;
    let soon = !on && at > now && at - now < DAY;
    When {
        main: if on {
            w.t("home.now")
        } else {
            w.f.relative_day(at)
        },
        sub: Some(match end {
            Some(end) if on => w.tv("exam.until", &[("time", Var::Str(w.f.time(end)))]),
            Some(end) => w.f.time_range(at, end),
            None => w.f.time(at),
        }),
        tone: if on {
            Tone::Success
        } else if soon {
            Tone::Warning
        } else {
            Tone::Plain
        },
        sub_faint: !on && !soon,
    }
}

/// One part of an exam still ahead, at its moment (`ExamPartRow`).
pub fn exam_part_row(
    world: &World,
    w: &Words,
    now: f64,
    item: &TodoItem,
    meta: Meta,
    snooze: Option<RowAction>,
) -> Row {
    let TodoItem::Exam {
        key,
        exam,
        part,
        late,
        ..
    } = item
    else {
        unreachable!("an exam row");
    };
    let name = exam_course_name(world, exam);
    let mut chip = None;
    let mut notes = Vec::new();
    let mut action = snooze;
    let (facts, when, go) = match part {
        Some(ExamPart::TakeHome {
            task, status, at, ..
        }) => {
            if matches!(status, TaskStatus::Draft | TaskStatus::Returned) {
                chip = Some((*status, w.t(status_key(*status))));
            }
            if *late {
                notes.push(Note {
                    text: w.t("home.need.task.overdue"),
                    mark: None,
                    tone: Tone::Muted,
                    strong: false,
                });
            }
            let when = match at {
                Some(at) => due_when(w, now, *at, *late, None),
                None => When {
                    main: w.t("task.noDeadline"),
                    sub: None,
                    tone: Tone::Faint,
                    sub_faint: true,
                },
            };
            (
                vec![w.t("exam.takeHome"), task.title.clone()],
                when,
                Go {
                    screen: "task",
                    key: number_to_string(task.id),
                },
            )
        }
        Some(ExamPart::Window {
            at,
            opens_at,
            open,
            moved,
            edunex,
            ..
        }) => {
            let opens = match opens_at {
                None => String::new(),
                Some(_) if *open => w.t("exam.window.open"),
                Some(o) => w.tv("task.opens", &[("when", Var::Str(w.f.due_label(*o)))]),
            };
            if *moved {
                notes.push(Note {
                    text: w.t("exam.markChanged"),
                    mark: Some(Mark::Alert),
                    tone: Tone::Warning,
                    strong: true,
                });
            }
            if opens_at.is_some() && *open {
                let title = exam_name(w, world, exam);
                action = Some(RowAction::MarkDone {
                    label: w.tv("exam.markDoneFor", &[("title", Var::Str(title))]),
                    tip: w.t("exam.markDone"),
                });
            }
            (
                vec![
                    w.t("exam.onEdunex"),
                    edunex.title.clone().unwrap_or_default(),
                    opens,
                ],
                due_when(w, now, *at, false, None),
                Go {
                    screen: "exam",
                    key: exam.id.clone(),
                },
            )
        }
        Some(ExamPart::Sitting {
            at,
            end,
            source,
            room,
            title,
            ..
        }) => {
            if exam.disagree {
                let days = dated_days(exam, |at| {
                    format!("{} {}", w.f.weekday_short(at), w.f.day_month(at))
                });
                notes.push(Note {
                    text: w.tv(
                        "exam.row.disagree",
                        &[
                            ("six", Var::Str(days.six)),
                            ("edunex", Var::Str(days.edunex)),
                        ],
                    ),
                    mark: Some(Mark::Alert),
                    tone: Tone::Warning,
                    strong: true,
                });
            }
            let six = *source == SittingSource::Six;
            (
                vec![
                    w.t(if six { "exam.inClass" } else { "exam.onEdunex" }),
                    if six {
                        room.clone().unwrap_or_default()
                    } else {
                        title.clone().unwrap_or_default()
                    },
                ],
                sitting_when(w, now, *at, *end),
                Go {
                    screen: "exam",
                    key: exam.id.clone(),
                },
            )
        }
        None => (
            vec![w.t(if exam.in_outline {
                "exam.outlineOnly"
            } else {
                "exam.noDate"
            })],
            When {
                main: String::new(),
                sub: None,
                tone: Tone::Plain,
                sub_faint: true,
            },
            Go {
                screen: "exam",
                key: exam.id.clone(),
            },
        ),
    };
    let when = (!when.main.is_empty()).then_some(when);
    let tag = exam_kind_word(w, exam.kind);
    let code = (meta == Meta::Course).then(|| exam.course_code.clone());
    let notes_said: Vec<&str> = notes.iter().map(|n| n.text.as_str()).collect();
    Row {
        key: key.clone(),
        go: Some(go),
        said: said(&[
            &tag,
            &name,
            code.as_deref().unwrap_or(""),
            &facts.join(", "),
            &notes_said.join(", "),
            &when_said(&when),
        ]),
        tag: Some(tag),
        title: name,
        color: world.color(&exam.course_code),
        code,
        facts: facts.into_iter().filter(|f| !f.is_empty()).collect(),
        notes,
        chip,
        when,
        action,
    }
}

/// One exam under an open period line: its kind and course, opening the exam's page.
fn period_exam(world: &World, w: &Words, exam: &Exam) -> Row {
    let tag = exam_kind_word(w, exam.kind);
    let title = exam_course_name(world, exam);
    Row {
        key: format!("exam:{}", exam.id),
        go: Some(Go {
            screen: "exam",
            key: exam.id.clone(),
        }),
        said: said(&[&tag, &title, &exam.course_code]),
        tag: Some(tag),
        title,
        code: Some(exam.course_code.clone()),
        color: world.color(&exam.course_code),
        facts: vec![],
        notes: vec![],
        chip: None,
        when: None,
        action: None,
    }
}

/// An exam period whose exams have no day yet (`PeriodRow`): open within two weeks and while it's on,
/// unless the Student toggled it.
pub fn period(world: &World, w: &Words, item: &TodoItem, meta: Meta, toggled: bool) -> Period {
    let TodoItem::Period {
        key,
        exam_kind,
        week,
        exams,
        state,
        ..
    } = item
    else {
        unreachable!("a period line");
    };
    let open = toggled != (*state != PeriodState::Far);
    let codes: Vec<&str> = exams.iter().map(|e| e.course_code.as_str()).collect();
    let fact = if meta == Meta::Module {
        w.t("exam.dayUnknown")
    } else if codes.len() <= 2 {
        w.tv(
            "exam.period.noDayFor",
            &[("codes", Var::Str(w.f.list(&codes)))],
        )
    } else {
        w.tv(
            "exam.period.noDayCount",
            &[("count", Var::from(codes.len()))],
        )
    };
    let during = *state == PeriodState::During;
    Period {
        key: key.clone(),
        title: w.tv(
            "exam.period",
            &[("kind", Var::Str(exam_kind.name().into()))],
        ),
        fact,
        when: When {
            main: if during {
                w.tv(
                    "exam.until",
                    &[("time", Var::Str(w.f.day_month(week.end - 1.0)))],
                )
            } else {
                w.f.day_range(&week.first_day, &week.last_day)
            },
            sub: Some(w.f.from_now(if during { week.end - 1.0 } else { week.start })),
            tone: Tone::Plain,
            sub_faint: true,
        },
        open,
        exams: exams.iter().map(|e| period_exam(world, w, e)).collect(),
    }
}

/// A row of the one list, whatever it is (`TodoRow`). A late one can be put off ("Ingatkan nanti").
pub fn todo_row(
    world: &World,
    w: &Words,
    now: f64,
    item: &TodoItem,
    meta: Meta,
    toggled: bool,
) -> Item {
    let snooze = late_snooze_key(item, now).map(|key| {
        let name = edunex_core::todo::late_task(item)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        RowAction::Snooze {
            label: w.tv("snooze.actionFor", &[("title", Var::Str(name))]),
            key: format!("{}#{}", key.id, key.facts),
        }
    });
    match item {
        TodoItem::Task {
            task, status, late, ..
        } => Item::Row(task_row(
            world, w, now, task, *status, meta, *late, None, snooze,
        )),
        TodoItem::Period { .. } => Item::Period(period(world, w, item, meta, toggled)),
        TodoItem::Exam { .. } => Item::Row(exam_part_row(world, w, now, item, meta, snooze)),
    }
}

/// An exam behind the Student, in Done (`PastExamRow`).
pub fn past_exam_row(world: &World, w: &Words, past: &PastExam, meta: Meta) -> Row {
    let exam = &past.exam;
    let name = exam_course_name(world, exam);
    let sitting = exam.six.first();
    let online = exam
        .edunex
        .iter()
        .find(|e| e.start.is_some() || e.end.is_some());
    let mark = past.marks.first();
    let (facts, main, sub) = if let Some(s) = sitting {
        (
            vec![w.t("exam.inClass"), s.room.clone().unwrap_or_default()],
            w.f.relative_day(s.start),
            w.f.time_range(s.start, s.end),
        )
    } else if let Some((e, start)) = online.and_then(|e| e.start.map(|s| (e, s))) {
        let main = match e.end {
            Some(end) if is_exam_window(e) => w.f.due_label(end),
            _ => w.f.relative_day(start),
        };
        let sub = match (mark, e.end) {
            (Some(m), _) => w.tv("exam.markedOn", &[("date", Var::Str(w.f.day_month(m.at)))]),
            (None, Some(end)) => w.f.time_range(start, end),
            (None, None) => w.f.time(start),
        };
        (
            vec![w.t("exam.onEdunex"), e.title.clone().unwrap_or_default()],
            main,
            sub,
        )
    } else if let Some((e, end)) = online.and_then(|e| e.end.map(|x| (e, x))) {
        (
            vec![w.t("exam.onEdunex"), e.title.clone().unwrap_or_default()],
            w.f.due_label(end),
            w.f.from_now(end),
        )
    } else {
        (
            vec![w.t("exam.neverAnnounced")],
            exam.week
                .as_ref()
                .map(|wk| w.f.day_range(&wk.first_day, &wk.last_day))
                .unwrap_or_default(),
            if exam.kind.one_each() {
                w.tv(
                    "exam.period",
                    &[("kind", Var::Str(exam.kind.name().into()))],
                )
            } else {
                String::new()
            },
        )
    };
    let action = mark.map(|_| RowAction::Unmark {
        label: w.tv(
            "exam.unmarkFor",
            &[("title", Var::Str(exam_name(w, world, exam)))],
        ),
        tip: w.t("exam.unmark"),
    });
    let tag = exam_kind_word(w, exam.kind);
    let code = (meta == Meta::Course).then(|| exam.course_code.clone());
    let when = When {
        main,
        sub: (!sub.is_empty()).then_some(sub),
        tone: Tone::Plain,
        sub_faint: true,
    };
    let when = Some(when);
    Row {
        key: format!("past:{}", exam.id),
        go: Some(Go {
            screen: "exam",
            key: exam.id.clone(),
        }),
        said: said(&[
            &tag,
            &name,
            code.as_deref().unwrap_or(""),
            &facts.join(", "),
            &when_said(&when),
        ]),
        tag: Some(tag),
        title: name,
        color: world.color(&exam.course_code),
        code,
        facts: facts.into_iter().filter(|f| !f.is_empty()).collect(),
        notes: vec![],
        chip: None,
        when,
        action,
    }
}

/// A Task in Done (handed in, not handing in, closed): its status now, and its exam's look for a take-home.
pub fn done_task_row(
    world: &World,
    w: &Words,
    now: f64,
    task: &Task,
    exams: &[Exam],
    meta: Meta,
) -> Row {
    let exam = exams
        .iter()
        .find(|e| e.tasks.iter().any(|t| t.id == task.id));
    task_row(
        world,
        w,
        now,
        task,
        task_status(task, now),
        meta,
        false,
        exam,
        None,
    )
}
