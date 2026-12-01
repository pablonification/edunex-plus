//! Small rules about Tasks, the Student's records and their words, from `core/tasks.ts`, `core/done.ts`,
//! `core/needs.ts`, `core/task-edits.ts`, `core/academic.ts` and `core/models/six-records.ts`, as far as the
//! alerts use them. Copied until `crates/core` has them.

use super::time::{DAY, HOUR, LocalZone, clock_time, date_vars, day_start};
use crate::alerts::{V, text};
use edunex_core::json::number_to_string;
use edunex_core::models::*;

// ---------------------------------------------------------------- Tasks

/// The lecturer changed the Task after the Student handed it in.
pub fn edited_after_submit(task: &Task) -> bool {
    let sent_at = task
        .answer
        .as_ref()
        .filter(|a| a.sent)
        .and_then(|a| a.sent_at);
    matches!((task.edited_at, sent_at), (Some(edited), Some(sent)) if edited > sent)
}

/// When a lecturer handed the answer back to work on again; None unless it's back with the Student now.
pub fn handed_back_at(task: &Task) -> Option<f64> {
    let answer = task.answer.as_ref().filter(|a| !a.sent)?;
    answer.handed_back.clone().flatten().map(|h| h.at)
}

pub fn edunex_task_url(task_id: f64) -> String {
    format!(
        "https://edunex.itb.ac.id/assignment/take/{}",
        number_to_string(task_id)
    )
}

fn facts(parts: &[Option<String>]) -> String {
    parts
        .iter()
        .map(|p| p.clone().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("|")
}

fn opt_num(n: Option<f64>) -> Option<String> {
    n.map(number_to_string)
}

/// Whether the Student put this Task away themselves, with its facts unchanged (`taskPutAway`).
pub fn task_put_away(task: &Task, entries: &[DoneEntry]) -> bool {
    let id = format!("task:{}", number_to_string(task.id));
    let facts = facts(&[
        opt_num(task.due_at),
        Some(task.late_allowed.to_string()),
        Some(task.closed.to_string()),
        opt_num(task.edited_at),
    ]);
    entries.iter().any(|e| e.id == id && e.facts == facts)
}

/// The record of a Task's newest edit, when the app saw it happen.
pub fn newest_edit<'a>(task: &Task, edits: Option<&'a [TaskEdit]>) -> Option<&'a TaskEdit> {
    let edited = task.edited_at?;
    edits?
        .iter()
        .find(|e| e.task_id == task.id && e.at == edited)
}

/// The id the change alert and the change list share for a Task edit.
pub fn task_edited_id(task: &Task) -> String {
    let edited = task.edited_at.map_or("null".to_string(), number_to_string);
    format!("task.edited:{}:{edited}", number_to_string(task.id))
}

pub fn material_posted_id(material: &Material) -> String {
    format!("material.posted:{}", number_to_string(material.id))
}

/// The module that holds a course's intro materials: the course's id, negated.
pub fn intro_module(course_id: f64) -> f64 {
    -course_id
}

/// One date that moved and nothing else: the deadline or the opening.
fn date_move(changes: &[TaskChange]) -> Option<&TaskChange> {
    match changes {
        [only @ (TaskChange::Deadline { .. } | TaskChange::Opens { .. })] => Some(only),
        _ => None,
    }
}

