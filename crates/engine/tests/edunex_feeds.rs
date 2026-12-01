//! Edunex's feeds against the pretend Edunex, as the TypeScript tests read them (`test/engine/edunex-session`,
//! `tasks`, `task-threads`, `course-page`, `not-a-student`, `network-sign-in`, `task-changes`). What's ported is
//! what the source does with each answer; when a feed runs and how its errors become the source's status are the
//! scheduler's and the engine's (another port), so a "refresh" here runs the feeds and a status is the feed's
//! error.

mod edunex_kit;

use edunex_core::models::datasets as ds;
use edunex_core::models::{SourceAsks, Task, TaskStatus};
use edunex_engine::errors::{Detail, ErrorKind};
use edunex_engine::http::transport::{Request, Response, Transport};
use edunex_engine::sources::edunex::shared::takes_answers;
use edunex_engine::sources::edunex::times::wib_time;
use edunex_engine::sources::source::Datasets;
use edunex_kit::{HOUR, Harness, MINUTE, at, re};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// Numbers as numbers, whatever their JSON spelling (95326 and 95326.0).
fn norm(value: impl serde::Serialize) -> Value {
    fn walk(value: Value) -> Value {
        match value {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(items) => Value::Array(items.into_iter().map(walk).collect()),
            Value::Object(map) => {
                Value::Object(map.into_iter().map(|(k, v)| (k, walk(v))).collect())
            }
            other => other,
        }
    }
    walk(serde_json::to_value(value).unwrap())
}

fn status(task: &Task) -> TaskStatus {
    task.status
}

fn kind_of(h: &Harness, feed: &str) -> Option<ErrorKind> {
    h.outcomes
        .lock()
        .unwrap()
        .get(feed)
        .and_then(|o| o.as_ref().err().map(|e| e.kind))
}

fn message_of(h: &Harness, feed: &str) -> String {
    h.outcomes
        .lock()
        .unwrap()
        .get(feed)
        .and_then(|o| o.as_ref().err().map(|e| e.message.clone()))
        .unwrap_or_default()
}

fn courses(h: &Harness) -> Vec<edunex_core::models::Course> {
    h.run.context.get::<ds::EdunexCourses>().unwrap_or_default()
}

/// What Edunex's /login/me says now, as the world serves it.
fn me(h: &Harness) -> Value {
    let request = Request::get("https://api-edunex.cognisia.id/login/me")
        .header("authorization", "Bearer pretend-edunex-token");
    serde_json::from_str(&h.writes.request(&request).unwrap().body).unwrap()
}

fn set(h: &Harness, field: &str, value: Value) {
    h.world.control(
        "set",
        Some(json!({ "target": "edunex", "field": field, "value": value })),
    );
}

/// Edits every answer of `path` (a part of its URL) as Edunex would have sent it.
fn edit_answers(
    h: &Harness,
    path: &'static str,
    edit: impl Fn(&mut Value) + Send + Sync + 'static,
) {
    h.writes
        .after(move |request: &Request, mut response: Response| {
            if request.url.contains(path)
                && let Ok(mut value) = serde_json::from_str::<Value>(&response.body)
            {
                edit(&mut value);
                response.body = value.to_string();
            }
            response
        });
}

fn each_task(value: &mut Value, mut edit: impl FnMut(&mut Value)) {
    if let Some(data) = value["data"].as_array_mut() {
        data.iter_mut().for_each(&mut edit);
    }
}

// ---------------------------------------------------------------- sign-in → your courses (edunex-session)

#[test]
fn the_first_sign_in_loads_the_account_and_this_terms_courses() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let account = h.run.context.get::<ds::EdunexAccount>().unwrap();
    assert_eq!(
        (account.name.as_str(), account.nim.as_str()),
        ("Dimas Pratama", "18223901")
    );
    let courses = courses(&h);
    let codes: Vec<&str> = courses.iter().map(|c| c.code.as_str()).collect();
    assert_eq!(codes, ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"]);
    let ii4091 = courses.iter().find(|c| c.code == "II4091").unwrap();
    assert_eq!(
        (
            ii4091.name.as_str(),
            ii4091.class_no.as_deref(),
            ii4091.term.as_str()
        ),
        ("Final Project Proposal", Some("01"), "2026-1")
    );
    assert_eq!(
        norm(&ii4091.edunex),
        norm(json!({ "courseId": 95326, "classId": 87103, "relatedCourseIds": [97602] }))
    );
    assert!(h.failure().is_none());
}

#[test]
fn an_ended_session_is_unauthorized_on_the_liveness_check_and_the_data_stays_readable() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("expireSession", json!([]));
    h.refresh();
    assert_eq!(kind_of(&h, "edunex.account"), Some(ErrorKind::Unauthorized));
    assert_eq!(courses(&h).len(), 5);
}

#[test]
fn edunex_down_for_maintenance_is_offline_with_the_reason_and_the_data_kept() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("maintenance", json!([]));
    h.refresh();
    assert_eq!(kind_of(&h, "edunex.courses"), Some(ErrorKind::Offline));
    assert_eq!(message_of(&h, "edunex.courses"), "Edunex answered 503");
    assert_eq!(courses(&h).len(), 5);
    h.edunex("maintenance", json!([false]));
    h.refresh();
    assert!(h.failure().is_none());
}

#[test]
fn edunex_changing_a_field_says_so_and_keeps_the_last_good_data() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    for (breakage, says) in [
        (
            json!({ "kind": "missing-field", "field": "course_code" }),
            "/course/presences/list: 0.course_code Invalid input: expected string, received undefined",
        ),
        (
            json!({ "kind": "wrong-type", "field": "course_id" }),
            "/course/presences/list: 0.course_id Invalid input: expected number, received string",
        ),
        (
            json!({ "kind": "html" }),
            "Edunex sent something other than data for /course/presences/list",
        ),
    ] {
        h.edunex(
            "mangle",
            json!([re("^/course/presences/list$"), breakage, 1]),
        );
        assert_eq!(h.feed("edunex.courses").unwrap_err().message, says);
        assert_eq!(courses(&h).len(), 5);
    }
}

#[test]
fn an_unknown_new_field_changes_nothing() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let before = h.dataset("edunex.courses");
    h.edunex(
        "mangle",
        json!([re("^/course/presences/list$"), { "kind": "unknown-field", "field": "new_thing" }]),
    );
    h.feed("edunex.courses").unwrap();
    assert_eq!(h.dataset("edunex.courses"), before);
}

#[test]
fn an_answer_that_came_empty_or_cut_short_is_a_dropped_connection_not_a_change() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    for (breakage, how) in [("empty-body", "empty"), ("cut-short", "cut short")] {
        h.edunex(
            "mangle",
            json!([re("^/course/presences/list$"), { "kind": breakage }, 1]),
        );
        let error = h.feed("edunex.courses").unwrap_err();
        assert_eq!((error.kind, error.unreachable), (ErrorKind::Offline, true));
        assert_eq!(
            error.message,
            format!("Edunex's answer for /course/presences/list came {how}")
        );
        assert_eq!(courses(&h).len(), 5);
    }
}

