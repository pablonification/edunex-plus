//! Handing a Task in (`edunex/hand-in.ts`, #73), only ever because the Student clicked: a file goes up
//! through Edunex's own upload flow (a temporary storage link, then the file), a draft is saved (Edunex's
//! answers are re-read first, so a new answer is created only when there is none), and a submit counts only
//! once Edunex says the answer is sent when the Task is read back. The requests are what Edunex's own website
//! sends (#96); every one of them is a write, so the write wall keeps them off real hosts in a build without
//! `real-writes`.

use super::answer_html::{answer_words, clean_answer};
use super::client::{EDUNEX_API, EdunexClient, TIMEOUT_MS, edunex_line};
use super::feeds::LOGIN_ME;
use super::schema::Schema;
use super::schema::build::*;
use super::shared::{FileProblem, answer_file_problem};
use super::task_records::{Known, PerEngine, TaskRecord, read_task_record, remember};
use super::task_threads::{answer_seen, fetch_thread, keep_thread, read_thread_now};
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::http::transport::{FailReason, Method, NetworkError, Request, Transport};
use crate::sources::source::{Datasets, SourceContext};
use edunex_core::js::number_to_string as js_string;
use edunex_core::models::datasets as ds;
use edunex_core::models::{Task, TaskFile, TaskThread};
use edunex_core::tasks::takes_answers;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

/// POST /blob-storage/sas answers with the links for each storage path sent.
static UPLOAD_LINKS: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![(
        "files",
        record(obj(vec![
            ("uploadUrl", Schema::Url),
            ("readUrl", Schema::Url),
        ])),
    )])
});
/// GET /course/modules/{id}?include= and GET /course/courses/{id}: a name.
pub static NAMED: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![(
        "data",
        obj(vec![("attributes", obj(vec![("name", Schema::String)]))]),
    )])
});

/// Where the website puts a Student's file on Edunex's storage (getFilePath):
/// "{year}/{courseId}-{course}/{moduleId}-{module}/task/{userId}/{ms}_{name}", spaces as "-", the file's
/// extension left off, as it does. The year is WIB's.
pub fn storage_path(
    at: i64,
    course_id: f64,
    course_name: &str,
    module: Option<(f64, &str)>,
    user_id: f64,
    file_name: &str,
) -> String {
    let dashed = |text: &str| {
        let mut out = String::with_capacity(text.len());
        let mut run = false;
        for c in text.chars() {
            if crate::html::is_js_space(c) {
                if !run {
                    out.push('-');
                }
                run = true;
            } else {
                run = false;
                out.push(c);
            }
        }
        out
    };
    let parts: Vec<&str> = file_name.split('.').collect();
    let base = parts[..parts.len() - 1].join(".");
    let module = module
        .map(|(id, name)| format!("{}-{}/", js_string(id), dashed(name)))
        .unwrap_or_default();
    let year = &super::times::wib_time(at)[..4];
    format!(
        "{year}/{}-{}/{module}task/{}/{at}_{}",
        js_string(course_id),
        dashed(course_name),
        js_string(user_id),
        dashed(&base)
    )
}

/// Where Edunex keeps files: its storage on Azure. Nothing else is uploaded to or attached.
pub fn is_storage_url(url: &str) -> bool {
    url::Url::parse(url).is_ok_and(|parsed| {
        parsed.scheme() == "https"
            && parsed
                .host_str()
                .is_some_and(|host| host.ends_with(".blob.core.windows.net"))
    })
}

/// A file's place on the storage, however Edunex writes the link (query and encoding aside).
fn place(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return url.to_string();
    };
    let Some(host) = parsed.host_str() else {
        return url.to_string();
    };
    let host = match parsed.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    match super::dom::decode_uri_component(parsed.path()) {
        Some(path) => format!("{}{path}", host.to_lowercase()),
        None => url.to_string(),
    }
}

fn same_file(a: &TaskFile, b: &TaskFile) -> bool {
    place(&a.url) == place(&b.url)
}

/// The answer holds exactly these files: each one by its link, or by its name if Edunex moved it.
fn holds_files(files: &[TaskFile], wanted: &[TaskFile]) -> bool {
    files.len() == wanted.len()
        && wanted.iter().all(|want| {
            files
                .iter()
                .any(|have| same_file(have, want) || have.name == want.name)
        })
}

fn rejected(message: impl Into<String>) -> EngineError {
    EngineError::new(ErrorKind::Rejected, message)
}

