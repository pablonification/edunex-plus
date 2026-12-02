//! The comment thread under each of the Student's answers (`edunex/task-threads.ts`): what a lecturer wrote
//! back. An answer's thread is read as soon as the answer changed since it was last read, and every hour
//! while its Task is recent (still taking answers, or something happened in the last three weeks); the
//! Task page asks for its own thread when it opens (#268). Read only.

use super::client::EdunexClient;
use super::dom::decode_uri_component;
use super::feeds::MINUTE;
use super::schema::Schema;
use super::schema::build::*;
use super::task_records::{edunex_time, id, num};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::sources::source::{Datasets, Feed, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::js::number_to_string as js_string;
use edunex_core::models::datasets as ds;
use edunex_core::models::{Task, TaskFile, TaskMessage, TaskMessageFrom, TaskThread};
use edunex_core::tasks::takes_answers;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Weak};

const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;
/// A Task this long past its last happening is read again only once its answer changes.
const RECENT: Millis = 21 * DAY;
/// How often a recent thread is read when nothing about its answer changed.
const AGAIN: Millis = HOUR;
/// A thread read this recently isn't read again when the Task page asks.
pub const FRESH: Millis = 30_000;

/// The recorded reply (test/fixtures/edunex/course-comments.include-user-commentable-id-*.json).
pub static COMMENTS: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![
        (
            "data",
            arr(obj(vec![
                ("id", id()),
                (
                    "attributes",
                    obj(vec![
                        ("comment", null(Schema::String)),
                        ("created_at", null(Schema::String)),
                        (
                            "user",
                            null(obj(vec![
                                ("name", null(Schema::String)),
                                ("username", nullish(Schema::String)),
                                ("level", null(Schema::String)),
                            ])),
                        ),
                        (
                            "files",
                            nullish(arr(loose(vec![
                                ("name", nullish(Schema::String)),
                                ("file_name", nullish(Schema::String)),
                                ("file", Schema::String),
                            ]))),
                        ),
                    ]),
                ),
            ])),
        ),
        ("meta", obj(vec![("total", Schema::Number)])),
    ])
});

#[derive(Deserialize)]
struct Comments {
    data: Vec<Comment>,
}

#[derive(Deserialize)]
struct Comment {
    id: f64,
    attributes: CommentAttributes,
}

#[derive(Deserialize)]
struct CommentAttributes {
    comment: Option<String>,
    created_at: Option<String>,
    user: Option<User>,
    #[serde(default)]
    files: Option<Vec<CommentFile>>,
}

#[derive(Deserialize)]
struct User {
    name: Option<String>,
    #[serde(default)]
    username: Option<String>,
    level: Option<String>,
}

#[derive(Deserialize)]
struct CommentFile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    file_name: Option<String>,
    file: String,
}

fn trimmed(text: &Option<String>) -> Option<&str> {
    text.as_deref()
        .map(crate::html::js_trim)
        .filter(|t| !t.is_empty())
}

