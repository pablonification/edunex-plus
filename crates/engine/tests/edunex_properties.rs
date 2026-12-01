//! Rules from Edunex's fix history held as properties (the bug ledger points at each by its name, which
//! carries the fix's commit):
//!
//! - 0fd904be (#386): an answer cut short by a dropped connection is no answer, never Edunex changing.
//! - 891eb35a (#296): a Task whose files Edunex sends as null reads as one with no files.
//! - 5c1d3e9b (#273): an answer Edunex sends without the lecturer's check reads as not checked yet.
//! - a8b89125 (#268): the Task page reads its thread at once, but not twice within half a minute.
//! - 882da31e (#96): uploads and drafts go as Edunex's website sends them (the storage path; a file kept
//!   goes back as Edunex's own record; a link however written is the same file).
//! - e390ee29: a lecturer's material keeps when it was posted and when it last changed.

use edunex_core::models::datasets as ds;
use edunex_core::models::{Task, TaskAnswer, TaskKind, TaskStatus};
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::ErrorKind;
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::edunex::client::{EdunexClient, read};
use edunex_engine::sources::edunex::course_page::fetch_materials;
use edunex_engine::sources::edunex::hand_in::{is_storage_url, storage_path};
use edunex_engine::sources::edunex::schema::Schema;
use edunex_engine::sources::edunex::task_records::{COURSE_TASKS, EdunexTask, to_task};
use edunex_engine::sources::edunex::task_threads::{FRESH, read_thread_now};
use edunex_engine::sources::source::{Datasets, MemoryContext, SourceContext};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct JumpClock(Mutex<Millis>);

impl Clock for JumpClock {
    fn now(&self) -> Millis {
        *self.0.lock().unwrap()
    }
    fn sleep_until(&self, at: Millis) {
        let mut now = self.0.lock().unwrap();
        *now = (*now).max(at);
    }
    fn real_wait(&self, at: Millis) -> Duration {
        self.sleep_until(at);
        Duration::from_millis(1)
    }
}

/// Edunex answering every GET with `answer(url)`, counting them.
struct Answering<F: Fn(&str) -> String + Send + Sync> {
    answer: F,
    asked: Mutex<Vec<String>>,
}

impl<F: Fn(&str) -> String + Send + Sync> Transport for Answering<F> {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        self.asked.lock().unwrap().push(request.url.clone());
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body: (self.answer)(&request.url),
            url: request.url.clone(),
        })
    }
}

// ---------------------------------------------------------------- generators

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        (-1_000_000i64..1_000_000).prop_map(Value::from),
        "[a-z \"\\\\{}\\[\\]:,é]{0,12}".prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 40, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
            prop::collection::btree_map("[a-z_\"{}]{1,8}", inner, 0..5)
                .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

fn object_or_list() -> impl Strategy<Value = Value> {
    json_value().prop_filter("an object or a list", |v| v.is_object() || v.is_array())
}

/// An Edunex Task record as /course/tasks sends it, with its answers.
fn task_record(files: Value, answers: Vec<Value>) -> Value {
    json!({
        "type": "tasks", "id": "117003",
        "attributes": {
            "taskable_type": "modules", "taskable_id": 450222, "name": " Tugas 02 ", "description": null,
            "files": files, "start_at": "2026-09-17T08:00:00+07:00", "end_at": "2026-10-16T23:59:00+07:00",
            "created_at": "2026-09-16T10:00:00+07:00", "updated_at": "2026-09-16T10:00:00+07:00",
            "open_status": "open", "file_required": 1, "is_lateable": true, "domain": null, "show_score": 1,
            "answers": answers,
        }
    })
}

fn parsed(record: Value) -> EdunexTask {
    let list = json!({ "meta": { "total": 1 }, "data": [record] });
    let value = read("/course/tasks", 200, &list.to_string(), &COURSE_TASKS).expect("reads");
    serde_json::from_value(value["data"][0].clone()).unwrap()
}

// ---------------------------------------------------------------- 0fd904be (#386)

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    /// Every answer that stops partway, at any point, and every empty one, is a dropped connection: Offline
    /// with no answer behind it, never Edunex changing; the whole answer reads.
    #[test]
    fn fix_0fd904be_an_answer_cut_short_is_a_dropped_connection(data in object_or_list(), cut in any::<prop::sample::Index>(), spaces in "[ \n\t]{0,3}") {
        let body = edunex_core::json::stringify(&data);
        prop_assert!(read("/course/x", 200, &body, &Schema::Unknown).is_ok());
        let chars: Vec<char> = body.chars().collect();
        let at = 1 + cut.index(chars.len() - 1);
        let short: String = chars[..at].iter().collect::<String>() + &spaces;
        if at < chars.len() {
            let error = read("/course/x", 200, &short, &Schema::Unknown).unwrap_err();
            prop_assert_eq!(error.kind, ErrorKind::Offline, "{}", short);
            prop_assert!(error.unreachable);
            prop_assert!(error.message.ends_with("came cut short"));
        }
        let error = read("/course/x", 200, &spaces, &Schema::Unknown).unwrap_err();
        prop_assert_eq!((error.kind, error.unreachable), (ErrorKind::Offline, true));
    }
}