#[test]
fn edunex_refusing_the_course_list_says_it_changed_something_without_signing_out() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    for status in [403, 404] {
        h.edunex("fail", json!([re("^/course/presences/list$"), status, 1]));
        let error = h.feed("edunex.courses").unwrap_err();
        assert_eq!(
            (error.kind, error.message),
            (
                ErrorKind::Failed,
                format!("Edunex answered {status} for /course/presences/list")
            )
        );
    }
    h.edunex("fail", json!([re("^/login/me$"), 429, 1]));
    let error = h.feed("edunex.account").unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::Offline, "Edunex answered 429")
    );
    // A 401 on a call other than the liveness check is that call's.
    h.edunex("fail", json!([re("^/course/presences/list$"), 401, 1]));
    assert_eq!(
        h.feed("edunex.courses").unwrap_err().kind,
        ErrorKind::Unauthorized
    );
    h.feed("edunex.account").unwrap();
}

#[test]
fn a_different_student_signing_in_never_sees_the_previous_ones_data() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let mut other = me(&h);
    other["name"] = json!("Rina Sari");
    other["code"] = json!("18224999");
    set(&h, "me", other);
    let pairs: Value = serde_json::from_str(
        &h.writes
            .request(
                &Request::get("https://api-edunex.cognisia.id/course/presences/list")
                    .header("authorization", "Bearer pretend-edunex-token"),
            )
            .unwrap()
            .body,
    )
    .unwrap();
    set(&h, "pairs", json!([pairs[0]]));
    h.feed("edunex.account").unwrap();
    // Nothing of the last Student's Edunex is left once the new one is known.
    assert!(h.dataset("edunex.tasks").is_none());
    assert!(h.dataset("edunex.courses").is_none());
    h.refresh();
    assert_eq!(
        h.run.context.get::<ds::EdunexAccount>().unwrap().nim,
        "18224999"
    );
    assert_eq!(courses(&h).len(), 1);
}

#[test]
fn a_different_student_after_the_last_signed_out_of_edunex_alone_starts_with_no_snoozes_or_handled_list()
 {
    let Some(world) = edunex_kit::World::take() else {
        return;
    };
    let saved = |nim: &str| {
        BTreeMap::from([
            ("local.owner".to_string(), json!({ "nim": nim })),
            (
                "local.done".to_string(),
                json!([{ "id": "attendance:KU5014", "facts": "out|80", "at": 0, "how": "gotIt" }]),
            ),
            (
                "local.snoozes".to_string(),
                json!([{ "id": "task:117001", "facts": "x", "until": 1 }]),
            ),
            ("local.highlights".to_string(), json!([])),
        ])
    };
    // The same Student back: their lists stay.
    let h = Harness::start(world, None, saved("18223901"));
    h.feed("edunex.account").unwrap();
    assert!(h.dataset("local.done").is_some() && h.dataset("local.snoozes").is_some());
    let world = h.world;
    // Student B on the same computer: nothing of A's.
    let h = Harness::start(world, None, saved("18223902"));
    h.feed("edunex.account").unwrap();
    assert!(
        h.dataset("local.done").is_none()
            && h.dataset("local.snoozes").is_none()
            && h.dataset("local.highlights").is_none()
    );
    assert_eq!(h.dataset("local.owner"), Some(json!({ "nim": "18223901" })));
}

// ---------------------------------------------------------------- not a student's account (#345–#352)

#[test]
fn a_lecturer_is_asked_to_sign_in_with_a_student_account() {
    let Some(world) = edunex_kit::World::take() else {
        return;
    };
    let h = Harness::start(world, None, BTreeMap::new());
    let mut lecturer = me(&h);
    lecturer.as_object_mut().unwrap().remove("code");
    lecturer["level"] = json!("LECTURER");
    lecturer["nidn"] = json!("0000000000");
    set(&h, "me", lecturer.clone());
    let error = h.feed("edunex.account").unwrap_err();
    assert_eq!(error.kind, ErrorKind::ActionNeeded);
    assert_eq!(error.detail, Detail::ActionNeeded(SourceAsks::Student));
    assert!(h.dataset("edunex.account").is_none());
    assert!(h.feed("edunex.notifications").is_err());
    assert!(h.dataset("edunex.notifications").is_none());
    // A Student's /login/me without its NIM is still a change.
    lecturer["level"] = json!("STUDENT");
    set(&h, "me", lecturer);
    assert_eq!(
        h.feed("edunex.account").unwrap_err().message,
        "/login/me: code Invalid input: expected string, received undefined"
    );
}

// ---------------------------------------------------------------- the network's own sign-in (#387)

#[test]
fn the_networks_sign_in_answering_for_edunex_is_no_connection_not_edunex_changing() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let courses_before = h.dataset("edunex.courses");
    for kind in ["page", "redirect"] {
        h.world.control(
            "set",
            Some(json!({ "target": "world", "field": "signInFirst", "value": kind })),
        );
        let error = h.feed("edunex.courses").unwrap_err();
        assert_eq!(
            (error.kind, error.unreachable),
            (ErrorKind::Offline, true),
            "{kind}: {error}"
        );
        assert!(
            error.message.starts_with("The network's sign-in ("),
            "{kind}: {error}"
        );
        assert_eq!(h.dataset("edunex.courses"), courses_before);
    }
    h.world.control(
        "set",
        Some(json!({ "target": "world", "field": "signInFirst", "value": null })),
    );
    h.feed("edunex.courses").unwrap();
}

#[test]
fn edunexs_answer_moved_to_a_page_elsewhere_that_isnt_data_is_still_edunex_changing() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.writes.after(|request: &Request, mut response: Response| {
        if request.url.contains("/course/presences/list") {
            response.body = r#"<html><head><meta http-equiv="refresh" content="0; url=https://edunex.itb.ac.id/"></head></html>"#.into();
            response.url = "https://edunex.itb.ac.id/moved".into();
        }
        response
    });
    assert_eq!(
        h.feed("edunex.courses").unwrap_err().kind,
        ErrorKind::VendorChanged
    );
}

// ---------------------------------------------------------------- Tasks with their true status (tasks)

#[test]
fn every_task_of_the_term_with_the_students_answers_soonest_deadline_first() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let statuses: BTreeMap<u64, Value> = h
        .tasks()
        .iter()
        .map(|t| (t.id as u64, serde_json::to_value(t.status).unwrap()))
        .collect();
    assert_eq!(
        serde_json::to_value(&statuses).unwrap(),
        json!({ "113986": "submitted", "117001": "submitted", "117003": "not_started", "117010": "not_started", "117023": "not_started",
                "117044": "submitted", "117432": "submitted", "117764": "not_started", "117873": "not_started", "118842": "submitted" })
    );
    let order: Vec<u64> = h.tasks().iter().map(|t| t.id as u64).collect();
    assert_eq!(
        order,
        [
            117044, 118842, 117001, 113986, 117432, 117003, 117764, 117010, 117023, 117873
        ]
    );
    let t = h.task(117_003);
    assert_eq!(
        (
            t.course_code.as_str(),
            t.course_id,
            t.module_id,
            t.title.as_str(),
            t.score
        ),
        ("II4091", 95326.0, Some(450222.0), "Tugas 02 Bab II", None)
    );
    assert!(h.failure().is_none());
    // Never Edunex's To Do feed, which has no submit status.
    assert!(
        !h.log()
            .iter()
            .any(|(_, _, path, _)| path.starts_with("/todo"))
    );
}