/// What the answer should hold (`HandIn`).
#[derive(Debug, Clone)]
pub struct HandIn {
    pub task_id: f64,
    pub files: Vec<TaskFile>,
    pub text: Option<String>,
}

fn positive_int(value: Option<&Value>) -> Option<f64> {
    let n = value?.as_f64()?;
    (n.fract() == 0.0 && n > 0.0 && n <= 9_007_199_254_740_991.0).then_some(n)
}

impl HandIn {
    pub fn parse(input: &Value) -> Result<HandIn, EngineError> {
        let invalid = || rejected("Not a valid hand-in");
        let task_id = positive_int(input.get("taskId")).ok_or_else(invalid)?;
        let files = input
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(invalid)?;
        if files.len() > 50 {
            return Err(invalid());
        }
        let files = files
            .iter()
            .map(|f| {
                Some(TaskFile {
                    name: f.get("name")?.as_str()?.to_string(),
                    url: f.get("url")?.as_str()?.to_string(),
                })
            })
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;
        let text = match input.get("text") {
            None => None,
            Some(Value::String(text)) if text.encode_utf16().count() <= 500_000 => {
                Some(text.clone())
            }
            Some(_) => return Err(invalid()),
        };
        Ok(HandIn {
            task_id,
            files,
            text,
        })
    }
}

/// What a draft save or a submit came to (`HandInResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct HandInResult {
    /// "saved", "submitted", "unconfirmed", "closed", "not-open" or "gone".
    pub outcome: &'static str,
    pub task: Option<Task>,
}

impl HandInResult {
    pub fn to_value(&self) -> Value {
        json!({ "outcome": self.outcome, "task": self.task })
    }
}

const GONE: HandInResult = HandInResult {
    outcome: "gone",
    task: None,
};

/// The Task as the app knows it: hand-in starts from a Task on screen.
fn known(context: &dyn SourceContext, task_id: f64) -> Result<Task, EngineError> {
    context
        .get::<ds::EdunexTasks>()
        .and_then(|tasks| tasks.into_iter().find(|t| t.id == task_id))
        .ok_or_else(|| rejected(format!("Task {} isn't known", js_string(task_id))))
}

fn read_back(
    context: &dyn SourceContext,
    client: &EdunexClient,
    task: &Task,
) -> Result<Option<TaskRecord>, EngineError> {
    read_task_record(client, &Known::of(task), context.clock().now())
}

/// The text the answer will hold: the Student's, cleaned, when they wrote it; else Edunex's own, unchanged.
fn answer_text(fresh: &TaskRecord, hand_in: &HandIn) -> String {
    match &hand_in.text {
        Some(text) => clean_answer(text),
        None => fresh
            .answer
            .as_ref()
            .and_then(|a| a.answer.clone())
            .unwrap_or_default(),
    }
}

/// Edunex's website never saves an answer without text: neither does the app.
fn needs_text(text: &str, hand_in: &HandIn) -> Result<(), EngineError> {
    let empty = if hand_in.text.is_some() {
        answer_words(text).is_empty()
    } else {
        crate::html::js_trim(text).is_empty()
    };
    if empty {
        Err(rejected("Write your answer first: Edunex needs text"))
    } else {
        Ok(())
    }
}

/// A group Task goes through the website's group pages: the app never writes a personal answer to it.
fn personal_only(task: &Task) -> Result<(), EngineError> {
    if task.group == Some(true) {
        Err(rejected("A group Task is handed in on Edunex"))
    } else {
        Ok(())
    }
}

/// Why Edunex won't take an answer now (read back just before writing), or None when it will.
fn refusal(
    context: &dyn SourceContext,
    task_id: f64,
    fresh: Option<&TaskRecord>,
) -> Result<Option<HandInResult>, EngineError> {
    let now = context.clock().now() as f64;
    let task = fresh.map(|f| &f.task);
    if let Some(task) = task {
        personal_only(task)?;
        if !task.answer.as_ref().is_some_and(|a| a.sent) && takes_answers(task, now) {
            return Ok(None);
        }
    }
    remember(context, task_id, task.cloned())?;
    let Some(task) = task else {
        return Ok(Some(GONE));
    };
    // Handed in already (on the website, or by an earlier click): the receipt is what Edunex says.
    let outcome = if task.answer.as_ref().is_some_and(|a| a.sent) {
        "submitted"
    } else if task.opens_at.is_some_and(|opens| now < opens) {
        "not-open"
    } else {
        "closed"
    };
    Ok(Some(HandInResult {
        outcome,
        task: Some(task.clone()),
    }))
}

