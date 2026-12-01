//! Edunex Tasks (`edunex/tasks.ts`, #72): every Task of the term with the Student's answers, from each
//! course's Task list (the parent class can hold Tasks too), after one quick call for the ones still open
//! across every course. Edunex's To Do feed is never read. This feed only reads.

use super::client::EdunexClient;
use super::feeds::{MINUTE, fetch_courses};
use super::schema::Schema;
use super::schema::build::*;
use super::task_records::{
    EdunexTask, fetch_course_tasks, fetch_open_tasks, num, store_tasks, to_task, write_log,
};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::sources::source::{Datasets, Feed, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::js::number_of as js_number;
use edunex_core::models::datasets as ds;
use edunex_core::models::{Course, Task, TaskModule};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, Weak};

const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;

/// A course's modules as last read, and when.
#[derive(Debug, Clone)]
pub struct Outline {
    at: Millis,
    modules: HashMap<u64, TaskModule>,
}

pub type Outlines = Arc<Mutex<HashMap<u64, Outline>>>;

/// Whether an error stops a whole run: no network, or the session ended.
fn stops_all(error: &EngineError) -> bool {
    matches!(error.kind, ErrorKind::Offline | ErrorKind::Unauthorized)
}

pub fn register_task_feeds(context: &Arc<dyn SourceContext>, client: &EdunexClient) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let client = client.clone();
    let outlines: Outlines = Arc::default();
    let mut feed = Feed::new(
        "edunex.tasks",
        15 * MINUTE,
        2 * MINUTE,
        move |current, read| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let client = client.noted(read);
            run_tasks(&*context, &client, &outlines, current)
        },
    );
    // What's due, on Beranda.
    feed.priority = Priority::Now;
    context.feed(feed);
}

/// The Tasks as stored now, but for those the Student changed since `begun`: those as read back then.
fn fresh(context: &dyn SourceContext, begun: u64, tasks: Vec<Task>) -> Vec<Task> {
    let log = write_log(context);
    let log = log.lock().expect("write log");
    let changed: Vec<bool> = tasks.iter().map(|t| log.changed_at(t.id) > begun).collect();
    drop(log);
    if !changed.iter().any(|&c| c) {
        return tasks;
    }
    let latest = context.get::<ds::EdunexTasks>().unwrap_or_default();
    tasks
        .into_iter()
        .zip(changed)
        .flat_map(|(task, changed)| {
            if changed {
                latest
                    .iter()
                    .filter(|kept| kept.id == task.id)
                    .cloned()
                    .collect()
            } else {
                vec![task]
            }
        })
        .collect()
}