#[test]
fn deadlines_rules_files_and_modules_as_edunex_has_them() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let uts = h.task(117_764);
    assert_eq!(uts.due_at, Some(at("2026-10-22T23:50:00+07:00")));
    assert_eq!(uts.opens_at, Some(at("2026-09-17T08:43:00+07:00")));
    let answer = h.task(117_432).answer.unwrap();
    assert!(answer.sent);
    assert_eq!(answer.sent_at, Some(at("2026-09-16T15:29:06+07:00")));
    assert_eq!(answer.created_at, Some(at("2026-09-16T15:28:42+07:00")));
    assert_eq!(serde_json::to_value(uts.kind).unwrap(), json!("uts"));
    assert_eq!(uts.instructions, "<p>Soal lihat .pdf</p>");
    assert_eq!(
        serde_json::to_value(&uts.files).unwrap(),
        json!([{ "name": "UTS MARKOM SEM 1 2026 2027.pdf", "url": "https://edunexfixture.blob.core.windows.net/edunex/fixture-8" }])
    );
    assert!(uts.file_required && !uts.late_allowed);
    assert_eq!(
        norm(h.task(117_003).module),
        norm(json!({ "index": 5, "name": "Tugas" }))
    );
    assert_eq!(
        norm(h.task(117_873).module),
        norm(json!({ "index": 4, "name": "Production Process Innovation" }))
    );
    assert_eq!(
        norm(uts.module),
        norm(json!({ "index": 1, "name": "UTS Markom" }))
    );
    // Edited a week after posting; edited after the Student handed it in; a touch right after posting isn't.
    assert_eq!(uts.edited_at, Some(at("2026-09-24T11:11:59+07:00")));
    assert_eq!(
        h.task(117_001).edited_at,
        Some(at("2026-09-22T20:08:31+07:00"))
    );
    assert_eq!(h.task(117_044).edited_at, None);
}

#[test]
fn a_draft_is_never_a_submission_whatever_its_timestamps_say() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("draftOnWebsite", json!([117873]));
    h.refresh();
    let draft = h.task(117_873);
    assert_eq!(status(&draft), TaskStatus::Draft);
    assert!(!h.edunex("task", json!([117873]))["attributes"]["answers"][0]["sent_at"].is_null());
    let answer = draft.answer.unwrap();
    assert!(!answer.sent && answer.sent_at.is_none());
    assert_eq!(answer.files[0].name, "draf.pdf");
    assert_eq!(answer.handed_back, Some(None));
}

#[test]
fn a_new_extended_or_closed_task_shows_on_the_next_read() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let id = h
        .edunex(
            "postTask",
            json!([95059, { "name": "Tugas 1 Infrastruktur" }, { "announce": false }]),
        )
        .as_u64()
        .unwrap();
    h.feed("edunex.tasks").unwrap();
    let posted = h.task(id);
    assert_eq!(
        (
            posted.title.as_str(),
            posted.course_code.as_str(),
            posted.status
        ),
        ("Tugas 1 Infrastruktur", "PL3032", TaskStatus::NotStarted)
    );
    h.advance(3 * HOUR);
    h.edunex("moveDeadline", json!([117003, "2026-10-20T23:59:00+07:00"]));
    h.edunex("closeTask", json!([117010]));
    h.refresh();
    assert_eq!(
        h.task(117_003).due_at,
        Some(at("2026-10-20T23:59:00+07:00"))
    );
    assert_eq!(h.task(117_003).edited_at, Some(h.now() as f64));
    assert_eq!(status(&h.task(117_010)), TaskStatus::Closed);
    // The edit is noted against the copy kept until now.
    let edits = h.run.context.get::<ds::EdunexTaskEdits>().unwrap();
    assert_eq!(
        serde_json::to_value(&edits[0].changes).unwrap()[0]["kind"],
        json!("deadline")
    );
}

#[test]
fn edunex_closed_means_not_open_yet_and_categories_read_in_any_case() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let later = h.now() + 2 * HOUR;
    let id = h
        .edunex(
            "postTask",
            json!([95059, { "start_at": format!("{}+07:00", wib_time(later).replace(' ', "T")) }]),
        )
        .as_u64()
        .unwrap();
    let uas = h
        .edunex(
            "postTask",
            json!([95001, { "name": "Tugas Akhir", "domain": "UAS" }]),
        )
        .as_u64()
        .unwrap();
    let uts = h
        .edunex(
            "postTask",
            json!([95001, { "name": "Soal", "domain": "UTS" }]),
        )
        .as_u64()
        .unwrap();
    h.refresh();
    let t = h.task(id);
    assert_eq!(
        (t.status, t.closed, t.opens_at),
        (TaskStatus::NotStarted, false, Some(later as f64))
    );
    let kinds: Vec<Value> = [uas, uts, 117_764, 117_873]
        .iter()
        .map(|id| serde_json::to_value(h.task(*id).kind).unwrap())
        .collect();
    assert_eq!(
        kinds,
        [json!("uas"), json!("uts"), json!("uts"), json!("task")]
    );
}

#[test]
fn past_its_deadline_overdue_while_late_is_allowed_closed_when_it_isnt() {
    let Some(h) = Harness::signed_in(Some("2026-10-17T08:00:00+07:00")) else {
        return;
    };
    assert_eq!(status(&h.task(117_003)), TaskStatus::Overdue);
    let end = format!("{}+07:00", wib_time(h.now() + HOUR).replace(' ', "T"));
    let id = h
        .edunex(
            "postTask",
            json!([92948, { "end_at": end, "is_lateable": false }]),
        )
        .as_u64()
        .unwrap();
    h.refresh();
    assert_eq!(status(&h.task(id)), TaskStatus::NotStarted);
    h.advance(61 * MINUTE);
    h.refresh();
    assert_eq!(status(&h.task(id)), TaskStatus::Closed);
}

#[test]
fn an_answer_in_review_then_its_score_and_never_edunexs_placeholder_0() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("reviewAnswer", json!([117001]));
    h.refresh();
    assert_eq!(
        (status(&h.task(117_001)), h.task(117_001).score),
        (TaskStatus::InReview, None)
    );
    h.edunex("publishScore", json!([117001, 88]));
    h.refresh();
    assert_eq!(
        (status(&h.task(117_001)), h.task(117_001).score),
        (TaskStatus::Submitted, Some(88.0))
    );
    h.edunex("publishScore", json!([117044, 0]));
    h.refresh();
    assert_eq!(
        (status(&h.task(117_044)), h.task(117_044).score),
        (TaskStatus::Submitted, None)
    );
    h.edunex("reviewAnswer", json!([117044]));
    h.refresh();
    assert_eq!(
        (status(&h.task(117_044)), h.task(117_044).score),
        (TaskStatus::Submitted, Some(0.0))
    );
}