/// Edunex refused a write: if the Task stopped taking answers meanwhile, say that; else pass the refusal on.
fn refused_midway<T>(
    context: &dyn SourceContext,
    client: &EdunexClient,
    fresh: &TaskRecord,
    work: impl FnOnce() -> Result<T, EngineError>,
) -> Result<Result<T, HandInResult>, EngineError> {
    match work() {
        Ok(value) => Ok(Ok(value)),
        Err(error) if !error.is(ErrorKind::Rejected) => Err(error),
        Err(error) => {
            let Ok(now) = read_back(context, client, &fresh.task) else {
                return Err(error);
            };
            match refusal(context, fresh.task.id, now.as_ref())? {
                Some(refused) => Ok(Err(refused)),
                None => Err(error),
            }
        }
    }
}

struct Saved {
    task: Option<Task>,
    record: Option<TaskRecord>,
    kept: bool,
}

/// Writes the draft as the website's "Save Answer" does: one request with the text and every file, creating
/// the answer when Edunex has none, else updating it. Each file kept goes back as Edunex's own record of it.
fn save_answer(
    context: &dyn SourceContext,
    session: &str,
    client: &EdunexClient,
    fresh: &TaskRecord,
    hand_in: &HandIn,
) -> Result<Saved, EngineError> {
    let mut files: Vec<Value> = Vec::with_capacity(hand_in.files.len());
    for file in &hand_in.files {
        let record = fresh.answer.as_ref().and_then(|answer| {
            answer.files.iter().find(|existing| {
                let (name, url) = super::task_records::EdunexAnswer::file_of(existing);
                same_file(
                    &TaskFile {
                        name: name.into(),
                        url: url.into(),
                    },
                    file,
                )
            })
        });
        match record {
            Some(record) => files.push(Value::Object(record.clone())),
            None if !is_storage_url(&file.url) => {
                return Err(rejected(format!("{} isn't on Edunex's storage", file.name)));
            }
            None => {
                let mut sent = Map::new();
                sent.insert("file".into(), Value::from(file.url.clone()));
                sent.insert("name".into(), Value::from(file.name.clone()));
                files.push(Value::Object(sent));
            }
        }
    }
    let text = answer_text(fresh, hand_in);
    needs_text(&text, hand_in)?;
    let body = json!({ "data": { "attributes": {
        "task_id": fresh.task.id, "files": files, "answer": text, "is_sent": 0,
    } } });
    match &fresh.task.answer {
        Some(answer) => write(
            context,
            session,
            Method::Patch,
            &format!("/course/task/answers/{}", js_string(answer.id)),
            Some(&body),
        )?,
        None => write(
            context,
            session,
            Method::Post,
            "/course/task/answers",
            Some(&body),
        )?,
    };
    let after = read_back(context, client, &fresh.task)?;
    // The words are what must have arrived; Edunex may tidy the markup around them.
    let kept = after.as_ref().is_some_and(|after| {
        after.answer.is_some()
            && !after.task.answer.as_ref().is_some_and(|a| a.sent)
            && holds_files(
                after.task.answer.as_ref().map_or(&[][..], |a| &a.files),
                &hand_in.files,
            )
            && answer_words(
                after
                    .answer
                    .as_ref()
                    .and_then(|a| a.answer.as_deref())
                    .unwrap_or(""),
            ) == answer_words(&text)
    });
    Ok(Saved {
        task: after.as_ref().map(|a| a.task.clone()),
        record: after,
        kept,
    })
}

// ---------------------------------------------------------------- one write at a time per Task

type Queues = Mutex<HashMap<u64, Arc<Mutex<()>>>>;
static QUEUES: PerEngine<Queues> = PerEngine::new();

/// One write at a time per Task: a second click waits, then re-reads, so it can't create a second answer.
fn one_at_a_time<T>(context: &dyn SourceContext, task_id: f64, work: impl FnOnce() -> T) -> T {
    let queues = QUEUES.of(context);
    let lock = queues
        .lock()
        .expect("queues")
        .entry(task_id.to_bits())
        .or_default()
        .clone();
    let _turn = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    work()
}

