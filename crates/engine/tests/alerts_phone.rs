//! The phone channel over a real socket, against a pretend ntfy on loopback, and the write wall between it and
//! the real ntfy.sh: linking, a test message, an alert sent now, planned ones booked ahead (with the phone's
//! line under them), a booking cancelled when it leaves the plan, everything cancelled on unlinking; and a
//! busy ntfy waited out.

use edunex_core::models::{AlertKind, AlertText, LogLevel, Route, SourceId};
use edunex_core::{Lang, Wording};
use edunex_engine::alerts::center::AlertNotice;
use edunex_engine::alerts::phone::{
    NtfyRequest, PhoneChannel, PhoneDeps, PhoneNow, PhoneVault, TransportNtfy, sequence_id,
};
use edunex_engine::alerts::{AlertDraft, LocalZone, PlannedAlert};
use edunex_engine::http::transport::{FailReason, HttpTransport, Transport};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// A pretend ntfy: it notes every request and answers with `status`.
struct PretendNtfy {
    base: String,
    seen: Arc<Mutex<Vec<(String, String, String)>>>,
    status: Arc<Mutex<u16>>,
}

impl PretendNtfy {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let status = Arc::new(Mutex::new(200u16));
        let (seen2, status2) = (seen.clone(), status.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let (method, path) = (
                    parts.next().unwrap_or("").to_string(),
                    parts.next().unwrap_or("").to_string(),
                );
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header == "\r\n" || header.is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                seen2.lock().unwrap().push((
                    method,
                    path,
                    String::from_utf8_lossy(&body).into_owned(),
                ));
                let status = *status2.lock().unwrap();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
                );
            }
        });
        Self { base, seen, status }
    }

    fn requests(&self) -> Vec<(String, String, serde_json::Value)> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|(m, p, b)| {
                (
                    m.clone(),
                    p.clone(),
                    serde_json::from_str(b).unwrap_or(serde_json::Value::Null),
                )
            })
            .collect()
    }
}

#[derive(Default)]
struct Vault(Mutex<HashMap<String, String>>);
impl PhoneVault for Vault {
    fn get(&self, key: &str) -> Option<String> {
        self.0.lock().unwrap().get(key).cloned()
    }
    fn set(&self, key: &str, value: &str) {
        self.0.lock().unwrap().insert(key.into(), value.into());
    }
    fn delete(&self, key: &str) {
        self.0.lock().unwrap().remove(key);
    }
}

/// 2026-10-08T08:00:00+07:00
const T0: f64 = 1_791_334_800_000.0;
const HOUR: f64 = 3_600_000.0;

fn channel(ntfy: &PretendNtfy, vault: Arc<Vault>) -> PhoneChannel {
    let transport: Arc<dyn Transport> = Arc::new(HttpTransport::new(None));
    PhoneChannel::new(PhoneDeps {
        ntfy: Some(Arc::new(TransportNtfy {
            transport,
            base: ntfy.base.clone(),
        })),
        vault,
        new_topic: Arc::new(|| "ep-test-topic-1234".into()),
        zone: LocalZone::default(),
        wording: Wording::Desktop,
        log: Arc::new(|_: LogLevel, _: &str| {}),
    })
}

fn at(now: f64) -> PhoneNow<'static> {
    PhoneNow {
        now,
        lang: Lang::Id,
        quiet: None,
        courses: &[],
    }
}

fn deadline(task: u32, at: f64) -> PlannedAlert {
    PlannedAlert {
        draft: AlertDraft {
            id: format!("task.due24:{task}:{}", at + 24.0 * HOUR),
            kind: AlertKind::Deadline,
            source: SourceId::Edunex,
            title: AlertText {
                key: "alert.due24".into(),
                vars: Some(
                    [(
                        "course".to_string(),
                        edunex_core::models::AlertTextVarsValue::Str("II4091".into()),
                    )]
                    .into(),
                ),
            },
            body: Some(AlertText {
                key: "alert.due.body".into(),
                vars: Some(
                    [(
                        "title".to_string(),
                        edunex_core::models::AlertTextVarsValue::Str("Laporan".into()),
                    )]
                    .into(),
                ),
            }),
            target: Route::Task {
                task_id: f64::from(task),
            },
            check_in: None,
            urgent: None,
        },
        at,
        until: at + 21.0 * HOUR,
    }
}

