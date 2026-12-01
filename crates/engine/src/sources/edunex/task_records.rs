//! Edunex's Task records (GET /course/tasks with the Student's answers), read into the app's Tasks
//! (`edunex/task-records.ts`). Shapes verified against `test/fixtures/edunex/course-tasks.*.json`.

use super::client::EdunexClient;
use super::schema::build::*;
use super::schema::{Schema, Transform};
use super::shared::{StatusFacts, by_deadline, next_edits, task_status};
use super::times::{parse_zoned, wib_time};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::sources::source::{Datasets, SourceContext};
use edunex_core::models::datasets as ds;
use edunex_core::models::{
    Task, TaskAnswer, TaskAnswerHandedBack, TaskEdit, TaskFile, TaskKind, TaskModule,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

const HOUR: f64 = 3_600_000.0;

pub(super) static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new("^[0-9]+$").unwrap());
static DECIMAL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]+(\.[0-9]+)?$").unwrap());

/// `Id`: a whole number, or digits, as a number.
pub fn id() -> Schema {
    pipe(
        union(vec![Schema::Int, Schema::Pattern(&DIGITS, r"/^\d+$/")]),
        Transform::ToNumber,
    )
}
/// `Flag`: Edunex writes its flags as booleans or as 0/1.
fn flag() -> Schema {
    pipe(
        union(vec![Schema::Bool, Schema::LitNum(0.0), Schema::LitNum(1.0)]),
        Transform::Flag,
    )
}
/// `SubmitBit`: any other value is a vendor change, never a guess.
fn submit_bit() -> Schema {
    pipe(
        union(vec![
            Schema::LitNum(0.0),
            Schema::LitNum(1.0),
            Schema::LitStr("0"),
            Schema::LitStr("1"),
            Schema::Bool,
        ]),
        Transform::SubmitBit,
    )
}
fn score() -> Schema {
    null(union(vec![
        Schema::Number,
        pipe(
            Schema::Pattern(&DECIMAL, r"/^\d+(\.\d+)?$/"),
            Transform::ToNumber,
        ),
    ]))
}
fn time() -> Schema {
    null(Schema::String)
}
/// `CheckTime`: the lecturer's check (`verified_at`), which Edunex can leave out: missing reads as null.
fn check_time() -> Schema {
    pipe(opt(time()), Transform::OrNull)
}
fn stored_file() -> Schema {
    obj(vec![("name", Schema::String), ("file", Schema::String)])
}
/// A file in the Student's answer, kept whole: saving a draft sends Edunex's own record back.
fn answer_file() -> Schema {
    loose(vec![("name", Schema::String), ("file", Schema::String)])
}

fn edunex_answer() -> Schema {
    obj(vec![
        ("id", id()),
        ("answer", null(Schema::String)),
        ("files", arr(answer_file())),
        ("score", score()),
        ("is_sent", submit_bit()),
        ("sent_at", time()),
        ("created_at", time()),
        ("updated_at", time()),
        ("verified_at", check_time()),
        ("comment", nullish(Schema::String)),
    ])
}

fn edunex_task() -> Schema {
    obj(vec![
        ("id", id()),
        (
            "attributes",
            obj(vec![
                ("taskable_type", null(Schema::String)),
                ("taskable_id", null(Schema::Number)),
                ("course_id", opt(id())),
                ("course_name", nullish(Schema::String)),
                ("type", nullish(Schema::String)),
                ("tasks_type", nullish(Schema::String)),
                ("name", Schema::String),
                ("description", null(Schema::String)),
                ("files", pipe(null(arr(stored_file())), Transform::OrEmpty)),
                ("start_at", time()),
                ("end_at", time()),
                ("created_at", time()),
                ("updated_at", time()),
                ("open_status", Schema::String),
                ("file_required", flag()),
                ("is_lateable", flag()),
                ("domain", null(Schema::String)),
                ("show_score", flag()),
                ("answers", arr(edunex_answer())),
            ]),
        ),
    ])
}

/// `CourseTasks`.
pub static COURSE_TASKS: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![
        ("meta", obj(vec![("total", Schema::Number)])),
        ("data", arr(edunex_task())),
    ])
});

/// A field `.nullable().optional()`: left out, null, or a value.
mod nullish_field {
    pub use edunex_core::model_support::double_option::*;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoredFile {
    pub name: String,
    pub file: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdunexAnswer {
    pub id: f64,
    pub answer: Option<String>,
    /// Edunex's own record of each file, as it sent it (`looseObject`).
    pub files: Vec<Map<String, Value>>,
    pub score: Option<f64>,
    pub is_sent: bool,
    pub sent_at: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub verified_at: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "nullish_field"
    )]
    pub comment: Option<Option<String>>,
}

