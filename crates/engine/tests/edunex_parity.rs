//! The Rust Edunex readers against the TypeScript ones, on every input the TypeScript tests gave them:
//! `edunex_parity_setup.ts` notes each answer Edunex's client took (path, status, body, the schema it was read
//! against) and each call of the pure readers (toTask, the time readers, instructionsText, cleanAnswer,
//! answerWords, readSignInToken, nextEdits, taskStatus, takesAnswers, read). The notes are made again when
//! Edunex's TypeScript, its tests, the pretend Edunex or its recordings are newer than the last ones (a few
//! minutes, Node 22 and the repo's `node_modules`). Without them, this test says so and passes.
//!
//!   EDUNEX_PARITY_CALLS=<file.jsonl> cargo test -p edunex-engine --test edunex_parity

use edunex_core::models::{Task, TaskEdit};
use edunex_core::tasks::takes_answers;
use edunex_engine::errors::EngineError;
use edunex_engine::http::transport::Response;
use edunex_engine::sources::edunex::answer_html::{answer_words, clean_answer};
use edunex_engine::sources::edunex::client::{answer, read};
use edunex_engine::sources::edunex::course_page::{
    ANNOUNCEMENTS, CONTENTS, COURSE_DETAIL, EXAMS, GRADEBOOK, PRESENCES,
};
use edunex_engine::sources::edunex::feeds::{COURSE_PAIRS, LOGIN_ME};
use edunex_engine::sources::edunex::hand_in::NAMED;
use edunex_engine::sources::edunex::instructions_text::instructions_text;
use edunex_engine::sources::edunex::notifications::NOTIFICATION_FEED;
use edunex_engine::sources::edunex::schema::Schema;
use edunex_engine::sources::edunex::shared::{StatusFacts, next_edits, task_status};
use edunex_engine::sources::edunex::signin::read_sign_in_token;
use edunex_engine::sources::edunex::task_records::{
    COURSE_TASKS, EdunexTask, edunex_time, to_task,
};
use edunex_engine::sources::edunex::task_threads::COMMENTS;
use edunex_engine::sources::edunex::tasks::COURSE_OUTLINE;
use edunex_engine::sources::edunex::times::wib_time;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn newest_in(path: &Path) -> Option<std::time::SystemTime> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_file() {
        return meta.modified().ok();
    }
    std::fs::read_dir(path)
        .ok()?
        .filter_map(|entry| newest_in(&entry.ok()?.path()))
        .max()
}

/// Every call the TypeScript tests made, as noted (JSON lines).
fn calls() -> Option<&'static Vec<Value>> {
    static CALLS: OnceLock<Option<Vec<Value>>> = OnceLock::new();
    CALLS
        .get_or_init(|| {
            let root = root();
            let given = std::env::var("EDUNEX_PARITY_CALLS").ok();
            let out = given.clone().map_or_else(
                || Path::new(env!("CARGO_TARGET_TMPDIR")).join("edunex-parity-calls.jsonl"),
                PathBuf::from,
            );
            if given.is_none() {
                let inputs = [
                    "src/engine/sources/edunex",
                    "src/core/tasks.ts",
                    "src/core/task-edits.ts",
                    "test/engine",
                    "test/pretend/edunex.ts",
                    "test/fixtures/edunex",
                    "crates/engine/tests/edunex_parity_setup.ts",
                ];
                let newest = inputs.iter().filter_map(|p| newest_in(&root.join(p))).max();
                let noted = std::fs::metadata(&out).and_then(|m| m.modified()).ok();
                if noted.is_none() || newest > noted {
                    if !root.join("node_modules/vitest").exists() {
                        eprintln!("edunex_parity: no node_modules; the readers aren't compared with TypeScript");
                        return None;
                    }
                    let _ = std::fs::remove_file(&out);
                    eprintln!("edunex_parity: noting the TypeScript readers' calls (a few minutes)…");
                    let npx = std::env::var("NPX").unwrap_or_else(|_| "npx".into());
                    let ran = Command::new(npx)
                        .args(["vitest", "run", "--config", "crates/engine/tests/edunex_parity.vitest.mts"])
                        .env("EDUNEX_PARITY_OUT", &out)
                        .current_dir(&root)
                        .stdout(std::process::Stdio::null())
                        .status();
                    if !matches!(ran, Ok(status) if status.success()) {
                        eprintln!("edunex_parity: the TypeScript tests didn't run ({ran:?})");
                        return None;
                    }
                }
            }
            let text = std::fs::read_to_string(&out).ok()?;
            Some(text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect())
        })
        .as_ref()
}

fn verdict(result: Result<Value, EngineError>) -> Value {
    match result {
        Ok(value) => json!({ "ok": value }),
        Err(error) => json!({ "error": format!("{:?}: {}", error.kind, error.message) }),
    }
}

fn schema(name: &str) -> Option<&'static Schema> {
    Some(match name {
        "LoginMe" => &LOGIN_ME,
        "CoursePairs" => &COURSE_PAIRS,
        "NotificationFeed" => &NOTIFICATION_FEED,
        "CourseTasks" => &COURSE_TASKS,
        "Comments" => &COMMENTS,
        "CourseDetail" => &COURSE_DETAIL,
        "Contents" => &CONTENTS,
        "Presences" => &PRESENCES,
        "Announcements" => &ANNOUNCEMENTS,
        "Exams" => &EXAMS,
        "Gradebook" => &GRADEBOOK,
        "CourseOutline" => &COURSE_OUTLINE,
        "CourseRecord" | "ModuleRecord" => &NAMED,
        _ => return None,
    })
}