#[test]
fn a_linked_phone_gets_alerts_now_and_bookings_ahead_and_loses_them_when_unlinked() {
    let ntfy = PretendNtfy::start();
    let vault = Arc::new(Vault::default());
    let mut phone = channel(&ntfy, vault.clone());
    phone.connect().unwrap();
    phone.test(&at(T0)).unwrap();
    let notice = AlertNotice {
        id: "task.new:1".into(),
        kind: AlertKind::NewTask,
        source: SourceId::Edunex,
        title: AlertText {
            key: "alert.newTask".into(),
            vars: None,
        },
        body: None,
        target: Route::Task { task_id: 1.0 },
        check_in: None,
        count: 1,
        ids: vec!["task.new:1".into()],
        urgent: None,
    };
    phone.deliver(&notice, &at(T0));
    phone.set_upcoming(vec![
        deadline(1, T0 + 5.0 * HOUR),
        deadline(2, T0 + 6.0 * HOUR),
    ]);
    phone.run(&at(T0));
    let requests = ntfy.requests();
    assert_eq!(requests.len(), 4, "{requests:?}");
    assert!(
        requests
            .iter()
            .all(|(method, path, _)| method == "POST" && path == "/")
    );
    assert_eq!(requests[0].2["sequence_id"], "ep-test");
    assert_eq!(requests[1].2["sequence_id"], sequence_id("task.new:1"));
    assert!(requests[1].2.get("delay").is_none());
    // Booked ahead: at its time, ending with the phone's own line.
    assert_eq!(
        requests[2].2["delay"],
        format!("{}", ((T0 + 5.0 * HOUR) / 1000.0) as u64)
    );
    assert!(
        requests[2].2["message"]
            .as_str()
            .unwrap()
            .ends_with("Abaikan kalau sudah dikumpulkan.")
    );
    assert!(
        vault
            .get("phone.ntfy")
            .unwrap()
            .contains("ep-test-topic-1234")
    );

    // One leaves the plan (handed in): its booking is cancelled, the other stays.
    phone.set_upcoming(vec![deadline(2, T0 + 6.0 * HOUR)]);
    phone.run(&at(T0 + 60_000.0));
    let requests = ntfy.requests();
    assert_eq!(requests.len(), 5);
    assert_eq!(requests[4].0, "DELETE");
    assert_eq!(
        requests[4].1,
        format!(
            "/ep-test-topic-1234/{}",
            sequence_id(&deadline(1, T0 + 5.0 * HOUR).draft.id)
        )
    );

    // Unlinked: what's still booked is cancelled, and the topic is forgotten.
    assert!(phone.disconnect(T0 + 120_000.0));
    let requests = ntfy.requests();
    assert_eq!(requests.len(), 6);
    assert_eq!(requests[5].0, "DELETE");
    assert!(vault.get("phone.ntfy").is_none());
}

#[test]
fn a_busy_ntfy_is_waited_out() {
    let ntfy = PretendNtfy::start();
    let mut phone = channel(&ntfy, Arc::new(Vault::default()));
    phone.connect().unwrap();
    *ntfy.status.lock().unwrap() = 429;
    phone.set_upcoming(vec![deadline(1, T0 + 5.0 * HOUR)]);
    phone.run(&at(T0));
    assert_eq!(ntfy.requests().len(), 1);
    // Within the wait, nothing more goes.
    phone.set_upcoming(vec![deadline(1, T0 + 5.0 * HOUR)]);
    phone.run(&at(T0 + 60_000.0));
    assert_eq!(ntfy.requests().len(), 1);
    *ntfy.status.lock().unwrap() = 200;
    phone.set_upcoming(vec![deadline(1, T0 + 5.0 * HOUR)]);
    phone.run(&at(T0 + 16.0 * 60_000.0));
    assert_eq!(ntfy.requests().len(), 2);
}

#[cfg(not(feature = "real-writes"))]
#[test]
fn the_real_ntfy_is_refused_by_the_write_wall() {
    let transport: Arc<dyn Transport> = Arc::new(HttpTransport::new(None));
    let ntfy = TransportNtfy::new(transport.clone());
    let post = ntfy.request_of(&NtfyRequest::Delete {
        topic: "ep-x".into(),
        sequence_id: "ep-y".into(),
    });
    assert!(post.url.starts_with("https://ntfy.sh/"));
    let error = transport
        .request(&post)
        .expect_err("a write to ntfy.sh leaves");
    assert_eq!(error.reason, FailReason::Refused);
    let mut phone = PhoneChannel::new(PhoneDeps {
        ntfy: Some(Arc::new(ntfy)),
        vault: Arc::new(Vault::default()),
        new_topic: Arc::new(|| "ep-test-topic-1234".into()),
        zone: LocalZone::default(),
        wording: Wording::Desktop,
        log: Arc::new(|_: LogLevel, _: &str| {}),
    });
    phone.connect().unwrap();
    phone.test(&at(T0)).unwrap();
    // Nothing reached anything: the phone says it couldn't.
    let link = serde_json::to_value(phone.link()).unwrap();
    assert_eq!(link["problem"], "offline");
}
