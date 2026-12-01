//! Handing a Task in against the pretend Edunex (`test/engine/tasks-hand-in.test.ts`): files go up through
//! Edunex's own upload flow, a draft never makes a second answer, and a submit counts only once Edunex says so
//! when the Task is read back. Every request is what Edunex's own website sends.

mod edunex_kit;

use edunex_engine::errors::ErrorKind;
use edunex_engine::http::transport::{Method, Request, Response, Transport};
use edunex_engine::sources::edunex::hand_in::{HandIn, submit as submit_now, upload_file};
use edunex_kit::{Harness, re};
use serde_json::{Value, json};
use std::sync::Mutex;

/// Tugas 02 Bab II (II4091, course 95326 "Final Project Proposal", module 450222 "Tugas"): open, file
/// required, late allowed, no answer yet.
const OPEN: u64 = 117_003;
/// UTS Markom (DK4073): open, file required, no late answers.
const UTS: u64 = 117_764;
const ANSWER: &str = "<p>Berikut jawaban saya.</p>";

fn upload_named(
    h: &Harness,
    name: &str,
    content: &str,
    task: u64,
) -> Result<Value, edunex_engine::EngineError> {
    h.act(
        "uploadFile",
        json!({ "taskId": task, "name": name, "contentType": "application/pdf", "bytes": content.as_bytes() }),
    )
}

/// Uploads a file for `OPEN`: `{ name, url }`.
fn upload(h: &Harness, name: &str) -> Value {
    let uploaded = upload_named(h, name, "%PDF-1.7 jawaban", OPEN).unwrap();
    json!({ "name": name, "url": uploaded["url"] })
}

fn hand_in(task: u64, files: &[Value], text: Option<&str>) -> Value {
    let mut input = json!({ "taskId": task, "files": files });
    if let Some(text) = text {
        input["text"] = json!(text);
    }
    input
}

fn save_draft(
    h: &Harness,
    task: u64,
    files: &[Value],
    text: Option<&str>,
) -> Result<Value, edunex_engine::EngineError> {
    h.act("saveDraft", hand_in(task, files, text))
}

fn submit(
    h: &Harness,
    task: u64,
    files: &[Value],
    text: Option<&str>,
) -> Result<Value, edunex_engine::EngineError> {
    h.act("submit", hand_in(task, files, text))
}

fn outcome(result: Result<Value, edunex_engine::EngineError>) -> String {
    result.unwrap()["outcome"].as_str().unwrap().to_string()
}

fn kind(result: Result<Value, edunex_engine::EngineError>) -> ErrorKind {
    result.expect_err("expected the action to fail").kind
}

// ---------------------------------------------------------------- uploading a file

#[test]
fn an_upload_goes_through_edunexs_own_flow() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let now = h.now();
    let uploaded = upload_named(&h, "Bab II.pdf", "%PDF bab dua", OPEN).unwrap();
    // {year}/{course id}-{course}/{module id}-{module}/task/{user id}/{ms}_{name without extension}, spaces as "-".
    let path = format!("2026/95326-Final-Project-Proposal/450222-Tugas/task/900001/{now}_Bab-II");
    let writes = h.edunex_writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(
        (writes[0].method, writes[0].path.as_str()),
        ("POST", "/blob-storage/sas")
    );
    assert_eq!(
        writes[0].body,
        json!({ "files": [{ "fileName": path, "contentType": "application/pdf", "sizeInBytes": 12 }] })
    );
    // The link Edunex gave for that path, and the file there.
    let url = format!("https://edunexfixture.blob.core.windows.net/edunex/upload/{path}");
    assert_eq!(
        uploaded,
        json!({ "name": "Bab II.pdf", "url": url, "size": 12 })
    );
    let stored = h.writes.request(&Request::get(url.clone())).unwrap();
    assert_eq!(stored.body, "%PDF bab dua");
    // The website's headers; Edunex's token never goes to the storage.
    let put = h
        .writes
        .sent
        .lock()
        .unwrap()
        .iter()
        .find(|w| w.method == "PUT")
        .cloned()
        .unwrap();
    let header = |name: &str| {
        put.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(header("x-ms-blob-type").as_deref(), Some("BlockBlob"));
    assert_eq!(header("content-type").as_deref(), Some("application/pdf"));
    assert_eq!(header("content-disposition").as_deref(), Some("inline"));
    assert_eq!(header("authorization"), None);
    // The module's name and the Student's id are read as the website reads them.
    let paths: Vec<String> = h.log().into_iter().map(|(_, _, p, _)| p).collect();
    assert!(
        paths
            .iter()
            .any(|p| p.starts_with("/course/modules/450222"))
    );
    assert!(paths.iter().any(|p| p == "/login/me"));
    // Uploading attaches nothing yet.
    assert!(h.answers_on(OPEN).is_empty());
}