// ---------------------------------------------------------------- 891eb35a (#296)

proptest! {
    /// Files sent as null read as no files; a list reads as that list; the Task always shows.
    #[test]
    fn fix_891eb35a_task_files_null_read_as_none(names in prop::collection::vec("[A-Za-z0-9 ._-]{0,12}", 0..4), null in any::<bool>()) {
        let files = if null { Value::Null } else {
            Value::Array(names.iter().enumerate().map(|(i, n)| json!({ "name": n, "file": format!("https://x.blob.core.windows.net/edunex/fixture-{i}") })).collect())
        };
        let item = parsed(task_record(files, vec![]));
        let task = to_task(&item, "II4091", 95326.0, None, 1_791_421_920_000).unwrap();
        prop_assert_eq!(task.files.len(), if null { 0 } else { names.len() });
        for (file, name) in task.files.iter().zip(&names) {
            let trimmed = name.trim();
            prop_assert_eq!(file.name.as_str(), if trimmed.is_empty() { "file" } else { trimmed });
        }
    }
}

// ---------------------------------------------------------------- 5c1d3e9b (#273)

fn answer(sent: bool, score: Option<f64>, verified: Option<Option<&str>>) -> Value {
    let mut answer = json!({
        "id": 9000001, "answer": "<p>x</p>", "files": [], "score": score, "is_sent": if sent { 1 } else { 0 },
        "sent_at": "2026-09-18 19:12:22", "created_at": "2026-09-18 17:15:26", "updated_at": "2026-09-18 19:12:22",
    });
    if let Some(verified) = verified {
        answer["verified_at"] = json!(verified);
    }
    answer
}

proptest! {
    /// A missing check means exactly what null does: the same Task, never in review, never handed back,
    /// and Edunex's placeholder 0 never a score.
    #[test]
    fn fix_5c1d3e9b_an_answer_without_the_lecturers_check_reads_as_not_checked(sent in any::<bool>(), score in prop::option::of(prop_oneof![Just(0.0), 0.0..100.0f64]), now in 1_790_000_000_000i64..1_793_000_000_000) {
        let missing = to_task(&parsed(task_record(json!([]), vec![answer(sent, score, None)])), "II4091", 95326.0, None, now).unwrap();
        let null = to_task(&parsed(task_record(json!([]), vec![answer(sent, score, Some(None))])), "II4091", 95326.0, None, now).unwrap();
        prop_assert_eq!(&missing, &null);
        prop_assert!(!matches!(missing.status, TaskStatus::InReview | TaskStatus::Returned));
        let a = missing.answer.unwrap();
        prop_assert_eq!(a.reviewed_at, None);
        prop_assert_eq!(a.handed_back, Some(None));
        if score == Some(0.0) {
            prop_assert_eq!(missing.score, None);
        }
    }
}

// ---------------------------------------------------------------- a8b89125 (#268)

fn answered_task(id: f64, answer_id: f64, updated: f64) -> Task {
    Task {
        id,
        course_code: "II4091".into(),
        course_id: 95326.0,
        module_id: None,
        title: "Tugas".into(),
        status: TaskStatus::Submitted,
        opens_at: None,
        due_at: Some(1_792_169_940_000.0),
        score: None,
        module: None,
        kind: TaskKind::Task,
        instructions: String::new(),
        files: vec![],
        file_required: false,
        late_allowed: true,
        closed: false,
        answer: Some(TaskAnswer {
            id: answer_id,
            sent: true,
            text: None,
            files: vec![],
            created_at: Some(updated),
            updated_at: Some(updated),
            sent_at: Some(updated),
            reviewed_at: None,
            note: Some(None),
            handed_back: Some(None),
        }),
        posted_at: None,
        edited_at: None,
        group: Some(false),
    }
}

proptest! {
    /// Asked by the Task page at any moments, the thread is read when it was never read, when half a minute
    /// passed since the last read, or when the answer changed since; otherwise not again.
    #[test]
    fn fix_a8b89125_the_task_page_reads_its_thread_at_once_but_not_twice_in_half_a_minute(steps in prop::collection::vec((0i64..90_000, any::<bool>()), 1..12)) {
        let edunex = Arc::new(Answering {
            answer: |_: &str| json!({ "data": [], "meta": { "total": 0 } }).to_string(),
            asked: Mutex::default(),
        });
        let clock = Arc::new(JumpClock(Mutex::new(1_791_421_920_000)));
        let context = MemoryContext::new(edunex.clone(), clock.clone());
        let mut updated = 1_789_000_000_000.0;
        context.set::<ds::EdunexTasks>(&vec![answered_task(117001.0, 2698258.0, updated)], &[]).unwrap();
        let client = EdunexClient::new(edunex.clone(), "t", "test", None, true);
        let mut last_read: Option<(Millis, f64)> = None;
        for (wait, changed) in steps {
            clock.sleep(wait);
            if changed {
                updated += 1000.0;
                context.set::<ds::EdunexTasks>(&vec![answered_task(117001.0, 2698258.0, updated)], &[]).unwrap();
            }
            let before = edunex.asked.lock().unwrap().len();
            read_thread_now(&*context, &client, 117001.0).unwrap();
            let read = edunex.asked.lock().unwrap().len() > before;
            let now = clock.now();
            let due = match last_read {
                None => true,
                Some((at, seen)) => seen != updated || now - at >= FRESH,
            };
            prop_assert_eq!(read, due);
            if read {
                last_read = Some((now, updated));
            }
        }
    }
}

