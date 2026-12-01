//! Edunex's writes behind the write wall (ADR 0019): in a build without `real-writes`, the Student's upload,
//! draft, submit and comment reach a real host's reads (Edunex's Task read back, served here by a network that
//! sends nothing) but never its writes: each is stopped before the network is asked, and said as "ReadOnly".
#![cfg(not(feature = "real-writes"))]

use edunex_core::models::datasets as ds;
use edunex_engine::clock::FakeClock;
use edunex_engine::errors::ErrorKind;
use edunex_engine::http::transport::{
    HttpTransport, Method, Network, NetworkError, Request, Response,
};
use edunex_engine::sources::edunex::differential::Run;
use edunex_engine::sources::source::Datasets;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Edunex's recorded answers for the reads a hand-in makes; it notes every request it's asked to send.
#[derive(Clone, Default)]
struct Recorded(Arc<Mutex<Vec<Request>>>);

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/edunex")
            .join(name),
    )
    .unwrap()
}

impl Network for Recorded {
    fn send(&self, request: &Request) -> Result<Response, NetworkError> {
        self.0.lock().unwrap().push(request.clone());
        let url = url::Url::parse(&request.url).unwrap();
        let body = match url.path() {
            "/course/tasks" => fixture("course-tasks.course-id-95326.json"),
            "/course/presences/list" => fixture("course-presences-list.json"),
            "/login/me" => fixture("login-me.json"),
            "/course/comments" => json!({ "data": [], "meta": { "total": 0 } }).to_string(),
            _ => json!({ "data": { "attributes": { "name": "Tugas" } } }).to_string(),
        };
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body,
            url: request.url.clone(),
        })
    }
}

#[test]
fn the_students_writes_never_leave_for_edunex_in_a_build_without_real_writes() {
    let network = Recorded::default();
    let run = Run::start(
        Arc::new(HttpTransport::with_network(network.clone(), None)),
        Arc::new(FakeClock::new(1_791_421_920_000)),
        "real-looking-token",
        BTreeMap::new(),
    )
    .unwrap();
    // The Tasks as read before: every course's list answers with II4091's, which has 117001 handed in and
    // 117003 open with no answer yet.
    let _ = run.feed("edunex.tasks");
    assert!(
        run.context
            .get::<ds::EdunexTasks>()
            .is_some_and(|t| t.iter().any(|t| t.id == 117_003.0))
    );
    let file =
        json!({ "name": "a.pdf", "url": "https://edunexfixture.blob.core.windows.net/edunex/a" });
    let writes = [
        (
            "uploadFile",
            json!({ "taskId": 117003, "name": "a.pdf", "contentType": "application/pdf", "bytes": [37, 80] }),
        ),
        (
            "saveDraft",
            json!({ "taskId": 117003, "files": [file], "text": "<p>Jawaban.</p>" }),
        ),
        (
            "submit",
            json!({ "taskId": 117003, "files": [file], "text": "<p>Jawaban.</p>" }),
        ),
        (
            "comment",
            json!({ "taskId": 117001, "text": "<p>Terima kasih.</p>" }),
        ),
    ];
    for (action, input) in writes {
        let error = run.act(action, &input).expect_err(action);
        assert_eq!(error.kind, ErrorKind::ReadOnly, "{action}: {error}");
        assert!(error.message.contains("refused"), "{action}: {error}");
    }
    let sent = network.0.lock().unwrap();
    assert!(
        sent.iter().all(|r| r.method == Method::Get),
        "a write reached the network"
    );
    assert!(!sent.is_empty(), "the reads before each write still went");
}