#[test]
fn a_task_gone_from_edunex_takes_no_upload_and_the_file_isnt_blamed() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    // Edunex's list for the course no longer holds it.
    h.writes.after(|request, mut response| {
        if request.url.contains("/course/tasks?") {
            let mut list: Value = serde_json::from_str(&response.body).unwrap();
            let data = list["data"].as_array_mut().unwrap();
            data.retain(|t| t["id"] != json!(OPEN.to_string()));
            list["meta"]["total"] = json!(data.len());
            response.body = list.to_string();
        }
        response
    });
    let error = upload_named(&h, "jawaban.pdf", "%PDF", OPEN).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::Failed, "Task 117003 is no longer on Edunex")
    );
    assert!(h.edunex_writes().is_empty());
}

#[test]
fn an_upload_link_edunex_didnt_give_is_a_vendor_change() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex(
        "mangle",
        json!([re("^/blob-storage/sas$"), { "kind": "missing-field", "field": "files" }, 1]),
    );
    let error = upload_named(&h, "jawaban.pdf", "%PDF", OPEN).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (
            ErrorKind::VendorChanged,
            "/blob-storage/sas: no upload link in the answer"
        )
    );
    assert!(
        !h.writes
            .sent
            .lock()
            .unwrap()
            .iter()
            .any(|w| w.method == "PUT")
    );
}

#[test]
fn a_failed_upload_is_a_clear_error_and_attaches_nothing() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.call("world", "failUploads", json!([503]));
    let error = upload_named(&h, "jawaban.pdf", "%PDF", OPEN).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::Failed, "Edunex's storage refused the file (503)")
    );
    h.call("world", "failUploads", json!(["network"]));
    assert_eq!(
        kind(upload_named(&h, "jawaban.pdf", "%PDF", OPEN)),
        ErrorKind::Offline
    );
    assert!(h.answer_writes().is_empty());
    // The same file goes up on the next try.
    upload(&h, "jawaban.pdf");
}

#[test]
fn a_file_too_big_or_of_a_kind_edunex_doesnt_take_is_refused_before_anything_is_sent() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let big = vec![0u8; 100 * 1024 * 1024 + 1];
    let error = upload_file(
        &*h.run.context,
        edunex_kit::TOKEN,
        OPEN as f64,
        "rekaman.zip",
        "application/zip",
        &big,
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Rejected);
    drop(big);
    let video = json!({ "taskId": OPEN, "name": "presentasi.mp4", "contentType": "video/mp4", "bytes": [0, 1, 2] });
    assert_eq!(kind(h.act("uploadFile", video)), ErrorKind::Rejected);
    assert!(h.edunex_writes().is_empty());
}

// ---------------------------------------------------------------- a group Task

#[test]
fn a_group_task_is_never_written_to() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let id = h
        .edunex(
            "postTask",
            json!([95326, { "name": "Tugas Kelompok 1", "type": "GROUP" }]),
        )
        .as_u64()
        .unwrap();
    h.refresh();
    assert_eq!(h.task(id).group, Some(true));
    assert_eq!(h.task(OPEN).group, Some(false));
    assert_eq!(
        kind(upload_named(&h, "kelompok.pdf", "%PDF", id)),
        ErrorKind::Rejected
    );
    let file = upload(&h, "jawaban.pdf");
    assert_eq!(
        kind(save_draft(
            &h,
            id,
            std::slice::from_ref(&file),
            Some(ANSWER)
        )),
        ErrorKind::Rejected
    );
    assert_eq!(
        kind(submit(&h, id, &[file], Some(ANSWER))),
        ErrorKind::Rejected
    );
    assert!(h.answer_writes().is_empty());
}

// ---------------------------------------------------------------- saving a draft