// ---------------------------------------------------------------- 882da31e (#96)

proptest! {
    /// The website's storage path, whatever the names: the year, the course and module by id and name with
    /// spaces as "-", the Student's id, the moment, and the file's name without its extension.
    #[test]
    fn fix_882da31e_uploads_go_where_the_website_puts_them(course in "[A-Za-z][A-Za-z ]{0,20}", module in prop::option::of("[A-Za-z][A-Za-z0-9 ]{0,12}"), base in "[A-Za-z0-9][A-Za-z0-9 ]{0,12}", ext in "(pdf|docx|zip)", at in 1_767_200_400_000i64..1_798_736_400_000) {
        let file = format!("{base}.{ext}");
        let path = storage_path(at, 95326.0, &course, module.as_deref().map(|m| (450222.0, m)), 900001.0, &file);
        let squeeze = |t: &str| regex::Regex::new(r"\s+").unwrap().replace_all(t, "-").into_owned();
        let module_part = module.as_deref().map(|m| format!("450222-{}/", squeeze(m))).unwrap_or_default();
        let year = edunex_engine::sources::edunex::times::wib_time(at)[..4].to_string();
        prop_assert_eq!(path.clone(), format!("{year}/95326-{}/{module_part}task/900001/{at}_{}", squeeze(&course), squeeze(&base)));
        prop_assert!(!path.contains(' '));
        let extension = format!(".{ext}");
        prop_assert!(!path.ends_with(&extension));
    }

    /// Only Edunex's storage on Azure, over https, is ever uploaded to or attached.
    #[test]
    fn fix_882da31e_only_edunexs_storage(account in "[a-z0-9]{3,12}", path in "[a-z0-9/]{0,20}", https in any::<bool>(), azure in any::<bool>()) {
        let host = if azure { format!("{account}.blob.core.windows.net") } else { format!("{account}.example.com") };
        let url = format!("{}://{host}/{path}", if https { "https" } else { "http" });
        prop_assert_eq!(is_storage_url(&url), https && azure);
    }
}

// ---------------------------------------------------------------- e390ee29

proptest! {
    /// A material keeps when it was posted and when it last changed, each as Edunex wrote it (WIB without a
    /// zone), and who did each.
    #[test]
    fn fix_e390ee29_a_material_keeps_when_it_was_posted_and_last_changed(posted in 0i64..10_000_000, changed in 0i64..10_000_000) {
        let wib = |offset: i64| edunex_engine::sources::edunex::times::wib_time(1_787_000_000_000 + offset * 1000);
        let (created_at, updated_at) = (wib(posted), wib(posted + changed));
        let contents = json!({ "data": [{ "id": "864414", "attributes": {
            "contentable_type": "App\\Models\\Courses", "contentable_id": 95059, "name": "K1", "type": "pdf",
            "content": null, "size": "12", "created_by": "Dr. A", "updated_by": 1234,
            "created_at": created_at, "updated_at": updated_at,
        } }] });
        let edunex = Arc::new(Answering { answer: move |_: &str| contents.to_string(), asked: Mutex::default() });
        let client = EdunexClient::new(edunex, "t", "test", None, false);
        let course: edunex_core::models::Course = serde_json::from_value(json!({
            "code": "PL3032", "name": "x", "classNo": "01", "term": "2026-1",
            "edunex": { "courseId": 95059, "classId": 86836, "relatedCourseIds": [] },
        })).unwrap();
        let materials = fetch_materials(&client, &course, &[]).unwrap();
        prop_assert_eq!(materials[0].posted_at, Some((1_787_000_000_000 + posted * 1000) as f64));
        prop_assert_eq!(materials[0].updated_at, Some((1_787_000_000_000 + (posted + changed) * 1000) as f64));
        prop_assert_eq!(materials[0].created_by.clone(), Some(Some("Dr. A".to_string())));
        // A bare number is an account id, never shown.
        prop_assert_eq!(materials[0].updated_by.clone(), Some(None));
    }
}

#[test]
fn the_thread_reader_is_quiet_for_a_task_with_no_answer() {
    let edunex = Arc::new(Answering {
        answer: |_: &str| String::new(),
        asked: Mutex::default(),
    });
    let context = MemoryContext::new(edunex.clone(), Arc::new(JumpClock::default()));
    let mut task = answered_task(1.0, 2.0, 0.0);
    task.answer = None;
    context.set::<ds::EdunexTasks>(&vec![task], &[]).unwrap();
    let client = EdunexClient::new(edunex.clone(), "t", "test", None, true);
    read_thread_now(&*context, &client, 1.0).unwrap();
    assert!(edunex.asked.lock().unwrap().is_empty());
    let _: Arc<dyn SourceContext> = context;
}