/// One run of "edunex.tasks".
pub fn run_tasks(
    context: &dyn SourceContext,
    client: &EdunexClient,
    outlines: &Outlines,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let begun = write_log(context).lock().expect("write log").count;
    let courses = term_courses(context, client, current)?;
    if !current() {
        return Ok(());
    }
    // What's open and coming first, in one call, over the saved list; never on the first read after sign-in.
    if let Some(saved) = context.get::<ds::EdunexTasks>() {
        let open = fetch_open(client, &courses, &saved, context.clock().now())?;
        if !current() {
            return Ok(());
        }
        if let Some(open) = open {
            let latest = context.get::<ds::EdunexTasks>().unwrap_or(saved);
            let mut merged: Vec<Task> = latest
                .iter()
                .filter(|task| !open.iter().any(|item| item.id == task.id))
                .cloned()
                .collect();
            merged.extend(open);
            let named = with_modules(merged, &outlines.lock().expect("outlines"), &latest);
            store_tasks(context, fresh(context, begun, named))?;
            if !current() {
                return Ok(());
            }
        }
    }
    // Then every course's whole list, the truth; behind the other feeds' calls in the line.
    let previous = context.get::<ds::EdunexTasks>().unwrap_or_default();
    let mut fetched: Vec<Task> = Vec::new();
    let mut failure: Option<EngineError> = None;
    for course in &courses {
        for course_id in ids_of(course) {
            // A Task Edunex sends unreadably stops its course's list there, as TS's loop does.
            let broke = match fetch_course_tasks(client, course_id, Place::Behind) {
                Ok(items) => {
                    let now = context.clock().now();
                    let mut broke = None;
                    for item in &items {
                        if fetched.iter().any(|t| t.id == item.id) {
                            continue;
                        }
                        match to_task(item, &course.code, course_id, None, now) {
                            Ok(task) => fetched.push(task),
                            Err(error) => {
                                broke = Some(error);
                                break;
                            }
                        }
                    }
                    broke
                }
                Err(error) => Some(error),
            };
            if let Some(error) = broke {
                if stops_all(&error) {
                    return Err(error);
                }
                // One course's list failing must not hide the others' new Tasks: keep what was known of it.
                failure.get_or_insert(error);
                let kept: Vec<Task> = previous
                    .iter()
                    .filter(|t| t.course_id == course_id && !fetched.iter().any(|k| k.id == t.id))
                    .cloned()
                    .collect();
                fetched.extend(kept);
            }
            if !current() {
                return Ok(());
            }
        }
    }
    // The whole list goes to Beranda now, its modules named as last known; the outlines come after.
    let known = with_modules(fetched, &outlines.lock().expect("outlines"), &previous);
    store_tasks(context, fresh(context, begun, known.clone()))?;
    let named = name_modules(
        client,
        known.clone(),
        outlines,
        &previous,
        context.clock().now(),
        current,
    );
    if !current() {
        return Ok(());
    }
    let renamed = named.iter().zip(&known).any(|(a, b)| {
        a.module.as_ref().map(|m| (&m.name, m.index))
            != b.module.as_ref().map(|m| (&m.name, m.index))
    });
    if renamed {
        store_tasks(context, fresh(context, begun, named))?;
    }
    // The threads under the answers just read: one handed in, handed back or reviewed is read at once.
    context.run_now(Box::new(|feed| feed == "edunex.taskThreads"));
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// The class's own Edunex course first, then its parent's.
pub fn ids_of(course: &Course) -> Vec<f64> {
    std::iter::once(course.edunex.course_id)
        .chain(course.edunex.related_course_ids.iter().copied())
        .collect()
}

/// This term's courses; on the first sync after sign-in they're still on their way.
fn term_courses(
    context: &dyn SourceContext,
    client: &EdunexClient,
    current: &dyn Fn() -> bool,
) -> Result<Vec<Course>, EngineError> {
    if context.get::<ds::EdunexCourses>().is_none() {
        context.run_now_and_wait(Box::new(|feed| feed == "edunex.courses"));
    }
    // TS awaits termCourses, an async function: the run goes on a moment later, once the runs started with
    // it have reached Edunex's line.
    context.clock().hold_result();
    if let Some(courses) = context.get::<ds::EdunexCourses>() {
        return Ok(courses);
    }
    if !current() {
        return Ok(Vec::new());
    }
    fetch_courses(client)
}

/// The term's open and coming Tasks from one call for every course; None when that call didn't work.
fn fetch_open(
    client: &EdunexClient,
    courses: &[Course],
    saved: &[Task],
    now: Millis,
) -> Result<Option<Vec<Task>>, EngineError> {
    let mut places: Vec<(f64, &Course)> = Vec::new();
    for course in courses {
        for id in ids_of(course) {
            match places.iter_mut().find(|(known, _)| *known == id) {
                Some(place) => place.1 = course,
                None => places.push((id, course)),
            }
        }
    }
    if places.is_empty() {
        return Ok(None);
    }
    let ids: Vec<f64> = places.iter().map(|(id, _)| *id).collect();
    let items: Vec<EdunexTask> = match fetch_open_tasks(client, &ids, now - DAY) {
        Ok(items) => items,
        Err(error) if stops_all(&error) => return Err(error),
        Err(_) => return Ok(None),
    };
    let mut tasks: Vec<Task> = Vec::new();
    for item in &items {
        let known = saved.iter().find(|task| task.id == item.id);
        let Some(course_id) = known.map(|k| k.course_id).or(item.attributes.course_id) else {
            continue;
        };
        let Some((_, course)) = places.iter().find(|(id, _)| *id == course_id) else {
            continue;
        };
        if tasks.iter().any(|task| task.id == item.id) {
            continue;
        }
        let code = known.map_or(course.code.as_str(), |k| k.course_code.as_str());
        tasks.push(to_task(item, code, course_id, None, now)?);
    }
    Ok(Some(tasks))
}

// ---------------------------------------------------------------- module names

const OUTLINE_INCLUDE: &str = "modules,modules.activities,lecturer,lecturer.user,assistant,class";

pub static COURSE_OUTLINE: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![(
        "included",
        opt(arr(obj(vec![
            ("type", Schema::String),
            ("id", union(vec![Schema::Number, Schema::String])),
            ("attributes", record(Schema::Unknown)),
        ]))),
    )])
});
static MODULE_FIELDS: LazyLock<Schema> =
    LazyLock::new(|| obj(vec![("name", Schema::String), ("index", Schema::Number)]));