#[test]
fn the_first_draft_creates_one_answer_with_its_files_in_one_request() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    assert_eq!(
        outcome(save_draft(
            &h,
            OPEN,
            std::slice::from_ref(&file),
            Some(ANSWER)
        )),
        "saved"
    );
    assert_eq!(h.answer_writes(), ["POST /course/task/answers"]);
    assert_eq!(
        h.last_write("POST", "^/course/task/answers$").unwrap(),
        json!({ "task_id": OPEN, "files": [{ "file": file["url"], "name": "jawaban.pdf" }], "answer": ANSWER, "is_sent": 0 })
    );
    let task = h.task(OPEN);
    let answer = task.answer.unwrap();
    assert_eq!(answer.text.as_deref(), Some(ANSWER));
    assert_eq!(serde_json::to_value(task.status).unwrap(), json!("draft"));
    assert_eq!(serde_json::to_value(&answer.files).unwrap(), json!([file]));
    assert_eq!(answer.sent_at, None);
}

#[test]
fn a_draft_update_changes_the_existing_answer_never_adds_a_second() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let first = upload(&h, "bab2-v1.pdf");
    save_draft(&h, OPEN, &[first], Some(ANSWER)).unwrap();
    let second = upload(&h, "bab2-v2.pdf");
    assert_eq!(
        outcome(save_draft(&h, OPEN, &[second], Some(ANSWER))),
        "saved"
    );
    assert_eq!(
        h.answer_writes(),
        [
            "POST /course/task/answers",
            "PATCH /course/task/answers/:id"
        ]
    );
    assert_eq!(h.answers_on(OPEN).len(), 1);
    let names: Vec<String> = h
        .task(OPEN)
        .answer
        .unwrap()
        .files
        .into_iter()
        .map(|f| f.name)
        .collect();
    assert_eq!(names, ["bab2-v2.pdf"]);
}

#[test]
fn a_file_kept_goes_back_as_edunexs_own_record_a_new_one_as_its_link_and_name() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let first = upload(&h, "bab2.pdf");
    save_draft(&h, OPEN, std::slice::from_ref(&first), Some(ANSWER)).unwrap();
    let record = h.answers_on(OPEN)[0]["files"][0].clone();
    let second = upload(&h, "lampiran.pdf");
    assert_eq!(
        outcome(save_draft(&h, OPEN, &[first, second.clone()], Some(ANSWER))),
        "saved"
    );
    assert_eq!(
        h.last_write("PATCH", r"^/course/task/answers/\d+$")
            .unwrap()["files"],
        json!([record, { "file": second["url"], "name": "lampiran.pdf" }])
    );
    // Edunex still holds the same file, not a copy of it.
    assert_eq!(h.answers_on(OPEN)[0]["files"][0]["id"], record["id"]);
}

#[test]
fn an_answers_text_from_the_website_left_as_it_is_is_sent_back_exactly() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let website = r#"<p>Berikut <strong>Bab II</strong>.</p><figure class="image"><img src="https://edunexfixture.blob.core.windows.net/edunex/website-x.png"></figure>"#;
    h.edunex("draftOnWebsite", json!([OPEN, "draf.pdf", website]));
    h.refresh();
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, &[file], None).unwrap();
    let sent = h
        .last_write("PATCH", r"^/course/task/answers/\d+$")
        .unwrap();
    assert_eq!(
        (sent["answer"].clone(), sent["is_sent"].clone()),
        (json!(website), json!(0))
    );
}

#[test]
fn the_students_text_goes_as_edunexs_editor_writes_it() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(
        &h,
        OPEN,
        &[file],
        Some(r#"<p onclick="x()">Lihat <b>lampiran</b><script>alert(1)</script></p><ul><li><p>Bab II</p></li></ul>"#),
    )
    .unwrap();
    assert_eq!(
        h.last_write("POST", "^/course/task/answers$").unwrap()["answer"],
        json!("<p>Lihat <strong>lampiran</strong></p><ul><li>Bab II</li></ul>")
    );
}