#[test]
fn an_answer_sent_without_the_lecturers_check_at_all_and_files_sent_as_null_still_read() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("publishScore", json!([117044, 0]));
    h.edunex("draftOnWebsite", json!([117873]));
    // No `verified_at` key, not even null; `files: null` where others have []: as Students' reports showed.
    edit_answers(&h, "/course/tasks?", |value| {
        each_task(value, |task| {
            if task["id"] == json!("117044") {
                task["attributes"]["files"] = Value::Null;
            }
            for answer in task["attributes"]["answers"]
                .as_array_mut()
                .into_iter()
                .flatten()
            {
                answer.as_object_mut().unwrap().remove("verified_at");
            }
        })
    });
    h.refresh();
    assert!(h.failure().is_none());
    assert_eq!(h.tasks().len(), 10);
    let handed_in = h.task(117_044);
    assert_eq!(
        (handed_in.status, handed_in.score),
        (TaskStatus::Submitted, None)
    );
    assert!(handed_in.files.is_empty());
    assert_eq!(handed_in.answer.unwrap().reviewed_at, None);
    let draft = h.task(117_873);
    assert_eq!(draft.status, TaskStatus::Draft);
    assert_eq!(draft.answer.unwrap().handed_back, Some(None));
}

#[test]
fn submitted_on_the_website_two_answers_and_a_task_in_the_parent_class() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("submitOnWebsite", json!([117873]));
    h.edunex("draftOnWebsite", json!([117432, "later-draft.pdf"]));
    let parent = h
        .edunex("postTask", json!([97602, { "name": "Tugas Kelas Induk" }]))
        .as_u64()
        .unwrap();
    h.refresh();
    let submitted = h.task(117_873);
    assert_eq!(submitted.status, TaskStatus::Submitted);
    assert_eq!(
        submitted.answer.unwrap().sent_at,
        Some((h.now() - h.now() % 1000) as f64)
    );
    // Two answers on Edunex for one Task: the handed-in one counts.
    let two = h.task(117_432);
    assert_eq!(two.status, TaskStatus::Submitted);
    assert_eq!(
        two.answer.unwrap().files[0].name,
        "TUGAS IMPACT ON INNOVATION THE ECONOMY - 18223901.pdf"
    );
    let t = h.task(parent);
    assert_eq!((t.course_code.as_str(), t.course_id), ("II4091", 97602.0));
    // A course with no Tasks is simply empty; its parent class's list is read too.
    assert!(!h.tasks().iter().any(|t| t.course_code == "PL3032"));
    assert!(
        h.log()
            .iter()
            .any(|(_, _, p, _)| p.contains("filter%5Bcourse_id%5D%5Bis%5D=97602"))
    );
}

#[test]
fn only_reads_hours_of_checking_never_write_anything() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    for _ in 0..4 {
        h.advance(90 * MINUTE);
        h.refresh();
        h.feed("edunex.taskThreads").unwrap();
    }
    assert!(h.writes.sent.lock().unwrap().is_empty());
    assert!(h.log().iter().all(|(method, ..)| method == "GET"));
}

#[test]
fn edunex_changing_the_task_list_says_so_and_keeps_the_last_tasks() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex(
        "mangle",
        json!([re("^/course/tasks$"), { "kind": "missing-field", "field": "end_at" }]),
    );
    h.refresh();
    assert_eq!(kind_of(&h, "edunex.tasks"), Some(ErrorKind::VendorChanged));
    assert!(message_of(&h, "edunex.tasks").contains("end_at"));
    assert_eq!(h.tasks().len(), 10);
}

#[test]
fn an_unreadable_deadline_is_a_vendor_change_never_a_guess() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex(
        "editTask",
        json!([117003, { "end_at": "16/10/2026 23:59" }]),
    );
    h.refresh();
    assert_eq!(kind_of(&h, "edunex.tasks"), Some(ErrorKind::VendorChanged));
    assert_eq!(
        h.task(117_003).due_at,
        Some(at("2026-10-16T23:59:00+07:00"))
    );
}

#[test]
fn one_courses_list_failing_keeps_its_last_tasks_and_the_others_new_tasks_still_show() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    // The quick call for every course's open Tasks first (its failure only skips it), then DK4073's list.
    h.edunex("fail", json!([re("^/course/tasks$"), 404, 2]));
    let id = h
        .edunex("postTask", json!([95001, { "name": "Tugas Baru PL3002" }]))
        .as_u64()
        .unwrap();
    h.refresh();
    assert_eq!(kind_of(&h, "edunex.tasks"), Some(ErrorKind::Failed));
    assert_eq!(h.task(117_764).title, "UTS Markom");
    assert_eq!(h.task(id).title, "Tugas Baru PL3002");
}

#[test]
fn without_a_network_offline_and_the_last_tasks_kept() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.call("world", "setOffline", json!([true]));
    h.refresh();
    assert_eq!(kind_of(&h, "edunex.tasks"), Some(ErrorKind::Offline));
    assert_eq!(h.tasks().len(), 10);
}

// ---------------------------------------------------------------- the open Tasks first, in one call

#[test]
fn the_open_tasks_come_first_in_one_call_for_every_course_then_the_whole_lists() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let from = h.log().len();
    let id = h
        .edunex(
            "postTask",
            json!([95001, { "name": "Tugas Baru PL3002" }, { "announce": false }]),
        )
        .as_u64()
        .unwrap();
    // The Tasks as stored when the first course's whole list is asked for: what the quick call left.
    let seen: Arc<Mutex<Option<Vec<Task>>>> = Arc::default();
    let (seen_by_hook, context) = (seen.clone(), h.run.context.clone());
    h.writes.before(move |request: &Request| {
        let mut seen = seen_by_hook.lock().unwrap();
        if seen.is_none() && request.url.contains("filter%5Bcourse_id%5D%5Bis%5D") {
            *seen = context.get::<ds::EdunexTasks>();
        }
    });
    h.feed("edunex.tasks").unwrap();
    h.writes.clear();
    let calls: Vec<url::Url> = h.log()[from..]
        .iter()
        .map(|(_, host, path, _)| url::Url::parse(&format!("https://{host}{path}")).unwrap())
        .filter(|u| u.path() == "/course/tasks")
        .collect();
    let query = |u: &url::Url, key: &str| {
        u.query_pairs()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
    };
    let mut ids: Vec<u64> = query(&calls[0], "filter[course_id][in]")
        .unwrap()
        .split(',')
        .map(|i| i.parse().unwrap())
        .collect();
    ids.sort();
    assert_eq!(ids, [92948, 93409, 95001, 95059, 95326, 97602]);
    assert_eq!(
        query(&calls[0], "filter[end_at][gte]").unwrap(),
        wib_time(h.now() - 24 * HOUR)
    );
    assert_eq!(query(&calls[0], "page[limit]").as_deref(), Some("0"));
    assert!(
        calls[1..]
            .iter()
            .all(|q| query(q, "filter[course_id][is]").is_some()
                && query(q, "filter[end_at][gte]").is_none())
    );
    assert_eq!(calls.len(), 7);
    let seen = seen.lock().unwrap().clone().unwrap();
    assert_eq!(seen.len(), 11);
    let quick = seen.iter().find(|t| t.id == id as f64).unwrap();
    assert_eq!(
        (
            quick.title.as_str(),
            quick.course_code.as_str(),
            quick.course_id
        ),
        ("Tugas Baru PL3002", "PL3002", 95001.0)
    );
}