impl EdunexAnswer {
    /// A kept file's name and link.
    pub fn file_of(record: &Map<String, Value>) -> (&str, &str) {
        (
            record.get("name").and_then(Value::as_str).unwrap_or(""),
            record.get("file").and_then(Value::as_str).unwrap_or(""),
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdunexTaskAttributes {
    pub taskable_type: Option<String>,
    pub taskable_id: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub course_id: Option<f64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "nullish_field"
    )]
    pub course_name: Option<Option<String>>,
    #[serde(
        rename = "type",
        default,
        skip_serializing_if = "Option::is_none",
        with = "nullish_field"
    )]
    pub kind: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "nullish_field"
    )]
    pub tasks_type: Option<Option<String>>,
    pub name: String,
    pub description: Option<String>,
    pub files: Vec<StoredFile>,
    pub start_at: Option<String>,
    pub end_at: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub open_status: String,
    pub file_required: bool,
    pub is_lateable: bool,
    pub domain: Option<String>,
    pub show_score: bool,
    pub answers: Vec<EdunexAnswer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdunexTask {
    pub id: f64,
    pub attributes: EdunexTaskAttributes,
}

#[derive(Deserialize)]
struct CourseTasks {
    meta: Total,
    data: Vec<EdunexTask>,
}

#[derive(Deserialize)]
struct Total {
    total: f64,
}

fn shaped<T: serde::de::DeserializeOwned>(path: &str, value: Value) -> Result<T, EngineError> {
    // The schema passed, so the shape holds: a failure here is a mistake in the port, said as a change.
    serde_json::from_value(value)
        .map_err(|error| EngineError::new(ErrorKind::VendorChanged, format!("{path}: {error}")))
}

/// JavaScript's `String(n)` for an id or a count.
pub fn num(n: f64) -> String {
    edunex_core::json::number_to_string(n)
}

/// Every Task of one Edunex course, the Student's answers included.
pub fn fetch_course_tasks(
    client: &EdunexClient,
    course_id: f64,
    place: Place,
) -> Result<Vec<EdunexTask>, EngineError> {
    let query = [
        ("filter[course_id][is]", num(course_id)),
        ("page[limit]", "0".to_string()),
    ];
    let list: CourseTasks = shaped(
        "/course/tasks",
        client.get("/course/tasks", &query, &COURSE_TASKS, place)?,
    )?;
    // "page[limit]=0" means everything; fewer than Edunex counts would silently hide Tasks.
    if (list.data.len() as f64) < list.meta.total {
        return Err(EngineError::new(
            ErrorKind::VendorChanged,
            format!(
                "/course/tasks: {} of {} Tasks for course {}",
                list.data.len(),
                num(list.meta.total),
                num(course_id)
            ),
        ));
    }
    Ok(list.data)
}

/// In one call, the Tasks of several Edunex courses due at or after `since` on Edunex's own clock.
pub fn fetch_open_tasks(
    client: &EdunexClient,
    course_ids: &[f64],
    since: Millis,
) -> Result<Vec<EdunexTask>, EngineError> {
    let ids: Vec<String> = course_ids.iter().map(|id| num(*id)).collect();
    let query = [
        ("filter[course_id][in]", ids.join(",")),
        ("filter[end_at][gte]", wib_time(since)),
        ("page[limit]", "0".to_string()),
    ];
    let list: CourseTasks = shaped(
        "/course/tasks",
        client.get("/course/tasks", &query, &COURSE_TASKS, Place::Normal)?,
    )?;
    if (list.data.len() as f64) < list.meta.total {
        return Err(EngineError::new(
            ErrorKind::VendorChanged,
            format!(
                "/course/tasks: {} of {} open Tasks",
                list.data.len(),
                num(list.meta.total)
            ),
        ));
    }
    Ok(list.data)
}

/// A Task read back with Edunex's own records of it and of the Student's answer.
#[derive(Debug, Clone)]
pub struct TaskRecord {
    pub task: Task,
    pub record: EdunexTask,
    pub answer: Option<EdunexAnswer>,
}

/// What a Task read back needs to be known by.
#[derive(Debug, Clone)]
pub struct Known {
    pub id: f64,
    pub course_id: f64,
    pub course_code: String,
    pub module: Option<TaskModule>,
}