#[test]
fn an_answer_without_text_is_refused_before_anything_is_sent() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    for text in ["", "<p></p>", "<p>&nbsp;</p><p><br></p>"] {
        let error = save_draft(&h, OPEN, std::slice::from_ref(&file), Some(text)).unwrap_err();
        assert_eq!(
            (error.kind, error.message.as_str()),
            (
                ErrorKind::Rejected,
                "Write your answer first: Edunex needs text"
            )
        );
        assert_eq!(
            kind(submit(&h, OPEN, std::slice::from_ref(&file), Some(text))),
            ErrorKind::Rejected
        );
    }
    // No text on Edunex yet, and none given.
    assert_eq!(
        kind(save_draft(&h, OPEN, &[file], None)),
        ErrorKind::Rejected
    );
    assert!(h.answer_writes().is_empty());
}

#[test]
fn text_the_website_wrote_counts_as_the_website_counts_it() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let picture = r#"<figure class="image"><img src="https://edunexfixture.blob.core.windows.net/edunex/website-foto.png"></figure>"#;
    h.edunex("draftOnWebsite", json!([OPEN, "draf.pdf", picture]));
    h.refresh();
    let file = serde_json::to_value(&h.task(OPEN).answer.unwrap().files[0]).unwrap();
    assert_eq!(outcome(submit(&h, OPEN, &[file], None)), "submitted");
}

#[test]
fn a_task_that_needs_no_file_is_handed_in_with_text_alone() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let id = h
        .edunex(
            "postTask",
            json!([95326, { "name": "Refleksi", "file_required": 0 }]),
        )
        .as_u64()
        .unwrap();
    h.refresh();
    assert_eq!(outcome(submit(&h, id, &[], Some(ANSWER))), "submitted");
    let answer = h.task(id).answer.unwrap();
    assert!(answer.sent);
    assert_eq!(answer.text.as_deref(), Some(ANSWER));
    assert!(answer.files.is_empty());
}

#[test]
fn edunex_is_read_first_so_a_draft_saved_on_the_website_meanwhile_is_updated_not_duplicated() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("draftOnWebsite", json!([OPEN]));
    assert!(h.task(OPEN).answer.is_none());
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, &[file], Some(ANSWER)).unwrap();
    assert_eq!(h.answer_writes(), ["PATCH /course/task/answers/:id"]);
    assert_eq!(h.answers_on(OPEN).len(), 1);
}

#[test]
fn two_clicks_at_once_still_make_one_answer() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    let (a, b) = std::thread::scope(|scope| {
        let a = scope.spawn(|| {
            outcome(h.run.act(
                "saveDraft",
                &hand_in(OPEN, std::slice::from_ref(&file), Some(ANSWER)),
            ))
        });
        let b = scope.spawn(|| {
            outcome(h.run.act(
                "saveDraft",
                &hand_in(OPEN, std::slice::from_ref(&file), Some(ANSWER)),
            ))
        });
        (a.join().unwrap(), b.join().unwrap())
    });
    assert_eq!((a.as_str(), b.as_str()), ("saved", "saved"));
    assert_eq!(h.answers_on(OPEN).len(), 1);
    assert_eq!(
        h.answer_writes(),
        [
            "POST /course/task/answers",
            "PATCH /course/task/answers/:id"
        ]
    );
}

#[test]
fn only_files_on_edunexs_storage_are_ever_attached() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let elsewhere = json!({ "name": "x.pdf", "url": "https://files.example.com/x.pdf" });
    assert_eq!(
        kind(save_draft(&h, OPEN, &[elsewhere], Some(ANSWER))),
        ErrorKind::Rejected
    );
    assert!(h.answer_writes().is_empty());
}

#[test]
fn a_task_already_handed_in_on_the_website_is_left_alone() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex("submitOnWebsite", json!([OPEN]));
    let file = upload(&h, "jawaban.pdf");
    assert_eq!(
        outcome(save_draft(&h, OPEN, &[file], Some(ANSWER))),
        "submitted"
    );
    assert!(h.answer_writes().is_empty());
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("submitted")
    );
}

// ---------------------------------------------------------------- submitting