fn student_client(context: &dyn SourceContext, token: &str) -> EdunexClient {
    EdunexClient::new(
        context.transport(),
        token,
        &context.user_agent(),
        Some(edunex_line(context)),
        true,
    )
}

// ---------------------------------------------------------------- the actions

/// Uploads one file for a Task; the answer gets its read link when the draft is saved.
pub fn upload_file(
    context: &dyn SourceContext,
    token: &str,
    task_id: f64,
    name: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<Value, EngineError> {
    if let Some(problem) = answer_file_problem(name, bytes.len()) {
        return Err(rejected(match problem {
            FileProblem::Size => format!("{name} is over 100 MB"),
            FileProblem::Type => format!("Edunex doesn't take {name} in an answer"),
        }));
    }
    let client = student_client(context, token);
    let fresh = read_back(context, &client, &known(context, task_id)?)?
        // Not the file's fault: said as Edunex not taking the upload, never as a file that can't be read.
        .ok_or_else(|| {
            EngineError::new(
                ErrorKind::Failed,
                format!("Task {} is no longer on Edunex", js_string(task_id)),
            )
        })?;
    personal_only(&fresh.task)?;
    let a = &fresh.record.attributes;
    let course_name = match a.course_name.clone().flatten() {
        Some(name) => name,
        None => named(&client.get(
            &format!("/course/courses/{}", js_string(fresh.task.course_id)),
            &[],
            &NAMED,
            Place::Normal,
        )?),
    };
    let module = match (a.taskable_type.as_deref(), a.taskable_id) {
        (Some("modules"), Some(id)) => Some((
            id,
            named(&client.get(
                &format!("/course/modules/{}", js_string(id)),
                &[("include", String::new())],
                &NAMED,
                Place::Normal,
            )?),
        )),
        _ => None,
    };
    let me = client.get("/login/me", &[], &LOGIN_ME, Place::Normal)?;
    let path = storage_path(
        context.clock().now(),
        fresh.task.course_id,
        &course_name,
        module.as_ref().map(|(id, name)| (*id, name.as_str())),
        me["id"].as_f64().unwrap_or(f64::NAN),
        name,
    );
    let body = json!({ "files": [{ "fileName": path, "contentType": content_type, "sizeInBytes": bytes.len() }] });
    let reply = write(
        context,
        token,
        Method::Post,
        "/blob-storage/sas",
        Some(&body),
    )?;
    let links = UPLOAD_LINKS
        .parse(&reply)
        .ok()
        .and_then(|reply| reply.get("files").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    // The website reads the link by the path it sent; a reply holding just one link is that one.
    let link = links
        .get(&path)
        .or_else(|| (links.len() == 1).then(|| links.values().next()).flatten())
        .ok_or_else(|| {
            EngineError::new(
                ErrorKind::VendorChanged,
                "/blob-storage/sas: no upload link in the answer",
            )
        })?;
    let (upload, read) = (
        link["uploadUrl"].as_str().unwrap_or(""),
        link["readUrl"].as_str().unwrap_or(""),
    );
    if !is_storage_url(upload) || !is_storage_url(read) {
        return Err(EngineError::new(
            ErrorKind::VendorChanged,
            "/blob-storage/sas: the upload link isn't Edunex's storage",
        ));
    }
    put(
        &*context.transport(),
        &context.user_agent(),
        upload,
        content_type,
        bytes,
    )?;
    Ok(json!({ "name": name, "url": read, "size": bytes.len() }))
}

fn named(value: &Value) -> String {
    value["data"]["attributes"]["name"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

/// Saves the answer as a draft holding exactly these files.
pub fn save_draft(
    context: &dyn SourceContext,
    token: &str,
    hand_in: &HandIn,
) -> Result<HandInResult, EngineError> {
    one_at_a_time(context, hand_in.task_id, || {
        let client = student_client(context, token);
        let fresh = read_back(context, &client, &known(context, hand_in.task_id)?)?;
        if let Some(refused) = refusal(context, hand_in.task_id, fresh.as_ref())? {
            return Ok(refused);
        }
        let Some(fresh) = fresh else { return Ok(GONE) };
        needs_text(&answer_text(&fresh, hand_in), hand_in)?;
        let saved = match refused_midway(context, &client, &fresh, || {
            save_answer(context, token, &client, &fresh, hand_in)
        })? {
            Ok(saved) => saved,
            Err(refused) => return Ok(refused),
        };
        remember(context, hand_in.task_id, saved.task.clone())?;
        Ok(HandInResult {
            outcome: if saved.kept {
                "saved"
            } else if saved.task.is_some() {
                "unconfirmed"
            } else {
                "gone"
            },
            task: saved.task,
        })
    })
}

/// Hands the answer in: saves these files first when the answer doesn't hold exactly them, then sends it.
pub fn submit(
    context: &dyn SourceContext,
    token: &str,
    hand_in: &HandIn,
) -> Result<HandInResult, EngineError> {
    one_at_a_time(context, hand_in.task_id, || {
        let client = student_client(context, token);
        let fresh = read_back(context, &client, &known(context, hand_in.task_id)?)?;
        if let Some(refused) = refusal(context, hand_in.task_id, fresh.as_ref())? {
            return Ok(refused);
        }
        let Some(fresh) = fresh else { return Ok(GONE) };
        let text = answer_text(&fresh, hand_in);
        needs_text(&text, hand_in)?;
        if fresh.task.file_required && hand_in.files.is_empty() {
            return Err(rejected("This Task needs a file"));
        }
        let outcome =
            refused_midway(context, &client, &fresh, || {
                let mut draft = fresh.clone();
                // Saved first when Edunex's draft doesn't hold exactly this text and these files.
                let holds = fresh
                    .task
                    .answer
                    .as_ref()
                    .is_some_and(|a| holds_files(&a.files, &hand_in.files))
                    && text
                        == fresh
                            .answer
                            .as_ref()
                            .and_then(|a| a.answer.clone())
                            .unwrap_or_default();
                if !holds {
                    let saved = save_answer(context, token, &client, &fresh, hand_in)?;
                    match (saved.kept, saved.record) {
                        (true, Some(record)) => draft = record,
                        _ => {
                            remember(context, hand_in.task_id, saved.task.clone())?;
                            return Ok(HandInResult {
                                outcome: if saved.task.is_some() {
                                    "unconfirmed"
                                } else {
                                    "gone"
                                },
                                task: saved.task,
                            });
                        }
                    }
                }
                let answer_id =
                    draft.task.answer.as_ref().map(|a| a.id).ok_or_else(|| {
                        EngineError::new(ErrorKind::Failed, "Edunex lost the answer")
                    })?;
                write(
                    context,
                    token,
                    Method::Patch,
                    &format!("/course/task/answers/{}", js_string(answer_id)),
                    Some(&json!({ "data": { "attributes": { "is_sent": 1 } } })),
                )?;
                clear_export(context, token, hand_in.task_id);
                // The receipt is only what Edunex says when the Task is read back.
                let after = read_back(context, &client, &draft.task)?.map(|r| r.task);
                remember(context, hand_in.task_id, after.clone())?;
                let sent = after
                    .as_ref()
                    .is_some_and(|t| t.answer.as_ref().is_some_and(|a| a.sent));
                // A Presence taken by handing this in shows at once, not at the next half-hourly read.
                if sent {
                    context.run_now(Box::new(|feed| feed == "edunex.presence"));
                }
                Ok(HandInResult {
                    outcome: if after.is_none() {
                        "gone"
                    } else if sent {
                        "submitted"
                    } else {
                        "unconfirmed"
                    },
                    task: after,
                })
            })?;
        Ok(outcome.unwrap_or_else(|refused| refused))
    })
}

/// What writing under an answer came to (`TaskCommentResult`).
#[derive(Debug, Clone, PartialEq)]
pub struct CommentResult {
    /// "sent", "unconfirmed" or "gone".
    pub outcome: &'static str,
    pub thread: Option<TaskThread>,
}

impl CommentResult {
    pub fn to_value(&self) -> Value {
        json!({ "outcome": self.outcome, "thread": self.thread })
    }
}

/// Writes in the thread under the Student's answer, as the website's comment box does: once, and "sent" only
/// when the thread, read back, holds it.
pub fn comment(
    context: &dyn SourceContext,
    token: &str,
    task_id: f64,
    text: &str,
) -> Result<CommentResult, EngineError> {
    one_at_a_time(context, task_id, || {
        let client = student_client(context, token);
        let Some(fresh) = read_back(context, &client, &known(context, task_id)?)? else {
            remember(context, task_id, None)?;
            return Ok(CommentResult {
                outcome: "gone",
                thread: None,
            });
        };
        personal_only(&fresh.task)?;
        let answer_id = fresh
            .task
            .answer
            .as_ref()
            .map(|a| a.id)
            .ok_or_else(|| rejected("There's no answer to comment under yet"))?;
        let html = clean_answer(text);
        let words = answer_words(&html);
        if words.is_empty() {
            return Err(rejected("Write your comment first"));
        }
        let body = json!({ "data": { "attributes": {
            "comment": html, "commentable_id": answer_id, "commentable_type": "task_answer",
        } } });
        write(
            context,
            token,
            Method::Post,
            "/course/comments",
            Some(&body),
        )?;
        // Sent, but not read back: "unconfirmed", never an error, or a second try would post it twice.
        let nim = context.get::<ds::EdunexAccount>().map(|a| a.nim);
        let Ok(messages) = fetch_thread(&client, answer_id, nim.as_deref()) else {
            return Ok(CommentResult {
                outcome: "unconfirmed",
                thread: None,
            });
        };
        let sent = messages.iter().any(|m| {
            m.from == edunex_core::models::TaskMessageFrom::Me && answer_words(&m.html) == words
        });
        let thread = TaskThread {
            task_id,
            answer_id,
            messages,
            read_at: context.clock().now() as f64,
            seen: answer_seen(&fresh.task),
        };
        keep_thread(context, thread.clone())?;
        Ok(CommentResult {
            outcome: if sent { "sent" } else { "unconfirmed" },
            thread: Some(thread),
        })
    })
}

/// Reads the thread under the Student's answer now, when the Task page opens or comes back to the front.
pub fn read_thread(
    context: &dyn SourceContext,
    token: &str,
    task_id: f64,
) -> Result<Value, EngineError> {
    read_thread_now(context, &student_client(context, token), task_id)?;
    Ok(json!({}))
}

/// An action by name, with its input as the bridge carries it (`taskActions`).
pub fn act(
    name: &str,
    context: &dyn SourceContext,
    token: &str,
    input: &Value,
) -> Option<Result<Value, EngineError>> {
    let invalid = || rejected("Not a valid hand-in");
    Some(match name {
        "uploadFile" => (|| {
            let task_id = positive_int(input.get("taskId")).ok_or_else(invalid)?;
            let sized = |key: &str, max: usize| {
                input
                    .get(key)
                    .and_then(Value::as_str)
                    .filter(|s| {
                        let n = s.encode_utf16().count();
                        n >= 1 && n <= max
                    })
                    .ok_or_else(invalid)
            };
            let name = sized("name", 255)?;
            let content_type = sized("contentType", 200)?;
            let bytes = bytes_of(input.get("bytes")).ok_or_else(invalid)?;
            upload_file(context, token, task_id, name, content_type, &bytes)
        })(),
        "saveDraft" => HandIn::parse(input)
            .and_then(|hand_in| save_draft(context, token, &hand_in))
            .map(|result| result.to_value()),
        "submit" => HandIn::parse(input)
            .and_then(|hand_in| submit(context, token, &hand_in))
            .map(|result| result.to_value()),
        "comment" => (|| {
            let task_id = positive_int(input.get("taskId")).ok_or_else(invalid)?;
            let text = input
                .get("text")
                .and_then(Value::as_str)
                .filter(|t| {
                    let n = t.encode_utf16().count();
                    (1..=20_000).contains(&n)
                })
                .ok_or_else(invalid)?;
            comment(context, token, task_id, text).map(|result| result.to_value())
        })(),
        "readThread" => positive_int(input.get("taskId"))
            .ok_or_else(invalid)
            .and_then(|task_id| read_thread(context, token, task_id)),
        _ => return None,
    })
}

/// A file's content as the bridge carries it: a list of bytes.
fn bytes_of(value: Option<&Value>) -> Option<Vec<u8>> {
    value?
        .as_array()?
        .iter()
        .map(|b| b.as_u64().and_then(|b| u8::try_from(b).ok()))
        .collect()
}

// ---------------------------------------------------------------- requests

/// After a send the website clears the lecturer's cached "download all answers" file. Best effort.
fn clear_export(context: &dyn SourceContext, token: &str, task_id: f64) {
    let _ = write(
        context,
        token,
        Method::Delete,
        &format!("/blob-storage//task/{}/export", js_string(task_id)),
        None,
    );
}

/// A write the write wall stopped (a build without `real-writes`, to a real host): nothing was sent, said as
/// what it is ("ReadOnly", as the phone's QA guard says it), never as a lost connection.
fn walled(error: NetworkError) -> EngineError {
    EngineError::new(ErrorKind::ReadOnly, error.message)
}

/// A write to Edunex's API, ahead of the feeds' reads in Edunex's line. A refusal is "Rejected"; an ended
/// session "Unauthorized".
fn write(
    context: &dyn SourceContext,
    token: &str,
    method: Method,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, EngineError> {
    let mut request = Request::new(method, format!("{EDUNEX_API}{path}"))
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    request = request.header("user-agent", context.user_agent());
    if let Some(body) = body {
        request.body = Some(edunex_core::json::stringify(body).into_bytes());
    }
    request.timeout_ms = Some(TIMEOUT_MS);
    let transport = context.transport();
    let response = edunex_line(context).turn(Place::First, || {
        transport
            .request(&request)
            .map_err(|error| match error.reason {
                FailReason::Refused => walled(error),
                FailReason::Timeout => EngineError::unreachable("Edunex didn't answer in time"),
                _ => EngineError::unreachable("Edunex is unreachable"),
            })
    })?;
    let status = response.status;
    if status == 401 {
        return Err(EngineError::new(
            ErrorKind::Unauthorized,
            format!("Edunex refused {path}"),
        ));
    }
    if status == 429 || status >= 500 {
        return Err(EngineError::new(
            ErrorKind::Offline,
            format!("Edunex answered {status}"),
        ));
    }
    if status >= 400 {
        return Err(rejected(format!(
            "Edunex refused {} {path} ({status})",
            method.as_str()
        )));
    }
    Ok(serde_json::from_str(&response.body).unwrap_or(Value::Null))
}

/// The file itself goes straight to Edunex's storage with the website's headers; Edunex's sign-in never goes
/// there. "inline" lets the lecturer's browser show the file instead of downloading it.
fn put(
    transport: &dyn Transport,
    user_agent: &str,
    url: &str,
    content_type: &str,
    bytes: &[u8],
) -> Result<(), EngineError> {
    // Room for a slow connection: a minute, plus a second for every 50 KB.
    let timeout = (60_000 + bytes.len().div_ceil(50) as u64).min(30 * 60_000);
    let mut request = Request::new(Method::Put, url)
        .header("x-ms-blob-type", "BlockBlob")
        .header("content-type", content_type)
        .header("content-disposition", "inline")
        .header("user-agent", user_agent)
        .body(bytes.to_vec());
    request.timeout_ms = Some(timeout);
    let response = transport
        .request(&request)
        .map_err(|error| match error.reason {
            FailReason::Refused => walled(error),
            FailReason::Timeout => EngineError::unreachable("The upload took too long"),
            _ => EngineError::unreachable("Edunex's storage is unreachable"),
        })?;
    if !(200..300).contains(&response.status) {
        return Err(EngineError::new(
            ErrorKind::Failed,
            format!("Edunex's storage refused the file ({})", response.status),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_paths_as_the_website_writes_them() {
        assert_eq!(
            storage_path(
                1_791_421_960_000,
                95326.0,
                "Final Project Proposal",
                Some((450222.0, "Tugas")),
                900001.0,
                "Bab II.pdf"
            ),
            "2026/95326-Final-Project-Proposal/450222-Tugas/task/900001/1791421960000_Bab-II"
        );
        assert_eq!(
            storage_path(0, 1.0, "A  B", None, 2.0, "noext"),
            "1970/1-A-B/task/2/0_"
        );
        assert_eq!(
            storage_path(0, 1.0, "C", None, 2.0, "a.b.c.zip"),
            "1970/1-C/task/2/0_a.b.c"
        );
    }

    #[test]
    fn only_edunexs_storage() {
        assert!(is_storage_url(
            "https://edunexfixture.blob.core.windows.net/edunex/fixture-x"
        ));
        assert!(!is_storage_url(
            "http://edunexfixture.blob.core.windows.net/edunex/fixture-x"
        ));
        assert!(!is_storage_url("https://files.example.com/x.pdf"));
        assert!(!is_storage_url("not a url"));
    }

    #[test]
    fn the_same_file_whatever_its_query_or_encoding() {
        let file = |url: &str| TaskFile {
            name: "a".into(),
            url: url.into(),
        };
        assert!(same_file(
            &file("https://X.blob.core.windows.net/edunex/fixture-a%20b.pdf?sig=pretend"),
            &file("https://x.blob.core.windows.net/edunex/fixture-a b.pdf")
        ));
    }
}