impl Known {
    pub fn of(task: &Task) -> Self {
        Self {
            id: task.id,
            course_id: task.course_id,
            course_code: task.course_code.clone(),
            module: task.module.clone(),
        }
    }
}

/// One Task read back from Edunex (through its course's list). None when it's gone.
pub fn read_task_record(
    client: &EdunexClient,
    known: &Known,
    now: Millis,
) -> Result<Option<TaskRecord>, EngineError> {
    let Some(record) = fetch_course_tasks(client, known.course_id, Place::Normal)?
        .into_iter()
        .find(|task| task.id == known.id)
    else {
        return Ok(None);
    };
    let task = to_task(
        &record,
        &known.course_code,
        known.course_id,
        known.module.clone(),
        now,
    )?;
    let answer = student_answer(&record.attributes.answers)?.cloned();
    Ok(Some(TaskRecord {
        task,
        record,
        answer,
    }))
}

// ---------------------------------------------------------------- times

static TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^([0-9]{4}-[0-9]{2}-[0-9]{2})[T ]([0-9]{2}:[0-9]{2}(?::[0-9]{2}(?:\.[0-9]+)?)?)(Z|[+-][0-9]{2}:?[0-9]{2})?$").unwrap()
});

fn unreadable(value: &str) -> EngineError {
    EngineError::new(
        ErrorKind::VendorChanged,
        format!("/course/tasks: unreadable time \"{value}\""),
    )
}

/// Edunex's Task times carry an offset; its answer times carry none and are WIB (UTC+7). An unreadable
/// one is a vendor change.
pub fn edunex_time(value: Option<&str>) -> Result<Option<f64>, EngineError> {
    let Some(value) = value else { return Ok(None) };
    let text = crate::html::js_trim(value);
    if text.is_empty() {
        return Ok(None);
    }
    let caps = TIME.captures(text).ok_or_else(|| unreadable(value))?;
    let offset = match caps.get(3).map(|m| m.as_str()) {
        None => "+07:00".to_string(),
        Some(zone) if zone.len() == 5 => format!("{}:{}", &zone[..3], &zone[3..]),
        Some(zone) => zone.to_ascii_uppercase(),
    };
    parse_zoned(&format!("{}T{}{offset}", &caps[1], &caps[2]))
        .map(|ms| Some(ms as f64))
        .ok_or_else(|| unreadable(value))
}

// ---------------------------------------------------------------- the app's Task

/// Edunex's category, any case: its lecturer form stores "uts" and "UAS".
fn task_kind(domain: Option<&str>) -> TaskKind {
    match domain
        .map(|d| crate::html::js_trim(d).to_lowercase())
        .as_deref()
    {
        Some("uts") => TaskKind::Uts,
        Some("uas") => TaskKind::Uas,
        _ => TaskKind::Task,
    }
}

fn has_words(text: &str) -> bool {
    !crate::html::js_trim(text).is_empty()
}

pub fn file_of(name: &str, url: &str) -> TaskFile {
    let name = crate::html::js_trim(name);
    TaskFile {
        name: if name.is_empty() { "file" } else { name }.to_string(),
        url: url.to_string(),
    }
}