#[test]
fn the_quick_call_isnt_made_on_the_first_read_and_failing_leaves_the_tasks_to_the_whole_lists() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    assert!(
        !h.log()
            .iter()
            .any(|(_, _, p, _)| p.contains("filter%5Bcourse_id%5D%5Bin%5D"))
    );
    assert_eq!(h.tasks().len(), 10);
    h.edunex("fail", json!([re("^/course/tasks$"), 422, 1]));
    let id = h
        .edunex("postTask", json!([95001, {}, { "announce": false }]))
        .as_u64()
        .unwrap();
    h.feed("edunex.tasks").unwrap();
    assert_eq!(h.task(id).course_id, 95001.0);
    assert_eq!(h.tasks().len(), 11);
}

// ---------------------------------------------------------------- a Task handed back

#[test]
fn a_task_handed_back_is_back_with_the_student_with_the_lecturers_note() {
    let Some(h) = Harness::signed_in(Some("2026-09-20T09:00:00+07:00")) else {
        return;
    };
    let sent_at = h.task(117_001).answer.unwrap().sent_at;
    h.edunex(
        "handBack",
        json!([117001, "<p>Lengkapi bagian metodologi.</p>"]),
    );
    h.refresh();
    let back = h.task(117_001);
    assert_eq!(back.status, TaskStatus::Returned);
    let answer = back.answer.clone().unwrap();
    assert!(!answer.sent && answer.sent_at.is_none());
    let handed = answer.handed_back.unwrap().unwrap();
    assert_eq!(
        (handed.at, handed.sent_at),
        ((h.now() - h.now() % 1000) as f64, sent_at)
    );
    assert_eq!(
        answer.note,
        Some(Some("<p>Lengkapi bagian metodologi.</p>".into()))
    );
    assert!(takes_answers(&back, h.now() as f64));
    h.edunex("gradeWithNote", json!([117044, 85, "<p>Rapi.</p>"]));
    h.edunex("submitOnWebsite", json!([117001]));
    h.refresh();
    let graded = h.task(117_044);
    assert_eq!(
        (graded.status, graded.score),
        (TaskStatus::Submitted, Some(85.0))
    );
    assert_eq!(
        graded.answer.unwrap().note,
        Some(Some("<p>Rapi.</p>".into()))
    );
    // Submitted again: handed in, and no longer handed back.
    assert!(h.task(117_001).answer.unwrap().sent);
    assert_ne!(h.task(117_001).status, TaskStatus::Returned);
}

#[test]
fn a_task_handed_back_and_closed_meanwhile_is_closed() {
    let Some(h) = Harness::signed_in(Some("2026-09-20T09:00:00+07:00")) else {
        return;
    };
    h.edunex("handBack", json!([117001]));
    h.edunex("closeTask", json!([117001]));
    h.refresh();
    assert_eq!(status(&h.task(117_001)), TaskStatus::Closed);
}