/// Names each Task's module from its course's outline: fetched once per session, and again (at most hourly)
/// when a Task sits in a module the outline doesn't list. Best effort.
fn name_modules(
    client: &EdunexClient,
    tasks: Vec<Task>,
    outlines: &Outlines,
    previous: &[Task],
    now: Millis,
    current: &dyn Fn() -> bool,
) -> Vec<Task> {
    let mut wanted: Vec<(f64, Vec<f64>)> = Vec::new();
    for task in &tasks {
        if let Some(module) = task.module_id {
            match wanted
                .iter_mut()
                .find(|(course, _)| *course == task.course_id)
            {
                Some((_, ids)) => ids.push(module),
                None => wanted.push((task.course_id, vec![module])),
            }
        }
    }
    for (course_id, module_ids) in wanted {
        let skip = outlines
            .lock()
            .expect("outlines")
            .get(&course_id.to_bits())
            .is_some_and(|known| {
                module_ids
                    .iter()
                    .all(|id| known.modules.contains_key(&id.to_bits()))
                    || now - known.at < HOUR
            });
        if skip {
            continue;
        }
        match fetch_outline(client, course_id) {
            Ok(modules) => {
                outlines
                    .lock()
                    .expect("outlines")
                    .insert(course_id.to_bits(), Outline { at: now, modules });
            }
            // A nicety: without a network the other outlines won't come either.
            Err(error) if error.is(ErrorKind::Offline) => break,
            Err(_) => {}
        }
        if !current() {
            return tasks;
        }
    }
    with_modules(tasks, &outlines.lock().expect("outlines"), previous)
}

/// Each Task's module, from the outlines read, else as it was named before.
fn with_modules(
    tasks: Vec<Task>,
    outlines: &HashMap<u64, Outline>,
    previous: &[Task],
) -> Vec<Task> {
    tasks
        .into_iter()
        .map(|mut task| {
            let read = task.module_id.and_then(|module| {
                outlines
                    .get(&task.course_id.to_bits())
                    .and_then(|outline| outline.modules.get(&module.to_bits()))
                    .cloned()
            });
            task.module = read.or_else(|| {
                previous
                    .iter()
                    .find(|p| p.id == task.id)
                    .and_then(|p| p.module.clone())
            });
            task
        })
        .collect()
}

fn fetch_outline(
    client: &EdunexClient,
    course_id: f64,
) -> Result<HashMap<u64, TaskModule>, EngineError> {
    let doc = client.get(
        &format!("/course/courses/{}", num(course_id)),
        &[("include", OUTLINE_INCLUDE.to_string())],
        &COURSE_OUTLINE,
        Place::Normal,
    )?;
    let mut modules = HashMap::new();
    for item in doc
        .get("included")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        let Some(attributes) = item.get("attributes") else {
            continue;
        };
        if item.get("type").and_then(Value::as_str) != Some("modules")
            || !MODULE_FIELDS.accepts(attributes)
        {
            continue;
        }
        let name = attributes["name"].as_str().unwrap_or("");
        let index = attributes["index"].as_f64().unwrap_or(0.0);
        modules.insert(
            js_number(&item["id"]).to_bits(),
            TaskModule {
                index,
                name: crate::html::js_trim(name).to_string(),
            },
        );
    }
    Ok(modules)
}
