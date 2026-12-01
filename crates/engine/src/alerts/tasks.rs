//! Alerts from the Tasks dataset (`alerts/tasks.ts`): a new Task (a short-window one at once), and reminders
//! before the deadline while it isn't submitted, at the times the Student chose (2 days, 1 day and 3 hours by
//! default), saying so when it's only a draft. A reminder's id carries the deadline, so a moved deadline gets
//! new reminders, and a submitted Task (or one the Student put away) has none.

use super::data::parse;
use super::shared::records::task_put_away;
use super::shared::time::{HOUR, LocalZone, clock_time, date_vars};
use super::{AlertDraft, Change, Context, PlannedAlert, text};
use edunex_core::models::{AlertKind, Route, SourceId, Task, TaskStatus};
use std::collections::HashSet;

/// A Task whose whole answer window is this short is announced at once, never grouped.
const SHORT_WINDOW: f64 = 12.0 * HOUR;

fn not_submitted(task: &Task) -> bool {
    matches!(
        task.status,
        TaskStatus::NotStarted | TaskStatus::Draft | TaskStatus::Returned
    )
}

/// `newTaskAlert`.
pub fn new_task_alert(zone: &LocalZone, task: &Task, now: f64) -> AlertDraft {
    let opens = task.opens_at.unwrap_or(now).max(now);
    let base = |title, body, urgent| AlertDraft {
        id: format!("task.new:{}", edunex_core::json::number_to_string(task.id)),
        kind: AlertKind::NewTask,
        source: SourceId::Edunex,
        title,
        body: Some(body),
        target: Route::Task { task_id: task.id },
        check_in: None,
        urgent,
    };
    if let Some(due) = task.due_at
        && due > now
        && due - opens <= SHORT_WINDOW
    {
        return base(
            text(
                "alert.shortTask",
                vec![("course", (&task.course_code).into())],
            ),
            text(
                "alert.shortTask.body",
                vec![
                    ("title", (&task.title).into()),
                    ("time", clock_time(zone, due).into()),
                ],
            ),
            Some(true),
        );
    }
    // The deadline goes along: the desktop's words leave it out, the phone's say it.
    let body = match task.due_at {
        None => text("alert.plain", vec![("title", (&task.title).into())]),
        Some(due) => {
            let (date_id, date_en) = date_vars(zone, due);
            text(
                "alert.newTask.body",
                vec![
                    ("title", (&task.title).into()),
                    ("dateId", date_id.into()),
                    ("dateEn", date_en.into()),
                    ("time", clock_time(zone, due).into()),
                ],
            )
        }
    };
    base(
        text(
            "alert.newTask",
            vec![("course", (&task.course_code).into())],
        ),
        body,
        None,
    )
}

pub fn new_tasks(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "edunex.tasks" {
        return Vec::new();
    }
    let Some(next) = parse::<Vec<Task>>(change.next) else {
        return Vec::new();
    };
    let known: HashSet<u64> = change
        .previous
        .and_then(parse::<Vec<Task>>)
        .unwrap_or_default()
        .iter()
        .map(|t| t.id.to_bits())
        .collect();
    next.iter()
        .filter(|t| {
            !known.contains(&t.id.to_bits())
                && matches!(t.status, TaskStatus::NotStarted | TaskStatus::Draft)
                && t.due_at.is_none_or(|d| d > ctx.now)
        })
        .map(|t| new_task_alert(ctx.zone, t, ctx.now))
        .collect()
}

/// Each reminder's id and title. The 24- and 3-hour ids are the ones earlier versions used.
fn reminder(hours: i64) -> (&'static str, &'static str) {
    match hours {
        48 => ("task.due48", "alert.due48"),
        24 => ("task.due24", "alert.due24"),
        3 => ("task.due3", "alert.due3"),
        _ => ("task.due1", "alert.due1"),
    }
}

/// `DEADLINE_REMINDERS`, earliest first.
const DEADLINE_REMINDERS: [i64; 4] = [48, 24, 3, 1];

pub fn deadline_reminders(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let chosen: Vec<i64> = DEADLINE_REMINDERS
        .into_iter()
        .filter(|h| ctx.settings.deadline_reminders.contains(h))
        .collect();
    let done = ctx.data.done().map_or(&[][..], Vec::as_slice);
    let mut planned = Vec::new();
    for task in ctx.data.tasks().map_or(&[][..], Vec::as_slice) {
        let Some(due) = task.due_at else { continue };
        if !not_submitted(task) || task_put_away(task, done) {
            continue;
        }
        let body_key = match task.status {
            TaskStatus::Returned => "alert.due.returned",
            TaskStatus::Draft => "alert.due.draft",
            _ => "alert.due.body",
        };
        for (i, hours) in chosen.iter().enumerate() {
            let (id, title) = reminder(*hours);
            let at = due - *hours as f64 * HOUR;
            // A reminder from before the Task opened says nothing the new-Task alert didn't (a 2-hour quiz).
            if task.opens_at.is_some_and(|opens| at < opens) {
                continue;
            }
            planned.push(PlannedAlert {
                draft: AlertDraft {
                    id: format!(
                        "{id}:{}:{}",
                        edunex_core::json::number_to_string(task.id),
                        edunex_core::json::number_to_string(due)
                    ),
                    kind: AlertKind::Deadline,
                    source: SourceId::Edunex,
                    title: text(title, vec![("course", (&task.course_code).into())]),
                    body: Some(text(body_key, vec![("title", (&task.title).into())])),
                    target: Route::Task { task_id: task.id },
                    check_in: None,
                    urgent: None,
                },
                at,
                until: due - chosen.get(i + 1).copied().unwrap_or(0) as f64 * HOUR,
            });
        }
    }
    planned
}