#[test]
fn a_hand_back_as_edunex_recorded_one_reads_unsent_with_the_check_and_the_first_hand_ins_time() {
    let Some(h) = Harness::signed_in(Some("2026-10-28T13:00:00+07:00")) else {
        return;
    };
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../test/fixtures/edunex/course-tasks.include-classes-answers.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let recorded = fixture["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == json!("117003"))
        .unwrap()["attributes"]["answers"]
        .clone();
    edit_answers(&h, "/course/tasks?", move |value| {
        each_task(value, |task| {
            if task["id"] == json!("117003") {
                task["attributes"]["answers"] = recorded.clone();
            }
        })
    });
    h.refresh();
    let back = h.task(117_003);
    assert_eq!(back.status, TaskStatus::Returned);
    let answer = back.answer.unwrap();
    assert!(!answer.sent);
    assert_eq!(answer.note, Some(None));
    let handed = answer.handed_back.unwrap().unwrap();
    assert_eq!(
        (handed.at, handed.sent_at),
        (
            at("2026-10-27T17:45:45+07:00"),
            Some(at("2026-10-16T23:25:34+07:00"))
        )
    );
}

// ---------------------------------------------------------------- the thread under an answer (task-threads)

/// Tugas 01 Bab I (II4091): handed in 18 Sep; its recorded thread has one message from the lecturer, 22 Sep.
const BAB_I: (u64, u64) = (117_001, 2_698_258);

fn thread(h: &Harness, answer: u64) -> Option<edunex_core::models::TaskThread> {
    h.run
        .context
        .get::<ds::EdunexTaskThreads>()?
        .into_iter()
        .find(|t| t.answer_id == answer as f64)
}

fn reads(h: &Harness, answer: u64) -> usize {
    let wanted = format!("filter%5Bcommentable_id%5D%5Bis%5D={answer}&");
    h.log()
        .iter()
        .filter(|(_, _, p, _)| p.starts_with("/course/comments") && p.contains(&wanted))
        .count()
}

#[test]
fn the_thread_is_read_for_each_answer_oldest_first_saying_who_wrote_it() {
    let Some(h) = Harness::signed_in(Some("2026-10-08T08:00:00+07:00")) else {
        return;
    };
    h.advance(MINUTE);
    h.edunex(
        "comment",
        json!([BAB_I.0, "<p>Sudah saya perbaiki, Bu.</p>", "STUDENT"]),
    );
    h.edunex("comment", json!([BAB_I.0, "<p>Lihat catatan di berkas.</p>", "LECTURER", [
        { "name": "bab1-catatan.pdf", "file": "https://edunexfixture.blob.core.windows.net/edunex/fixture-c1" }
    ]]));
    h.edunex("handBack", json!([BAB_I.0]));
    h.refresh();
    let messages = thread(&h, BAB_I.1).unwrap().messages;
    assert_eq!(
        norm(&messages[0]),
        norm(
            json!({ "id": 99136, "at": at("2026-09-22T20:59:02+07:00"), "from": "lecturer", "name": "Dr. Fajar Yuliana, S.T., M.T.", "html": "<p>Komentar.</p>", "files": [] })
        )
    );
    assert_eq!(serde_json::to_value(messages[1].from).unwrap(), json!("me"));
    assert_eq!(messages[1].html, "<p>Sudah saya perbaiki, Bu.</p>");
    assert_eq!(
        serde_json::to_value(&messages[2].files).unwrap(),
        json!([{ "name": "bab1-catatan.pdf", "url": "https://edunexfixture.blob.core.windows.net/edunex/fixture-c1" }])
    );
    // Only answers have threads.
    let tasks = h.tasks();
    assert!(
        h.run
            .context
            .get::<ds::EdunexTaskThreads>()
            .unwrap()
            .iter()
            .all(|t| tasks
                .iter()
                .any(|task| task.answer.as_ref().is_some_and(|a| a.id == t.answer_id)))
    );
}

#[test]
fn a_thread_is_read_again_at_once_when_its_answer_changes_otherwise_hourly_only_while_recent() {
    let Some(h) = Harness::signed_in(Some("2026-10-28T08:00:00+07:00")) else {
        return;
    };
    assert_eq!(reads(&h, BAB_I.1), 1);
    for _ in 0..3 {
        h.advance(HOUR);
        h.feed("edunex.taskThreads").unwrap();
    }
    assert_eq!(reads(&h, BAB_I.1), 1);
    h.edunex("handBack", json!([BAB_I.0]));
    h.refresh();
    assert_eq!(reads(&h, BAB_I.1), 2);
}

#[test]
fn while_its_task_is_recent_a_lecturers_message_shows_within_the_hour_even_an_undecodable_file() {
    let Some(h) = Harness::signed_in(Some("2026-09-23T08:00:00+07:00")) else {
        return;
    };
    let file = "https://storage.edunex.itb.ac.id/edunex/fixture-comment/Revisi%E0.pdf";
    h.edunex(
        "comment",
        json!([BAB_I.0, "<p>Tambahkan sumber.</p>", "LECTURER", [{ "file": file }]]),
    );
    h.advance(HOUR + 20 * MINUTE);
    h.feed("edunex.taskThreads").unwrap();
    let last = thread(&h, BAB_I.1).unwrap().messages.pop().unwrap();
    assert_eq!(last.html, "<p>Tambahkan sumber.</p>");
    assert_eq!(
        serde_json::to_value(&last.files).unwrap(),
        json!([{ "name": "Revisi%E0.pdf", "url": file }])
    );
}

#[test]
fn the_task_page_reads_its_thread_at_once_and_not_twice_a_moment_later() {
    let Some(h) = Harness::signed_in(Some("2026-10-08T08:00:00+07:00")) else {
        return;
    };
    h.advance(MINUTE);
    h.edunex(
        "comment",
        json!([BAB_I.0, "<p>Sudah saya perbaiki, Bu.</p>", "STUDENT"]),
    );
    let before = reads(&h, BAB_I.1);
    assert_eq!(
        h.act("readThread", json!({ "taskId": BAB_I.0 })).unwrap(),
        json!({})
    );
    assert_eq!(
        thread(&h, BAB_I.1).unwrap().messages.last().unwrap().html,
        "<p>Sudah saya perbaiki, Bu.</p>"
    );
    h.act("readThread", json!({ "taskId": BAB_I.0 })).unwrap();
    assert_eq!(reads(&h, BAB_I.1), before + 1);
}

#[test]
fn writing_under_an_answer_goes_once_as_the_websites_comment_box_sends_it() {
    let Some(h) = Harness::signed_in(Some("2026-10-08T08:00:00+07:00")) else {
        return;
    };
    h.advance(MINUTE);
    let result = h
        .act("comment", json!({ "taskId": BAB_I.0, "text": "<p>Baik, Bu. <strong>Saya</strong> perbaiki.</p><script>alert(1)</script><p onclick=\"x()\">Terima kasih.</p>" }))
        .unwrap();
    assert_eq!(result["outcome"], json!("sent"));
    let clean = "<p>Baik, Bu. <strong>Saya</strong> perbaiki.</p><p>Terima kasih.</p>";
    let posts: Vec<_> = h
        .edunex_writes()
        .into_iter()
        .filter(|w| w.path == "/course/comments")
        .collect();
    assert_eq!(posts.len(), 1);
    assert_eq!(
        posts[0].body["data"]["attributes"],
        json!({ "comment": clean, "commentable_id": BAB_I.1, "commentable_type": "task_answer" })
    );
    let last = thread(&h, BAB_I.1).unwrap().messages.pop().unwrap();
    assert_eq!(
        (serde_json::to_value(last.from).unwrap(), last.html.as_str()),
        (json!("me"), clean)
    );
}

#[test]
fn a_comment_sent_but_not_read_back_is_unconfirmed_not_an_error() {
    let Some(h) = Harness::signed_in(Some("2026-10-08T08:00:00+07:00")) else {
        return;
    };
    h.advance(MINUTE);
    let before = thread(&h, BAB_I.1);
    h.edunex("fail", json!([re("^/course/comments$"), 500, 1, "GET"]));
    assert_eq!(
        h.act(
            "comment",
            json!({ "taskId": BAB_I.0, "text": "<p>Baik, Bu.</p>" })
        )
        .unwrap(),
        json!({ "outcome": "unconfirmed", "thread": null })
    );
    assert_eq!(
        h.edunex_writes()
            .iter()
            .filter(|w| w.path == "/course/comments")
            .count(),
        1
    );
    assert_eq!(thread(&h, BAB_I.1), before);
}

#[test]
fn a_comment_is_refused_before_anything_is_sent_without_an_answer_words_or_for_a_group_task() {
    let Some(h) = Harness::signed_in(Some("2026-10-08T08:00:00+07:00")) else {
        return;
    };
    let refused = |task: u64, text: &str| {
        h.act("comment", json!({ "taskId": task, "text": text }))
            .unwrap_err()
            .kind
    };
    assert_eq!(
        refused(117_003, "<p>Bu, boleh tanya?</p>"),
        ErrorKind::Rejected
    );
    assert_eq!(refused(BAB_I.0, "<p> </p>"), ErrorKind::Rejected);
    let id = h
        .edunex(
            "postTask",
            json!([95326, { "name": "Tugas Kelompok 1", "type": "GROUP" }]),
        )
        .as_u64()
        .unwrap();
    h.refresh();
    assert_eq!(refused(id, "<p>Halo.</p>"), ErrorKind::Rejected);
    assert!(
        h.edunex_writes()
            .iter()
            .all(|w| w.path != "/course/comments")
    );
}

// ---------------------------------------------------------------- course pages (course-page)

fn outline(h: &Harness, code: &str) -> Value {
    h.dataset("edunex.outline").unwrap()[code].clone()
}

#[test]
fn the_outline_lists_opened_modules_by_edunexs_number_and_keeps_the_unopened() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let ii4091 = outline(&h, "II4091");
    assert_eq!(
        (
            ii4091["lecturer"].clone(),
            ii4091["credits"].as_f64(),
            ii4091["program"].clone()
        ),
        (
            json!("Dr. Hadi Halim, S.T., M.T."),
            Some(2.0),
            json!("S1 - Sistem dan Teknologi Informasi")
        )
    );
    let modules = ii4091["modules"].as_array().unwrap();
    assert_eq!(modules.len(), 9);
    let numbers: Vec<f64> = modules
        .iter()
        .map(|m| m["number"].as_f64().unwrap())
        .collect();
    assert_eq!(numbers, [1.0, 2.0, 3.0, 4.0, 5.0, 1.0, 2.0, 3.0, 4.0]);
    let first: Vec<(f64, &str)> = modules
        .iter()
        .take(6)
        .map(|m| {
            (
                m["courseId"].as_f64().unwrap(),
                m["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        first,
        [
            (95326.0, "List Penawaran Topik TA"),
            (95326.0, "Template Proposal dan Laporan TA - Latex"),
            (95326.0, "01 Pengantar Proposal TA"),
            (95326.0, "02 Penyusunan Proposal TA"),
            (95326.0, "Tugas"),
            (97602.0, "Penawaran Topik TA Dosen"),
        ]
    );
    let unopened: Vec<(f64, &str)> = ii4091["unopened"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["number"].as_f64().unwrap(), m["title"].as_str().unwrap()))
        .collect();
    assert_eq!(
        unopened[..3],
        [(6.0, "Module 06"), (7.0, "Module 07"), (8.0, "Midex/UTS")]
    );
    assert_eq!(unopened.len(), 11);
    assert_eq!(outline(&h, "PL3002")["unopened"], json!([]));
    // Edunex shows a Student nothing inside them: they aren't asked for.
    assert!(
        !h.log()
            .iter()
            .any(|(_, _, p, _)| p.contains("contentable_id%5D%5Bis%5D=450223"))
    );
    let mut codes: Vec<String> = h
        .dataset("edunex.outline")
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    codes.sort();
    assert_eq!(codes, ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"]);
}

#[test]
fn a_module_closed_in_the_middle_keeps_the_others_numbers_and_one_opening_on_a_date_says_when() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    edit_answers(&h, "/course/courses/95001?include", |detail| {
        for module in detail["included"].as_array_mut().into_iter().flatten() {
            if module["type"] != json!("modules") {
                continue;
            }
            let a = &mut module["attributes"];
            match a["index"].as_i64() {
                Some(3) => a["is_active"] = json!(false),
                Some(5) => {
                    a["is_active"] = json!(false);
                    a["is_date_restricted"] = json!(1);
                    a["start_at"] = json!("2026-10-20T08:00:00+07:00");
                }
                _ => {}
            }
        }
    });
    h.feed("edunex.materials").unwrap();
    let pl3002 = outline(&h, "PL3002");
    let numbers: Vec<f64> = pl3002["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["number"].as_f64().unwrap())
        .collect();
    assert_eq!(numbers, [1.0, 2.0, 4.0, 6.0, 7.0]);
    assert_eq!(
        pl3002["unopened"],
        json!([
            { "id": 470031.0, "courseId": 95001.0, "title": "Product Innovation", "number": 3.0, "opensAt": null },
            { "id": 477153.0, "courseId": 95001.0, "title": "Inovasi Kelembagaan Pasar", "number": 5.0, "opensAt": at("2026-10-20T08:00:00+07:00") },
        ])
    );
}

#[test]
fn a_grade_shows_once_published_but_never_edunexs_0_e() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    for code in ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"] {
        assert_eq!(outline(&h, code)["grade"], Value::Null);
    }
    assert!(
        !h.log()
            .iter()
            .any(|(_, _, p, _)| p.starts_with("/gradebook"))
    );
    h.edunex("publishGradebook", json!([95001, 82.5, "A"]));
    h.edunex("publishGradebook", json!([95059, 0, "E"]));
    h.feed("edunex.materials").unwrap();
    assert_eq!(
        outline(&h, "PL3002")["grade"],
        json!({ "total": 82.5, "letter": "A" })
    );
    assert_eq!(outline(&h, "PL3032")["grade"], Value::Null);
}

#[test]
fn materials_of_the_course_its_parent_and_its_modules_with_their_real_fields() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let materials = h.dataset("edunex.materials").unwrap();
    assert_eq!(
        materials["PL3032"][0],
        json!({
            "id": 864414.0, "courseId": 95059.0, "moduleId": null, "title": "K1. SAP Ekonomi Infrastruktur dan Transportasi",
            "type": "pdf", "content": "https://edunexfixture.blob.core.windows.net/edunex/fixture-1", "sizeBytes": 1947726.0,
            "postedAt": at("2026-09-01T11:40:00+07:00"), "updatedAt": at("2026-09-01T11:40:00+07:00"),
            "createdBy": "Dr. Utami Siregar, S.E, MM, M.Si.", "updatedBy": "Dr. Utami Siregar, S.E, MM, M.Si.",
        })
    );
    let ii4091 = materials["II4091"].as_array().unwrap();
    let teams: Vec<f64> = ii4091
        .iter()
        .filter(|m| m["type"] == json!("ms-teams"))
        .map(|m| m["courseId"].as_f64().unwrap())
        .collect();
    assert_eq!(teams, [97602.0, 97602.0]);
    let notes: Vec<f64> = ii4091
        .iter()
        .filter(|m| m["type"] == json!("text") && m["moduleId"].is_null())
        .map(|m| m["courseId"].as_f64().unwrap())
        .collect();
    assert_eq!(notes, [95326.0, 95326.0, 97602.0]);
    let link = ii4091
        .iter()
        .find(|m| m["title"] == json!("Link Penawaran Topik TA"))
        .unwrap();
    assert_eq!(
        (
            link["courseId"].as_f64(),
            link["moduleId"].as_f64(),
            link["postedAt"].as_f64()
        ),
        (
            Some(95326.0),
            Some(450218.0),
            Some(at("2026-08-28T14:10:00+07:00"))
        )
    );
    let zips: Vec<(Value, Value)> = ii4091
        .iter()
        .filter(|m| m["moduleId"].as_f64() == Some(450220.0))
        .map(|m| (m["type"].clone(), m["sizeBytes"].clone()))
        .collect();
    assert_eq!(
        zips,
        [
            (json!("zip"), json!(8_402_113.0)),
            (json!("zip"), json!(1_004_200.0))
        ]
    );
    assert_eq!(materials["KU5014"], json!([]));
    assert_eq!(materials["DK4073"], json!([]));
}