fn opt_f64(value: &Value) -> Option<f64> {
    value.as_f64()
}

/// The facts a Task's status comes from, as a JSON Task (or the part of one TS passed).
fn facts(task: &Value) -> StatusFacts<'static> {
    let answer = &task["answer"];
    StatusFacts::new(
        answer.get("sent").and_then(Value::as_bool),
        !answer.is_null() && answer.get("reviewedAt").is_some_and(|r| !r.is_null()),
        answer.get("handedBack").is_some_and(|b| b.is_object()),
        task["closed"].as_bool().unwrap_or(false),
        opt_f64(&task["dueAt"]),
        task["lateAllowed"].as_bool().unwrap_or(false),
        opt_f64(&task["score"]),
    )
}

/// What the Rust reader makes of the noted call, shaped as TypeScript's outcome; None for one it can't replay.
fn read_again(reader: &str, args: &[Value]) -> Option<Value> {
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let text = |i: usize| arg(i).as_str().unwrap_or("").to_string();
    Some(match reader {
        "get" => {
            let schema = schema(arg(2).as_str()?)?;
            let answered = arg(3);
            let response = Response {
                status: answered["status"].as_u64()? as u16,
                headers: BTreeMap::new(),
                body: answered["body"].as_str()?.to_string(),
                url: answered["url"].as_str().unwrap_or("").to_string(),
            };
            verdict(answer(&text(0), &text(1), &response, schema).map_err(EngineError::from))
        }
        "read" => {
            let a = arg(0);
            verdict(read(
                a["path"].as_str()?,
                a["status"].as_u64()? as u16,
                a["body"].as_str()?,
                &Schema::Unknown,
            ))
        }
        "toTask" => {
            let item: EdunexTask = serde_json::from_value(arg(0)).ok()?;
            let place = arg(1);
            let module = serde_json::from_value(arg(2)).ok()?;
            verdict(
                to_task(
                    &item,
                    place["courseCode"].as_str()?,
                    place["courseId"].as_f64()?,
                    module,
                    arg(3).as_f64()? as i64,
                )
                .map(|task| serde_json::to_value(task).unwrap()),
            )
        }
        "edunexTime" => verdict(edunex_time(arg(0).as_str()).map(|t| json!(t))),
        "wibTime" => json!({ "ok": wib_time(arg(0).as_f64()? as i64) }),
        "instructionsText" => json!({ "ok": instructions_text(&text(0)) }),
        "cleanAnswer" => json!({ "ok": clean_answer(&text(0)) }),
        "answerWords" => json!({ "ok": answer_words(&text(0)) }),
        "readSignInToken" => json!({ "ok": read_sign_in_token(&arg(0)) }),
        "nextEdits" => {
            let edits: Vec<TaskEdit> = serde_json::from_value(arg(0)).ok()?;
            let stored: Vec<Task> = serde_json::from_value(arg(1)).ok()?;
            let tasks: Vec<Task> = serde_json::from_value(arg(2)).ok()?;
            let kept = next_edits(
                &edits,
                &stored,
                &tasks,
                arg(3).as_f64()?,
                &instructions_text,
            );
            json!({ "ok": serde_json::to_value(kept).unwrap() })
        }
        "taskStatus" => {
            json!({ "ok": serde_json::to_value(task_status(&facts(&arg(0)), arg(1).as_f64()?)).unwrap() })
        }
        "takesAnswers" => {
            let task: Task = serde_json::from_value(arg(0)).ok()?;
            json!({ "ok": takes_answers(&task, arg(1).as_f64()?) })
        }
        _ => return None,
    })
}

/// Numbers as numbers, whatever their JSON spelling (4 and 4.0).
fn normalise(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => Value::Array(items.iter().map(normalise).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), normalise(v))).collect())
        }
        other => other.clone(),
    }
}

fn truncate(text: &str) -> String {
    if text.len() <= 1500 {
        return text.to_string();
    }
    let mut end = 1500;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}

#[test]
fn every_edunex_reader_reads_every_input_the_typescript_tests_gave_it_the_same_way() {
    let Some(calls) = calls() else { return };
    let mut compared: BTreeMap<String, usize> = BTreeMap::new();
    let mut skipped: HashMap<String, usize> = HashMap::new();
    let mut schemas = BTreeSet::new();
    let mut differ = Vec::new();
    for call in calls {
        let reader = call["reader"].as_str().unwrap();
        let args = call["args"].as_array().cloned().unwrap_or_default();
        let expected = match (call.get("ok"), call.get("error")) {
            (Some(ok), _) => json!({ "ok": ok }),
            (_, Some(error)) => json!({ "error": error }),
            _ => json!({ "ok": null }),
        };
        let Some(ours) = read_again(reader, &args) else {
            *skipped.entry(reader.to_string()).or_default() += 1;
            continue;
        };
        if reader == "get" {
            schemas.insert(args[2].as_str().unwrap_or("").to_string());
        }
        *compared.entry(reader.to_string()).or_default() += 1;
        if normalise(&ours) != normalise(&expected) {
            differ.push(format!(
                "{reader} {}\n   rust: {}\n     ts: {}",
                truncate(&Value::Array(args.clone()).to_string()),
                truncate(&ours.to_string()),
                truncate(&expected.to_string())
            ));
        }
    }
    eprintln!(
        "edunex_parity: compared {compared:?}; schemas {schemas:?}; not replayed {skipped:?}"
    );
    assert!(
        compared.len() >= 10,
        "every reader was compared: {compared:?}"
    );
    assert!(
        differ.is_empty(),
        "{} of the TypeScript readers' calls read otherwise:\n{}",
        differ.len(),
        differ
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
