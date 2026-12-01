//! Alerts from Edunex's own notification feed (`alerts/edunex-feed.ts`): ASSIGNMENT is a new Task, CONTENT a
//! new material. The feed misses many Tasks, so the Tasks dataset raises them too, under the same id; when
//! the Tasks dataset knows the Task, its version wins. A material for a course that meets today comes from
//! the materials dataset instead (./changes.rs).

use super::changes::classes_today;
use super::data::parse;
use super::tasks::new_task_alert;
use super::{AlertDraft, Change, Context, text};
use edunex_core::json::number_to_string;
use edunex_core::models::{
    AlertKind, Course, EdunexNotification, EdunexNotificationType, Route, SourceId,
};
use std::collections::HashSet;

/// Older items showing up (Edunex backfilling its list) are history, not news.
const FRESH: f64 = 3.0 * 86_400_000.0;

fn course_of(courses: &[Course], course_id: f64) -> Option<&Course> {
    courses.iter().find(|c| {
        c.edunex.course_id == course_id || c.edunex.related_course_ids.contains(&course_id)
    })
}

pub fn edunex_notifications(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "edunex.notifications" {
        return Vec::new();
    }
    let Some(next) = parse::<Vec<EdunexNotification>>(change.next) else {
        return Vec::new();
    };
    let known: HashSet<String> = change
        .previous
        .and_then(parse::<Vec<EdunexNotification>>)
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.key)
        .collect();
    let courses = ctx.data.courses().map_or(&[][..], Vec::as_slice);
    let tasks = ctx.data.tasks().map_or(&[][..], Vec::as_slice);
    let mut alerts = Vec::new();
    for item in &next {
        if known.contains(&item.key) || item.at < ctx.now - FRESH {
            continue;
        }
        if item.r#type == EdunexNotificationType::Task {
            alerts.push(match tasks.iter().find(|t| t.id == item.object_id) {
                Some(task) => new_task_alert(ctx.zone, task, ctx.now),
                None => task_from_feed(item, courses),
            });
            continue;
        }
        let course = course_of(courses, item.object_id);
        if let Some(course) = course
            && ctx.data.materials().is_some()
            && !classes_today(
                ctx.data.schedule().map(Vec::as_slice),
                &course.code,
                ctx.now,
            )
            .is_empty()
        {
            continue;
        }
        let name = course
            .map(|c| c.code.clone())
            .or_else(|| item.course_name.clone())
            .unwrap_or_else(|| "Edunex".into());
        alerts.push(AlertDraft {
            id: format!("material.new:{}", item.key),
            kind: AlertKind::NewMaterial,
            source: SourceId::Edunex,
            title: text("alert.newMaterial", vec![("course", name.into())]),
            body: Some(text("alert.plain", vec![("title", (&item.title).into())])),
            target: match course {
                Some(c) => Route::Course {
                    code: c.code.clone(),
                    tab: Some("modules".into()),
                    module: None,
                },
                None => Route::Home {},
            },
            check_in: None,
            urgent: None,
        });
    }
    alerts
}

fn task_from_feed(item: &EdunexNotification, courses: &[Course]) -> AlertDraft {
    let course = courses
        .iter()
        .find(|c| Some(&c.name) == item.course_name.as_ref());
    let name = course
        .map(|c| c.code.clone())
        .or_else(|| item.course_name.clone())
        .unwrap_or_else(|| "Edunex".into());
    AlertDraft {
        id: format!("task.new:{}", number_to_string(item.object_id)),
        kind: AlertKind::NewTask,
        source: SourceId::Edunex,
        title: text("alert.newTask", vec![("course", name.into())]),
        body: Some(text("alert.plain", vec![("title", (&item.title).into())])),
        target: Route::Task {
            task_id: item.object_id,
        },
        check_in: None,
        urgent: None,
    }
}