/// `toTask`: Edunex's record as the app's Task, its status as of `now`.
pub fn to_task(
    item: &EdunexTask,
    course_code: &str,
    course_id: f64,
    module: Option<TaskModule>,
    now: Millis,
) -> Result<Task, EngineError> {
    let a = &item.attributes;
    let raw = student_answer(&a.answers)?;
    // Handed back: unsent again, with the lecturer's check still on it. Edunex keeps the first hand-in's sent_at.
    let back_at = match raw {
        Some(raw) if !raw.is_sent => edunex_time(raw.verified_at.as_deref())?,
        _ => None,
    };
    let answer = match raw {
        None => None,
        Some(raw) => {
            let created_at = edunex_time(raw.created_at.as_deref())?;
            let updated_at = edunex_time(raw.updated_at.as_deref())?;
            // Edunex stamps sent_at on drafts too: only the submit bit makes it a submission time.
            let sent_at = if raw.is_sent {
                match edunex_time(raw.sent_at.as_deref())? {
                    Some(at) => Some(at),
                    None => edunex_time(raw.updated_at.as_deref())?,
                }
            } else {
                None
            };
            let reviewed_at = edunex_time(raw.verified_at.as_deref())?;
            let handed_back = match back_at {
                None => None,
                Some(at) => Some(TaskAnswerHandedBack {
                    at,
                    sent_at: edunex_time(raw.sent_at.as_deref())?,
                }),
            };
            Some(TaskAnswer {
                id: raw.id,
                sent: raw.is_sent,
                text: raw.answer.clone().filter(|text| has_words(text)),
                files: raw
                    .files
                    .iter()
                    .map(|f| {
                        let (name, url) = EdunexAnswer::file_of(f);
                        file_of(name, url)
                    })
                    .collect(),
                created_at,
                updated_at,
                sent_at,
                reviewed_at,
                note: Some(raw.comment.clone().flatten().filter(|c| has_words(c))),
                handed_back: Some(handed_back),
            })
        }
    };
    let due_at = edunex_time(a.end_at.as_deref())?;
    let closed = a.open_status == "overdue";
    let score = raw.and_then(|raw| if a.show_score { shown_score(raw) } else { None });
    let status = task_status(
        &StatusFacts::new(
            answer.as_ref().map(|a| a.sent),
            answer.as_ref().is_some_and(|a| a.reviewed_at.is_some()),
            answer
                .as_ref()
                .is_some_and(|a| matches!(a.handed_back, Some(Some(_)))),
            closed,
            due_at,
            a.is_lateable,
            score,
        ),
        now as f64,
    );
    let posted_at = edunex_time(a.created_at.as_deref())?;
    let opens_at = edunex_time(a.start_at.as_deref())?;
    let updated_at = edunex_time(a.updated_at.as_deref())?;
    let sent_at = answer.as_ref().and_then(|a| a.sent_at);
    Ok(Task {
        id: item.id,
        course_code: course_code.to_string(),
        course_id,
        module_id: if a.taskable_type.as_deref() == Some("modules") {
            a.taskable_id
        } else {
            None
        },
        title: crate::html::js_trim(&a.name).to_string(),
        status,
        opens_at,
        due_at,
        score,
        module,
        kind: task_kind(a.domain.as_deref()),
        instructions: a.description.clone().unwrap_or_default(),
        files: a.files.iter().map(|f| file_of(&f.name, &f.file)).collect(),
        file_required: a.file_required,
        late_allowed: a.is_lateable,
        closed,
        answer,
        posted_at,
        edited_at: edited_at(posted_at, updated_at, sent_at),
        group: Some(is_group(a)),
    })
}

/// Anything but a personal Task is the group's to hand in.
fn is_group(a: &EdunexTaskAttributes) -> bool {
    [&a.kind, &a.tasks_type].into_iter().any(|kind| {
        kind.as_ref()
            .and_then(|k| k.as_deref())
            .map(crate::html::js_trim)
            .is_some_and(|k| !k.is_empty() && k.to_uppercase() != "PERSONAL")
    })
}

/// The score of a handed-in answer once the lecturer shows scores; Edunex's placeholder 0 only once checked.
fn shown_score(answer: &EdunexAnswer) -> Option<f64> {
    if !answer.is_sent {
        return None;
    }
    let score = answer.score?;
    if score == 0.0 && answer.verified_at.is_none() {
        None
    } else {
        Some(score)
    }
}

/// The Student's answer: the handed-in one when there is one, else the latest draft.
pub fn student_answer(answers: &[EdunexAnswer]) -> Result<Option<&EdunexAnswer>, EngineError> {
    if let Some(sent) = answers.iter().find(|a| a.is_sent) {
        return Ok(Some(sent));
    }
    if answers.len() < 2 {
        return Ok(answers.first());
    }
    let mut latest = Vec::with_capacity(answers.len());
    for answer in answers {
        latest.push((
            edunex_time(answer.updated_at.as_deref())?.unwrap_or(0.0),
            answer,
        ));
    }
    // Stable, newest first.
    latest.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap_or(std::cmp::Ordering::Equal));
    Ok(latest.first().map(|(_, answer)| *answer))
}

/// A touch in the first hour after posting is part of posting it, unless the Student had handed it in by then.
fn edited_at(posted_at: Option<f64>, updated_at: Option<f64>, sent_at: Option<f64>) -> Option<f64> {
    let (posted, updated) = (posted_at?, updated_at?);
    (updated - posted > HOUR || sent_at.is_some_and(|sent| updated > sent)).then_some(updated)
}

// ---------------------------------------------------------------- the Student's own changes