/// The thread under one answer, oldest message first, as the website asks for it.
pub fn fetch_thread(
    client: &EdunexClient,
    answer_id: f64,
    nim: Option<&str>,
) -> Result<Vec<TaskMessage>, EngineError> {
    let query = [
        ("include", "user".to_string()),
        ("filter[commentable_type][is]", "task_answer".to_string()),
        ("filter[commentable_id][is]", num(answer_id)),
        ("sort", "-created_at".to_string()),
        ("page[limit]", "0".to_string()),
        ("page[offset]", "0".to_string()),
    ];
    let value = client.get("/course/comments", &query, &COMMENTS, Place::Normal)?;
    let reply: Comments = serde_json::from_value(value).map_err(|error| {
        EngineError::new(
            ErrorKind::VendorChanged,
            format!("/course/comments: {error}"),
        )
    })?;
    let mut messages = Vec::with_capacity(reply.data.len());
    for Comment { id, attributes: a } in reply.data {
        let student = a
            .user
            .as_ref()
            .and_then(|u| u.level.as_deref())
            .is_some_and(|level| level.to_uppercase() == "STUDENT");
        let from = if !student {
            TaskMessageFrom::Lecturer
        } else if nim.is_none() || a.user.as_ref().and_then(|u| u.username.as_deref()) == nim {
            TaskMessageFrom::Me
        } else {
            TaskMessageFrom::Student
        };
        messages.push(TaskMessage {
            id,
            at: edunex_time(a.created_at.as_deref())?,
            from,
            name: a
                .user
                .as_ref()
                .and_then(|u| trimmed(&u.name))
                .unwrap_or("-")
                .to_string(),
            html: a.comment.unwrap_or_default(),
            files: a
                .files
                .unwrap_or_default()
                .into_iter()
                .map(|file| TaskFile {
                    name: trimmed(&file.name)
                        .or_else(|| trimmed(&file.file_name))
                        .map_or_else(|| file_name(&file.file), str::to_string),
                    url: file.file,
                })
                .collect(),
        });
    }
    messages.sort_by(|x, y| {
        let d = x.at.unwrap_or(0.0) - y.at.unwrap_or(0.0);
        let d = if d == 0.0 { x.id - y.id } else { d };
        d.partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(messages)
}

/// A file's name from its link: the last part, decoded where it can be.
fn file_name(url: &str) -> String {
    let path = url.split('?').next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    let last = if last.is_empty() { "file" } else { last };
    decode_uri_component(last).unwrap_or_else(|| last.to_string())
}

fn join_part(value: Option<f64>) -> String {
    value.map(js_string).unwrap_or_default()
}

/// The answer's state that, once it moves, means its thread may have something new.
pub fn answer_seen(task: &Task) -> String {
    let Some(answer) = &task.answer else {
        return String::new();
    };
    format!(
        "{}|{}|{}|{}|{}",
        js_string(answer.id),
        answer.sent,
        join_part(answer.updated_at),
        join_part(answer.reviewed_at),
        join_part(answer.handed_back.clone().flatten().map(|back| back.at)),
    )
}

/// When something last happened to the Task or its answer, as far as the app knows.
fn last_happened(task: &Task, thread: Option<&TaskThread>) -> f64 {
    let answer = task.answer.as_ref();
    let mut moments = vec![
        task.due_at,
        answer.and_then(|a| a.updated_at),
        answer.and_then(|a| a.sent_at),
        answer.and_then(|a| a.reviewed_at),
        answer.and_then(|a| a.handed_back.clone().flatten().map(|b| b.at)),
    ];
    if let Some(thread) = thread {
        moments.extend(thread.messages.iter().map(|m| m.at));
    }
    moments.into_iter().flatten().fold(0.0, f64::max)
}

/// Whether to read this answer's thread now.
pub fn thread_due(task: &Task, thread: Option<&TaskThread>, now: Millis) -> bool {
    if task.answer.is_none() || task.group == Some(true) {
        return false;
    }
    let Some(thread) = thread.filter(|t| t.seen == answer_seen(task)) else {
        return true;
    };
    let now = now as f64;
    let recent =
        takes_answers(task, now) || now - last_happened(task, Some(thread)) < RECENT as f64;
    recent && now - thread.read_at >= AGAIN as f64
}

/// Keeps one thread just read, in place of the copy the app had.
pub fn keep_thread(context: &dyn SourceContext, thread: TaskThread) -> Result<(), EngineError> {
    let mut threads: Vec<TaskThread> = context
        .get::<ds::EdunexTaskThreads>()
        .unwrap_or_default()
        .into_iter()
        .filter(|kept| kept.answer_id != thread.answer_id)
        .collect();
    threads.push(thread);
    sort_threads(&mut threads);
    context.set::<ds::EdunexTaskThreads>(&threads, &[])?;
    Ok(())
}

fn sort_threads(threads: &mut [TaskThread]) {
    threads.sort_by(|a, b| {
        (a.task_id - b.task_id)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// Reads one Task's thread now, as the website does each time its page opens; at most every half minute.
pub fn read_thread_now(
    context: &dyn SourceContext,
    client: &EdunexClient,
    task_id: f64,
) -> Result<(), EngineError> {
    let Some(task) = context
        .get::<ds::EdunexTasks>()
        .and_then(|tasks| tasks.into_iter().find(|t| t.id == task_id))
    else {
        return Ok(());
    };
    let Some(answer) = &task.answer else {
        return Ok(());
    };
    if task.group == Some(true) {
        return Ok(());
    }
    let answer_id = answer.id;
    let kept = context
        .get::<ds::EdunexTaskThreads>()
        .and_then(|threads| threads.into_iter().find(|t| t.answer_id == answer_id));
    let now = context.clock().now();
    if kept.as_ref().is_some_and(|kept| {
        kept.seen == answer_seen(&task) && (now as f64) - kept.read_at < FRESH as f64
    }) {
        return Ok(());
    }
    let nim = context.get::<ds::EdunexAccount>().map(|a| a.nim);
    let messages = fetch_thread(client, answer_id, nim.as_deref())?;
    keep_thread(
        context,
        TaskThread {
            task_id,
            answer_id,
            messages,
            read_at: context.clock().now() as f64,
            seen: answer_seen(&task),
        },
    )
}

/// One run of "edunex.taskThreads".
pub fn run_threads(
    context: &dyn SourceContext,
    client: &EdunexClient,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let Some(tasks) = context.get::<ds::EdunexTasks>() else {
        return Ok(());
    };
    let before: HashMap<u64, TaskThread> = context
        .get::<ds::EdunexTaskThreads>()
        .unwrap_or_default()
        .into_iter()
        .map(|thread| (thread.answer_id.to_bits(), thread))
        .collect();
    let nim = context.get::<ds::EdunexAccount>().map(|a| a.nim);
    let mut threads: Vec<TaskThread> = Vec::new();
    let mut failure: Option<EngineError> = None;
    for task in &tasks {
        let Some(answer) = &task.answer else { continue };
        if task.group == Some(true) {
            continue;
        }
        let kept = before.get(&answer.id.to_bits());
        if !thread_due(task, kept, context.clock().now()) {
            threads.extend(kept.cloned());
            continue;
        }
        match fetch_thread(client, answer.id, nim.as_deref()) {
            Ok(messages) => threads.push(TaskThread {
                task_id: task.id,
                answer_id: answer.id,
                messages,
                read_at: context.clock().now() as f64,
                seen: answer_seen(task),
            }),
            Err(error) if matches!(error.kind, ErrorKind::Offline | ErrorKind::Unauthorized) => {
                return Err(error);
            }
            Err(error) => {
                // One thread failing keeps what was known of it, and is reported.
                failure.get_or_insert(error);
                threads.extend(kept.cloned());
            }
        }
        if !current() {
            return Ok(());
        }
    }
    // A thread read while this ran (the Student wrote, or the Task page asked) is newer than this run's copy.
    let meanwhile: HashMap<u64, TaskThread> = context
        .get::<ds::EdunexTaskThreads>()
        .unwrap_or_default()
        .into_iter()
        .map(|thread| (thread.answer_id.to_bits(), thread))
        .collect();
    let mut newest: Vec<TaskThread> = threads
        .into_iter()
        .map(|thread| match meanwhile.get(&thread.answer_id.to_bits()) {
            Some(other) if other.read_at > thread.read_at => other.clone(),
            _ => thread,
        })
        .collect();
    sort_threads(&mut newest);
    context.set::<ds::EdunexTaskThreads>(&newest, &[])?;
    match failure {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

pub fn register_thread_feed(context: &Arc<dyn SourceContext>, client: &EdunexClient) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let client = client.clone();
    let mut feed = Feed::new(
        "edunex.taskThreads",
        15 * MINUTE,
        2 * MINUTE,
        move |current, _| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            run_threads(&*context, &client, current)
        },
    );
    feed.priority = Priority::Later;
    // Also started by the Tasks feed each time it has read the answers, so never on a refresh's own.
    feed.background = true;
    context.feed(feed);
}