#[test]
fn a_submit_sends_the_answer_and_counts_only_once_edunex_says_so() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    assert_eq!(
        outcome(submit(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER))),
        "submitted"
    );
    assert_eq!(
        h.answer_writes(),
        [
            "POST /course/task/answers",
            "PATCH /course/task/answers/:id"
        ]
    );
    assert_eq!(
        h.last_write("PATCH", r"^/course/task/answers/\d+$")
            .unwrap(),
        json!({ "is_sent": 1 })
    );
    // Then, as the website does, the lecturer's cached "download all answers" file is cleared.
    let last = h.edunex_writes().last().cloned().unwrap();
    assert_eq!(
        (last.method, last.path.as_str(), last.body),
        ("DELETE", "/blob-storage//task/117003/export", Value::Null)
    );
    assert!(h.log().iter().any(|(m, _, p, s)| m == "DELETE"
        && p == "/blob-storage//task/117003/export"
        && *s == json!(200)));
    let task = h.task(OPEN);
    assert_eq!(
        serde_json::to_value(task.status).unwrap(),
        json!("submitted")
    );
    let answer = task.answer.unwrap();
    assert!(answer.sent);
    assert_eq!(answer.sent_at, Some(h.now() as f64));
    assert_eq!(serde_json::to_value(&answer.files).unwrap(), json!([file]));
    assert_eq!(h.answers_on(OPEN).len(), 1);
}

#[test]
fn a_saved_draft_is_submitted_as_it_is() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER)).unwrap();
    assert_eq!(
        outcome(submit(&h, OPEN, &[file], Some(ANSWER))),
        "submitted"
    );
    assert_eq!(
        h.answer_writes(),
        [
            "POST /course/task/answers",
            "PATCH /course/task/answers/:id"
        ]
    );
    assert_eq!(
        h.last_write("PATCH", r"^/course/task/answers/\d+$")
            .unwrap(),
        json!({ "is_sent": 1 })
    );
}

#[test]
fn a_change_to_the_text_alone_is_saved_before_the_answer_is_sent() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER)).unwrap();
    let fixed = "<p>Jawaban yang sudah diperbaiki.</p>";
    assert_eq!(outcome(submit(&h, OPEN, &[file], Some(fixed))), "submitted");
    assert_eq!(
        h.answer_writes(),
        [
            "POST /course/task/answers",
            "PATCH /course/task/answers/:id",
            "PATCH /course/task/answers/:id"
        ]
    );
    let answer = h.task(OPEN).answer.unwrap();
    assert!(answer.sent);
    assert_eq!(answer.text.as_deref(), Some(fixed));
}

#[test]
fn a_draft_with_text_on_the_website_is_submitted_with_it_untouched() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    h.edunex(
        "draftOnWebsite",
        json!([OPEN, "draf.pdf", "<p>Dari situs Edunex.</p>"]),
    );
    h.refresh();
    let file = serde_json::to_value(&h.task(OPEN).answer.unwrap().files[0]).unwrap();
    assert_eq!(outcome(submit(&h, OPEN, &[file], None)), "submitted");
    assert_eq!(h.answer_writes(), ["PATCH /course/task/answers/:id"]);
    assert_eq!(
        h.task(OPEN).answer.unwrap().text.as_deref(),
        Some("<p>Dari situs Edunex.</p>")
    );
}

#[test]
fn clearing_the_lecturers_cached_download_failing_never_fails_the_submit() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    h.edunex("fail", json!([re("/export$"), 500, 1]));
    assert_eq!(
        outcome(submit(&h, OPEN, &[file], Some(ANSWER))),
        "submitted"
    );
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("submitted")
    );
}

#[test]
fn taken_but_not_shown_sent_is_unconfirmed_never_submitted() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER)).unwrap();
    // Edunex answers 200 and changes nothing.
    h.edunex("fail", json!([re(r"^/course/task/answers/\d+$"), 200, 1]));
    assert_eq!(
        outcome(submit(&h, OPEN, &[file], Some(ANSWER))),
        "unconfirmed"
    );
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("draft")
    );
}

#[test]
fn a_task_closed_midway_is_read_again_before_anything_is_sent() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    h.edunex("closeTask", json!([OPEN]));
    assert_eq!(outcome(submit(&h, OPEN, &[file], Some(ANSWER))), "closed");
    assert!(h.answer_writes().is_empty());
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("closed")
    );
}