/// The text of a Task edit (`taskEditedText`): title and body.
pub fn task_edited_text(
    zone: &LocalZone,
    task: &Task,
    edit: Option<&TaskEdit>,
) -> (AlertText, AlertText) {
    let after = edited_after_submit(task);
    let course = task.course_code.as_str();
    let title = task.title.as_str();
    if let Some(edit) = edit
        && edit.changes.is_empty()
    {
        return (
            text("alert.taskEdited.none", vec![("course", course.into())]),
            text("alert.taskEdited.none.body", vec![("title", title.into())]),
        );
    }
    let body = text(
        if after {
            "alert.taskEdited.afterSubmit.body"
        } else {
            "alert.plain"
        },
        vec![("title", title.into())],
    );
    let at = |key: &str, ms: f64| {
        let (date_id, date_en) = date_vars(zone, ms);
        text(
            key,
            vec![
                ("course", course.into()),
                ("dateId", date_id.into()),
                ("dateEn", date_en.into()),
                ("time", clock_time(zone, ms).into()),
            ],
        )
    };
    if let Some(change) = edit.and_then(|e| date_move(&e.changes)) {
        let title = match change {
            TaskChange::Deadline { from, to } => match (from, to) {
                (_, None) => text(
                    "alert.taskEdited.deadlineRemoved",
                    vec![("course", course.into())],
                ),
                (None, Some(to)) => at("alert.taskEdited.deadlineAdded", *to),
                (Some(from), Some(to)) => at(
                    if to < from {
                        "alert.taskEdited.deadlineEarlier"
                    } else {
                        "alert.taskEdited.deadline"
                    },
                    *to,
                ),
            },
            TaskChange::Opens { to: None, .. } => {
                text("alert.taskEdited.opensNow", vec![("course", course.into())])
            }
            TaskChange::Opens { to: Some(to), .. } => at("alert.taskEdited.opens", *to),
            _ => unreachable!("date_move gives a date"),
        };
        return (title, body);
    }
    let title_key = if after {
        "alert.taskEdited.afterSubmit"
    } else {
        "alert.taskEdited"
    };
    match edit {
        None => (text(title_key, vec![("course", course.into())]), body),
        Some(edit) => (
            text(title_key, vec![("course", course.into())]),
            text(
                if after {
                    "alert.taskEdited.count.after"
                } else {
                    "alert.taskEdited.count"
                },
                vec![
                    ("title", title.into()),
                    ("count", V::N(edit.changes.len() as f64)),
                ],
            ),
        ),
    }
}

// ---------------------------------------------------------------- grades

/// A grade that appeared or changed on the transcript (`GradeChange`).
pub struct GradeChange {
    pub term: String,
    pub code: String,
    pub name: String,
    pub from: Option<String>,
    pub to: String,
}

/// `gradeChanges`: none without an earlier read.
pub fn grade_changes(before: Option<&Transcript>, after: &Transcript) -> Vec<GradeChange> {
    let Some(before) = before else {
        return Vec::new();
    };
    let earlier = |term: &str, code: &str| {
        // A Map built in order keeps the last of a key written twice.
        before
            .terms
            .iter()
            .flat_map(|t| t.courses.iter().map(move |c| (t, c)))
            .rfind(|(t, c)| t.term == term && c.code == code)
            .map(|(_, c)| c)
    };
    let mut changes = Vec::new();
    for term in &after.terms {
        for course in &term.courses {
            let was = earlier(&term.term, &course.code);
            let from = was.and_then(|w| w.grade.clone());
            if let Some(grade) = &course.grade
                && Some(grade) != from.as_ref()
                && was.map(|w| w.standing) != Some(Standing::Unknown)
            {
                changes.push(GradeChange {
                    term: term.term.clone(),
                    code: course.code.clone(),
                    name: course.name.clone(),
                    from,
                    to: grade.clone(),
                });
            }
        }
    }
    changes
}

// ---------------------------------------------------------------- KRS

/// A step SIX shows as done: at its time, or at one the app can't read yet.
pub fn step_done(steps: &KrsSteps, step: KrsStepsUndatedItem) -> bool {
    let at = match step {
        KrsStepsUndatedItem::SentAt => steps.sent_at,
        KrsStepsUndatedItem::ApprovedAt => steps.approved_at,
        KrsStepsUndatedItem::LegalizedAt => steps.legalized_at,
    };
    at.is_some() || steps.undated.as_ref().is_some_and(|u| u.contains(&step))
}

fn step_at(steps: &KrsSteps, step: KrsStepsUndatedItem) -> Option<f64> {
    match step {
        KrsStepsUndatedItem::SentAt => steps.sent_at,
        KrsStepsUndatedItem::ApprovedAt => steps.approved_at,
        KrsStepsUndatedItem::LegalizedAt => steps.legalized_at,
    }
}

/// Something that moved on the study plan between two reads (`KrsChange`).
pub enum KrsChange {
    Step {
        kind: &'static str,
        round: &'static str,
        at: Option<f64>,
    },
    Added {
        code: String,
    },
    Removed {
        code: String,
    },
    Changed {
        code: String,
        class_no: Option<String>,
        sks: Option<f64>,
        approved: Option<bool>,
    },
}

fn differs<T: PartialEq>(was: &Option<T>, now: &Option<T>) -> bool {
    matches!((was, now), (Some(a), Some(b)) if a != b)
}

