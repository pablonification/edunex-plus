//! Alerts for what a lecturer says about the Student's answer (`alerts/feedback.ts`): a Task handed back
//! to work on again (urgent), and a new message from a lecturer in the thread under an answer. A message
//! the lecturer wrote as they handed the Task back is that hand-back's. A thread read for the first time
//! announces only the last three days.

use super::data::parse;
use super::shared::records::handed_back_at;
use super::{AlertDraft, Change, Context, text};
use edunex_core::course_materials::html_text;
use edunex_core::js::{collapse_spaces, is_space, js_len, js_slice_to, trim};
use edunex_core::json::number_to_string;
use edunex_core::models::{AlertKind, Route, SourceId, Task, TaskMessageFrom, TaskThread};
use std::collections::{HashMap, HashSet};

const MINUTE: f64 = 60_000.0;
const DAY: f64 = 24.0 * 60.0 * MINUTE;
const FRESH: f64 = 3.0 * DAY;
const WITH_HAND_BACK: f64 = 10.0 * MINUTE;
const QUOTE: usize = 120;

pub fn handed_back(change: &Change<'_>, _ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "edunex.tasks" {
        return Vec::new();
    }
    let (Some(previous), Some(next)) = (
        change.previous.and_then(parse::<Vec<Task>>),
        parse::<Vec<Task>>(change.next),
    ) else {
        return Vec::new();
    };
    let before: HashMap<u64, &Task> = previous.iter().map(|t| (t.id.to_bits(), t)).collect();
    let mut alerts = Vec::new();
    for task in &next {
        let Some(at) = handed_back_at(task) else {
            continue;
        };
        // A Task new to the list is the new-Task alert's.
        let Some(previous) = before.get(&task.id.to_bits()) else {
            continue;
        };
        if handed_back_at(previous) == Some(at) {
            continue;
        }
        alerts.push(AlertDraft {
            id: format!(
                "task.handedBack:{}:{}",
                number_to_string(task.id),
                number_to_string(at)
            ),
            kind: AlertKind::TaskHandedBack,
            source: SourceId::Edunex,
            title: text(
                "alert.handedBack",
                vec![("course", (&task.course_code).into())],
            ),
            body: Some(text(
                "alert.handedBack.body",
                vec![("title", (&task.title).into())],
            )),
            target: Route::Task { task_id: task.id },
            check_in: None,
            urgent: Some(true),
        });
    }
    alerts
}

/// A message as the notification quotes it: one line, at most 120 characters.
fn quote(html: &str) -> String {
    let text = trim(&collapse_spaces(&html_text(html))).to_string();
    if js_len(&text) > QUOTE {
        format!(
            "{}…",
            js_slice_to(&text, QUOTE - 1).trim_end_matches(is_space)
        )
    } else {
        text
    }
}

pub fn lecturer_messages(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "edunex.taskThreads" {
        return Vec::new();
    }
    let (Some(previous), Some(next)) = (
        change.previous.and_then(parse::<Vec<TaskThread>>),
        parse::<Vec<TaskThread>>(change.next),
    ) else {
        return Vec::new();
    };
    // A Map by answer: the last thread of an answer listed twice.
    let mut known: HashMap<u64, HashSet<u64>> = HashMap::new();
    for thread in &previous {
        known.insert(
            thread.answer_id.to_bits(),
            thread.messages.iter().map(|m| m.id.to_bits()).collect(),
        );
    }
    let mut tasks: HashMap<u64, &Task> = HashMap::new();
    for task in ctx.data.tasks().map_or(&[][..], Vec::as_slice) {
        tasks.insert(task.id.to_bits(), task);
    }
    let mut alerts = Vec::new();
    for thread in &next {
        let Some(task) = tasks.get(&thread.task_id.to_bits()) else {
            continue;
        };
        let seen = known.get(&thread.answer_id.to_bits());
        let back_at = task
            .answer
            .as_ref()
            .filter(|a| a.id == thread.answer_id)
            .and_then(|a| a.handed_back.clone().flatten())
            .map(|h| h.at);
        for message in &thread.messages {
            if message.from != TaskMessageFrom::Lecturer
                || seen.is_some_and(|s| s.contains(&message.id.to_bits()))
            {
                continue;
            }
            if seen.is_none() && message.at.is_none_or(|at| ctx.now - at > FRESH) {
                continue;
            }
            if let (Some(back), Some(at)) = (back_at, message.at)
                && (at - back).abs() <= WITH_HAND_BACK
            {
                continue;
            }
            alerts.push(AlertDraft {
                id: format!("task.comment:{}", number_to_string(message.id)),
                kind: AlertKind::TaskComment,
                source: SourceId::Edunex,
                title: text(
                    "alert.taskComment",
                    vec![("course", (&task.course_code).into())],
                ),
                body: Some(text(
                    "alert.taskComment.body",
                    vec![
                        ("title", (&task.title).into()),
                        ("text", quote(&message.html).into()),
                    ],
                )),
                target: Route::Task { task_id: task.id },
                check_in: None,
                urgent: Some(false),
            });
        }
    }
    alerts
}