#[test]
fn edunex_refusing_the_write_because_the_task_closed_at_that_moment_says_closed() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER)).unwrap();
    // The app has read the Task back (still open) and its submit is on the way when the lecturer closes it.
    let once = Mutex::new(Some(()));
    let world = h.controller();
    h.writes.before(move |request: &Request| {
        if request.method == Method::Patch && once.lock().unwrap().take().is_some() {
            world.edunex("closeTask", json!([OPEN]));
        }
    });
    assert_eq!(outcome(submit(&h, OPEN, &[file], Some(ANSWER))), "closed");
    h.writes.clear();
    assert_eq!(
        h.last_write("PATCH", r"^/course/task/answers/\d+$")
            .unwrap(),
        json!({ "is_sent": 1 })
    );
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("closed")
    );
}

#[test]
fn edunex_refusing_a_write_for_another_reason_is_a_clear_refusal_the_draft_untouched() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER)).unwrap();
    h.edunex("fail", json!([re(r"^/course/task/answers/\d+$"), 422, 1]));
    assert_eq!(
        kind(submit(&h, OPEN, &[file], Some(ANSWER))),
        ErrorKind::Rejected
    );
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("draft")
    );
}

#[test]
fn late_allowed_can_still_be_submitted_past_the_deadline_not_allowed_is_closed() {
    let Some(h) = Harness::signed_in(Some("2026-10-23T08:00:00+07:00")) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    // Tugas 02 Bab II was due 16 Oct and allows late answers.
    assert_eq!(
        serde_json::to_value(h.task(OPEN).status).unwrap(),
        json!("overdue")
    );
    assert_eq!(
        outcome(submit(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER))),
        "submitted"
    );
    // UTS Markom was due 22 Oct 23:50, no late answers.
    assert_eq!(
        serde_json::to_value(h.task(UTS).status).unwrap(),
        json!("closed")
    );
    assert_eq!(outcome(submit(&h, UTS, &[file], Some(ANSWER))), "closed");
    assert!(h.answers_on(UTS).is_empty());
}

#[test]
fn a_task_that_needs_a_file_isnt_submitted_without_one() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    assert_eq!(
        kind(submit(&h, OPEN, &[], Some(ANSWER))),
        ErrorKind::Rejected
    );
    assert!(h.answer_writes().is_empty());
}

#[test]
fn the_session_ending_during_a_submit_asks_to_sign_in_again_and_nothing_is_half_sent() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    h.edunex("expireSession", json!([]));
    assert_eq!(
        kind(submit(&h, OPEN, std::slice::from_ref(&file), Some(ANSWER))),
        ErrorKind::Unauthorized
    );
    assert!(h.answers_on(OPEN).is_empty());
    // Signed in again, the same file goes in.
    h.world.control(
        "set",
        Some(json!({ "target": "edunex", "field": "sessionValid", "value": true })),
    );
    assert_eq!(
        outcome(submit(&h, OPEN, &[file], Some(ANSWER))),
        "submitted"
    );
}

#[test]
fn a_check_that_began_before_a_submit_never_puts_the_old_state_back() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    save_draft(&h, UTS, std::slice::from_ref(&file), Some(ANSWER)).unwrap();
    // The Tasks feed has DK4073's whole list (the draft) in hand when the Student's submit goes through.
    let once = Mutex::new(Some(()));
    let context = h.run.context.clone();
    let student = HandIn::parse(&hand_in(UTS, &[file], Some(ANSWER))).unwrap();
    h.writes
        .after(move |request: &Request, response: Response| {
            if request.url.contains("filter%5Bcourse_id%5D%5Bis%5D=93409")
                && once.lock().unwrap().take().is_some()
            {
                let done = submit_now(&*context, edunex_kit::TOKEN, &student).unwrap();
                assert_eq!(done.outcome, "submitted");
            }
            response
        });
    h.feed("edunex.tasks").unwrap();
    h.writes.clear();
    assert_eq!(
        serde_json::to_value(h.task(UTS).status).unwrap(),
        json!("submitted")
    );
}

#[test]
fn nothing_is_ever_written_in_the_background_before_or_after_handing_in() {
    let Some(h) = Harness::signed_in(None) else {
        return;
    };
    let file = upload(&h, "jawaban.pdf");
    submit(&h, OPEN, &[file], Some(ANSWER)).unwrap();
    let writes = h.writes.sent.lock().unwrap().len();
    for _ in 0..3 {
        h.advance(2 * edunex_kit::HOUR);
        h.refresh();
        h.feed("edunex.taskThreads").unwrap();
    }
    assert_eq!(h.writes.sent.lock().unwrap().len(), writes);
}