#[test]
fn a_material_added_shows_on_the_next_read_and_goes_when_removed_every_type_as_edunex_names_it() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let module = outline(&h, "PL3002")["modules"][1]["id"].as_f64().unwrap();
    let id = h
        .edunex(
            "postMaterial",
            json!([95001, { "name": "Slide Pertemuan 3", "type": "pdf", "moduleId": module }]),
        )
        .as_f64()
        .unwrap();
    let types = [
        "video",
        "audio",
        "url",
        "file",
        "h5p",
        "zoom",
        "google-meet",
        "webex",
        "cloudx",
        "quiz-of-the-future",
    ];
    for kind in types {
        h.edunex("postMaterial", json!([95001, { "name": format!("A {kind}"), "type": kind, "content": format!("https://example.org/{kind}") }]));
    }
    h.feed("edunex.materials").unwrap();
    let pl3002 = h.dataset("edunex.materials").unwrap()["PL3002"].clone();
    let added = pl3002
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"].as_f64() == Some(id))
        .unwrap()
        .clone();
    assert_eq!(
        (
            added["title"].clone(),
            added["moduleId"].as_f64(),
            added["courseId"].as_f64()
        ),
        (json!("Slide Pertemuan 3"), Some(module), Some(95001.0))
    );
    let course_wide: Vec<&str> = pl3002
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["moduleId"].is_null())
        .map(|m| m["type"].as_str().unwrap())
        .collect();
    assert_eq!(course_wide, types);
    h.edunex("deleteMaterial", json!([id]));
    h.feed("edunex.materials").unwrap();
    assert!(
        !h.dataset("edunex.materials").unwrap()["PL3002"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["id"].as_f64() == Some(id))
    );
}

