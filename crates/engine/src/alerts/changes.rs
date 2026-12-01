//! Alerts for changes Edunex never announces (`alerts/changes.ts`, #77): a Task the lecturer edited after
//! posting it (urgent after the Student handed it in, or when its deadline was pulled in to within three
//! days; nothing when nothing the app compares changed), and material posted for a class that meets today
//! per SIX's timetable (urgent while that class is still to come or going on).

use super::data::{Keyed, parse};
use super::shared::js::sort_by;
use super::shared::records::{
    edited_after_submit, intro_module, material_posted_id, newest_edit, task_edited_id,
    task_edited_text,
};
use super::shared::time::{DAY, clock_time, wib_day};
use super::{AlertDraft, Change, Context, text};
use edunex_core::models::{
    AlertKind, ClassSession, Material, Route, SourceId, Task, TaskChange, TaskEdit,
};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

pub fn task_edits(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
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
    let edits = ctx.data.task_edits().map(Vec::as_slice);
    let mut alerts = Vec::new();
    for task in &next {
        let Some(previous) = before.get(&task.id.to_bits()) else {
            continue;
        };
        if task.edited_at.is_none() || task.edited_at == previous.edited_at {
            continue;
        }
        let edit = newest_edit(task, edits);
        // Edunex marked it changed, but nothing the app compares did: the bell lists it quietly.
        if edit.is_some_and(|e| e.changes.is_empty()) {
            continue;
        }
        let (title, body) = task_edited_text(ctx.zone, task, edit);
        alerts.push(AlertDraft {
            id: task_edited_id(task),
            kind: AlertKind::TaskEdited,
            source: SourceId::Edunex,
            title,
            body: Some(body),
            target: Route::Task { task_id: task.id },
            check_in: None,
            urgent: Some(edited_after_submit(task) || moved_earlier_soon(edit, ctx.now)),
        });
    }
    alerts
}

/// The deadline pulled in to within three days: worth hearing at once.
fn moved_earlier_soon(edit: Option<&TaskEdit>, now: f64) -> bool {
    let moved = edit.and_then(|e| {
        e.changes
            .iter()
            .find(|c| matches!(c, TaskChange::Deadline { .. }))
    });
    matches!(moved, Some(TaskChange::Deadline { from: Some(from), to: Some(to) }) if to < from && to - now <= 3.0 * DAY)
}

/// SIX's meetings of a course on the day `now` falls in (WIB).
pub fn classes_today<'a>(
    schedule: Option<&'a [ClassSession]>,
    code: &str,
    now: f64,
) -> Vec<&'a ClassSession> {
    let day = wib_day(now);
    let mut today: Vec<&ClassSession> = schedule
        .unwrap_or(&[])
        .iter()
        .filter(|s| s.course_code == code && wib_day(s.start) == day)
        .collect();
    sort_by(&mut today, &|a: &&ClassSession, b: &&ClassSession| {
        (a.start - b.start)
            .partial_cmp(&0.0)
            .unwrap_or(Ordering::Equal)
    });
    today
}

pub fn material_for_today(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "edunex.materials" {
        return Vec::new();
    }
    let (Some(previous), Some(next)) = (
        change.previous.and_then(parse::<Keyed<Vec<Material>>>),
        parse::<Keyed<Vec<Material>>>(change.next),
    ) else {
        return Vec::new();
    };
    let schedule = ctx.data.schedule().map(Vec::as_slice);
    let mut alerts = Vec::new();
    for (code, materials) in next.iter() {
        let today = classes_today(schedule, code, ctx.now);
        // Only for today's class: other new materials come from Edunex's own feed.
        let Some(first) = today.first() else { continue };
        let known: HashSet<u64> = previous
            .get(code)
            .map(|list| list.iter().map(|m| m.id.to_bits()).collect())
            .unwrap_or_default();
        let coming = today.iter().find(|s| s.end > ctx.now);
        for material in materials {
            if known.contains(&material.id.to_bits()) {
                continue;
            }
            alerts.push(AlertDraft {
                id: material_posted_id(material),
                kind: AlertKind::NewMaterial,
                source: SourceId::Edunex,
                title: text("alert.materialToday", vec![("course", code.into())]),
                body: Some(text(
                    "alert.materialToday.body",
                    vec![
                        ("title", (&material.title).into()),
                        (
                            "time",
                            clock_time(ctx.zone, coming.unwrap_or(first).start).into(),
                        ),
                    ],
                )),
                target: Route::Course {
                    code: code.clone(),
                    tab: Some("modules".into()),
                    module: Some(
                        material
                            .module_id
                            .unwrap_or_else(|| intro_module(material.course_id)),
                    ),
                },
                check_in: None,
                urgent: Some(coming.is_some()),
            });
        }
    }
    alerts
}