/// `krsChanges`: none without an earlier read; a new term's plan counts from empty.
pub fn krs_changes(before: Option<&KrsPlan>, after: &KrsPlan) -> Vec<KrsChange> {
    let Some(before) = before else {
        return Vec::new();
    };
    let empty = KrsSteps {
        sent_at: None,
        approved_at: None,
        legalized_at: None,
        undated: None,
    };
    let same_term = before.term == after.term;
    let mut changes = Vec::new();
    for round in ["plan", "change"] {
        let (was, now) = if round == "plan" {
            (if same_term { &before.plan } else { &empty }, &after.plan)
        } else {
            (
                if same_term {
                    before.change.as_ref().unwrap_or(&empty)
                } else {
                    &empty
                },
                after.change.as_ref().unwrap_or(&empty),
            )
        };
        for (step, kind) in [
            (KrsStepsUndatedItem::SentAt, "sent"),
            (KrsStepsUndatedItem::ApprovedAt, "approved"),
            (KrsStepsUndatedItem::LegalizedAt, "legalized"),
        ] {
            let at = step_at(now, step);
            let moved = matches!((at, step_at(was, step)), (Some(a), Some(b)) if a != b);
            if step_done(now, step) && (!step_done(was, step) || moved) {
                changes.push(KrsChange::Step { kind, round, at });
            }
        }
    }
    let mut earlier: Vec<&KrsCourse> = if same_term {
        before.courses.iter().collect()
    } else {
        Vec::new()
    };
    for course in &after.courses {
        // A Map by code: the last of a code written twice.
        match earlier.iter().rposition(|c| c.code == course.code) {
            None => changes.push(KrsChange::Added {
                code: course.code.clone(),
            }),
            Some(i) => {
                let was = earlier[i];
                if differs(&was.class_no, &course.class_no)
                    || differs(&was.sks, &course.sks)
                    || differs(&was.approved, &course.approved)
                {
                    changes.push(KrsChange::Changed {
                        code: course.code.clone(),
                        class_no: course.class_no.clone(),
                        sks: course.sks,
                        approved: course.approved,
                    });
                }
                earlier.retain(|c| c.code != course.code);
            }
        }
    }
    // What's left, each code once, in the order the Map first had them.
    let mut gone: Vec<&str> = Vec::new();
    for c in earlier {
        if !gone.contains(&c.code.as_str()) {
            gone.push(&c.code);
        }
    }
    for code in gone {
        changes.push(KrsChange::Removed {
            code: code.to_string(),
        });
    }
    changes
}

// ---------------------------------------------------------------- academic

/// A WIB clock time on a day, `offset` days later: 08:00.
pub fn wib_morning(day: &str, offset: f64) -> f64 {
    day_start(day) + offset * DAY + 8.0 * HOUR
}

/// Rupiah as Indonesians write it: "Rp5.400.000" (rounded to a whole rupiah, half away from zero).
pub fn rupiah(amount: f64) -> String {
    let rounded = amount.abs().round();
    let digits = format!("{rounded:.0}");
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(c);
    }
    let sign = if amount < 0.0 && rounded != 0.0 {
        "-"
    } else {
        ""
    };
    format!("Rp{sign}{grouped}")
}

/// "Semester {n} {years}" placeholders for a term code.
pub fn term_vars(term: &str) -> Vec<(&'static str, V)> {
    let year: f64 = term
        .get(..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or(f64::NAN);
    vec![
        ("n", term.get(5..).unwrap_or("").into()),
        (
            "years",
            format!(
                "{}/{}",
                number_to_string(year),
                number_to_string(year + 1.0)
            )
            .into(),
        ),
    ]
}

/// A WIB day ("2026-08-23") as both languages write it: "23 Agu", "23 Aug".
pub fn day_vars(day: &str) -> Vec<(&'static str, V)> {
    const ID: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month: usize = day
        .get(5..7)
        .and_then(|m| m.parse::<usize>().ok())
        .unwrap_or(0);
    let date: f64 = day
        .get(8..10)
        .and_then(|d| d.parse().ok())
        .unwrap_or(f64::NAN);
    let name = |names: &[&'static str; 12]| -> &'static str {
        month
            .checked_sub(1)
            .and_then(|m| names.get(m))
            .copied()
            .unwrap_or("undefined")
    };
    vec![
        (
            "dateId",
            format!("{} {}", number_to_string(date), name(&ID)).into(),
        ),
        (
            "dateEn",
            format!("{} {}", number_to_string(date), name(&EN)).into(),
        ),
    ]
}