/// Tasks the Student just changed, so a sync that began before the change can't put the old state back.
#[derive(Debug, Default)]
pub struct WriteLog {
    pub count: u64,
    /// Task id → the count when the Student last changed it.
    pub tasks: HashMap<u64, u64>,
}

impl WriteLog {
    pub fn changed_at(&self, task_id: f64) -> u64 {
        self.tasks.get(&task_id.to_bits()).copied().unwrap_or(0)
    }
}

/// Something kept per engine: one per transport, as TS's WeakMaps keyed by `context.transport`.
type Kept<T> = Vec<(
    std::sync::Weak<dyn crate::http::transport::Transport>,
    Arc<T>,
)>;

pub struct PerEngine<T> {
    kept: Mutex<Kept<T>>,
}

impl<T: Default> Default for PerEngine<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Default> PerEngine<T> {
    pub const fn new() -> Self {
        Self {
            kept: Mutex::new(Vec::new()),
        }
    }

    pub fn of(&self, context: &dyn SourceContext) -> Arc<T> {
        let transport = context.transport();
        let mut kept = self.kept.lock().expect("per engine");
        kept.retain(|(weak, _)| weak.strong_count() > 0);
        if let Some((_, value)) = kept.iter().find(|(weak, _)| {
            weak.upgrade()
                .is_some_and(|t| std::ptr::addr_eq(Arc::as_ptr(&t), Arc::as_ptr(&transport)))
        }) {
            return value.clone();
        }
        let value = Arc::new(T::default());
        kept.push((Arc::downgrade(&transport), value.clone()));
        value
    }
}

static WRITE_LOGS: PerEngine<Mutex<WriteLog>> = PerEngine::new();

pub fn write_log(context: &dyn SourceContext) -> Arc<Mutex<WriteLog>> {
    WRITE_LOGS.of(context)
}

/// Stores a Task as just read back from Edunex after the Student changed it (None: it's gone).
pub fn remember(
    context: &dyn SourceContext,
    task_id: f64,
    task: Option<Task>,
) -> Result<(), EngineError> {
    {
        let log = write_log(context);
        let mut log = log.lock().expect("write log");
        log.count += 1;
        let count = log.count;
        log.tasks.insert(task_id.to_bits(), count);
    }
    let mut list: Vec<Task> = context
        .get::<ds::EdunexTasks>()
        .unwrap_or_default()
        .into_iter()
        .filter(|item| item.id != task_id)
        .collect();
    list.extend(task);
    store_tasks(context, list)
}

/// Stores the Tasks, noting first what the lecturer changed in each one Edunex says was edited, against the
/// copy kept until now. No list of edits until there's one to keep.
pub fn store_tasks(context: &dyn SourceContext, mut tasks: Vec<Task>) -> Result<(), EngineError> {
    let stored = context.get::<ds::EdunexTasks>();
    let kept_edits = context.get::<ds::EdunexTaskEdits>();
    let edits: Option<Vec<TaskEdit>> = stored.as_ref().map(|stored| {
        next_edits(
            kept_edits.as_deref().unwrap_or(&[]),
            stored,
            &tasks,
            context.clock().now() as f64,
            &super::instructions_text::instructions_text,
        )
    });
    tasks.sort_by(by_deadline);
    if let Some(edits) = edits
        && (!edits.is_empty() || kept_edits.is_some())
    {
        context.set::<ds::EdunexTaskEdits>(&edits, &[])?;
    }
    context.set::<ds::EdunexTasks>(&tasks, &[])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_times_with_and_without_a_zone() {
        let wib = |t: &str| edunex_time(Some(t)).unwrap().unwrap() as i64;
        assert_eq!(wib("2026-10-16T23:59:00+07:00"), 1_792_169_940_000);
        assert_eq!(wib("2026-09-16 15:29:06"), wib("2026-09-16T15:29:06+07:00"));
        assert_eq!(
            wib("2026-09-16t15:29:06z"),
            wib("2026-09-16T22:29:06+07:00")
        );
        assert_eq!(
            wib("2026-09-16 15:29:06+0700"),
            wib("2026-09-16T15:29:06+07:00")
        );
        assert_eq!(edunex_time(Some("  ")).unwrap(), None);
        assert_eq!(edunex_time(None).unwrap(), None);
        assert_eq!(
            edunex_time(Some("16/10/2026 23:59")).unwrap_err().message,
            "/course/tasks: unreadable time \"16/10/2026 23:59\""
        );
        assert!(edunex_time(Some("2026-10-16 23:60")).is_err());
    }
}