#[test]
fn a_content_shape_edunex_never_sent_says_edunex_changed_and_keeps_the_last_materials() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex(
        "mangle",
        json!([re("^/course/contents$"), { "kind": "missing-field", "field": "type" }]),
    );
    assert_eq!(
        h.feed("edunex.materials").unwrap_err().kind,
        ErrorKind::VendorChanged
    );
    assert_eq!(
        h.dataset("edunex.materials").unwrap()["PL3032"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn presence_every_page_with_the_window_what_counts_and_what_edunex_recorded() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let presence = h.dataset("edunex.presence").unwrap();
    let pl3002 = presence["PL3002"].as_array().unwrap();
    assert_eq!(pl3002.len(), 15);
    assert_eq!(
        h.log()
            .iter()
            .filter(|(_, _, p, _)| p.starts_with("/course/presences?") && p.contains("86778"))
            .count(),
        2
    );
    assert_eq!(
        (
            pl3002[0]["start"].as_f64(),
            pl3002[0]["closesAt"].as_f64(),
            pl3002[0]["topic"].clone(),
            pl3002[0]["recorded"].clone()
        ),
        (
            Some(at("2026-08-27T08:00:00+07:00")),
            Some(at("2026-08-27T09:30:00+07:00")),
            json!("Pendahuluan, CPL,CPMK, Kontrak Belajar"),
            json!({ "present": true, "at": at("2026-08-27T08:00:00+07:00") })
        )
    );
    assert_eq!(pl3002[1]["recorded"], Value::Null);
    assert_eq!(
        pl3002[14]["start"].as_f64(),
        Some(at("2026-12-03T08:00:00+07:00"))
    );
    let session = presence["II4091"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["note"] == json!("Presensi dengan submit Tugas 01 Bab I"))
        .unwrap();
    assert_eq!(
        session["closesAt"].as_f64(),
        Some(at("2026-09-18T23:59:00+07:00"))
    );
    assert_eq!(
        session["countsBy"],
        json!([{ "kind": "assignment", "id": "117001" }])
    );
    assert_eq!(
        session["url"],
        json!("https://edunex.itb.ac.id/courses/95326/preview/450222")
    );
    assert_eq!(
        session["recorded"],
        json!({ "present": true, "at": at("2026-09-18T17:16:13+07:00") })
    );
    assert_eq!(presence["KU5014"], json!([]));
}

#[test]
fn a_window_that_counts_by_several_things_keeps_every_one_and_opens_the_first_page() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let id = h.edunex("schedulePresence", json!([95326, 87103, {
        "start": "2026-10-23T15:00:00+07:00", "end": "2026-10-23T23:59:00+07:00",
        "patch": {
            "presentable": [{ "presentable": "module", "presentable_id": 450218 }, { "presentable": "assignment", "presentable_id": "117010" }],
            "url": "https://edunex.itb.ac.id/courses/95326/preview/450218;https://edunex.itb.ac.id/courses/95326/preview/450222",
        },
    }])).as_f64().unwrap();
    h.edunex("schedulePresence", json!([92948, 84725, { "start": "2026-10-08T13:00:00+07:00", "end": "2026-10-08T15:00:00+07:00" }]));
    h.feed("edunex.presence").unwrap();
    let presence = h.dataset("edunex.presence").unwrap();
    let session = presence["II4091"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"].as_f64() == Some(id))
        .unwrap()
        .clone();
    assert_eq!(
        session["countsBy"],
        json!([{ "kind": "module", "id": "450218" }, { "kind": "assignment", "id": "117010" }])
    );
    assert_eq!(
        session["url"],
        json!("https://edunex.itb.ac.id/courses/95326/preview/450218")
    );
    assert_eq!(presence["KU5014"].as_array().unwrap().len(), 1);
}

#[test]
fn announcements_of_the_class_and_its_parent_newest_first_and_exams_for_every_course() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let ii4091 = h.dataset("edunex.announcements").unwrap()["II4091"].clone();
    assert_eq!(ii4091.as_array().unwrap().len(), 1);
    assert_eq!(
        (
            ii4091[0]["id"].as_f64(),
            ii4091[0]["courseId"].as_f64(),
            ii4091[0]["author"].clone(),
            ii4091[0]["postedAt"].as_f64()
        ),
        (
            Some(2602.0),
            Some(97602.0),
            json!("Dr. Hadi Halim, S.T., M.T."),
            Some(at("2026-09-10T12:31:29+07:00"))
        )
    );
    h.edunex("postAnnouncement", json!([95001, { "announcement": "Kuliah minggu depan daring", "created_at": "2026-10-08 09:00:00" }]));
    h.feed("edunex.announcements").unwrap();
    let pl3002 = h.dataset("edunex.announcements").unwrap()["PL3002"].clone();
    assert_eq!(
        (pl3002[0]["text"].clone(), pl3002[0]["courseId"].as_f64()),
        (json!("Kuliah minggu depan daring"), Some(95001.0))
    );
    assert_eq!(
        h.dataset("edunex.exams").unwrap(),
        json!({ "DK4073": [], "II4091": [], "KU5014": [], "PL3002": [], "PL3032": [] })
    );
}

// ---------------------------------------------------------------- noting what changed (task-changes)

#[test]
fn an_edit_between_two_reads_is_one_record_against_the_earlier_copy_and_nothing_is_noted_offline() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    assert!(h.dataset("edunex.taskEdits").is_none());
    h.call("world", "setOffline", json!([true]));
    h.advance(2 * HOUR);
    h.refresh();
    assert!(h.dataset("edunex.taskEdits").is_none());
    h.call("world", "setOffline", json!([false]));
    h.edunex(
        "editTask",
        json!([117003, { "description": "<p>Kerjakan Bab II, <b>pakai template baru</b>.</p>" }]),
    );
    h.refresh();
    let edits = h.run.context.get::<ds::EdunexTaskEdits>().unwrap();
    assert_eq!(edits.len(), 1);
    assert_eq!(
        (edits[0].task_id, edits[0].at, edits[0].seen_at),
        (117_003.0, h.now() as f64, h.now() as f64)
    );
    let changes = serde_json::to_value(&edits[0].changes).unwrap();
    assert_eq!(changes[0]["kind"], json!("instructions"));
    assert_eq!(
        changes[0]["after"],
        json!("Kerjakan Bab II, pakai template baru.")
    );
}
