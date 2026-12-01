//! The report relay over a real socket, against a pretend relay on loopback, and the write wall between the
//! app and the real one: filed, kept for later, refused as personal, a 429 waited out; a note with its token.

use edunex_core::models::{Lang, ProblemReport};
use edunex_engine::http::transport::{HttpTransport, Transport};
use edunex_engine::report::relay::{
    Envelope, NoteAnswer, Posted, Refusal, Relay, post_note, post_report, relay_base,
};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

/// A pretend relay: answers each request with the next of `answers` (status, headers, body), noting it.
/// Each request the pretend relay got: its request line, its authorization header, its body.
type Seen = Arc<Mutex<Vec<(String, String, String)>>>;

fn relay(answers: Vec<(u16, &'static str, &'static str)>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let noted = seen.clone();
    std::thread::spawn(move || {
        for (stream, (status, headers, body)) in listener.incoming().zip(answers) {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let (mut length, mut auth) = (0, String::new());
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header == "\r\n" || header.is_empty() {
                    break;
                }
                let lower = header.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
                if lower.starts_with("authorization:") {
                    auth = header.trim().to_string();
                }
            }
            let mut body_in = vec![0; length];
            reader.read_exact(&mut body_in).unwrap();
            noted.lock().unwrap().push((
                line.trim().to_string(),
                auth,
                String::from_utf8_lossy(&body_in).into_owned(),
            ));
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (base, seen)
}

fn report() -> ProblemReport {
    serde_json::from_value(serde_json::json!({ "format": 2, "version": "2.0.0-test", "at": 0, "sources": [], "problems": [], "log": [] })).unwrap()
}

fn envelope(report: &ProblemReport) -> Envelope<'_> {
    Envelope {
        envelope: 1,
        report,
        os: "Linux".into(),
        lang: Lang::Id,
        how: "manual",
        note: Some("halo".into()),
    }
}

fn to(base: &str) -> Relay {
    Relay {
        base: base.into(),
        transport: Arc::new(HttpTransport::new(None)),
        user_agent: "EdunexPlus/test".into(),
    }
}

#[test]
fn a_report_is_filed_and_its_note_goes_with_its_token() {
    let (base, seen) = relay(vec![
        (
            201,
            "",
            r#"{"id":"r-1","noteToken":"tok","issue":{"number":12,"url":"https://github.com/x/y/issues/12"},"duplicate":false,"seen":1}"#,
        ),
        (200, "", "{}"),
    ]);
    let r = report();
    let posted = post_report(&to(&base), &envelope(&r));
    assert!(
        matches!(&posted, Posted::Filed { id, note_token, issue: Some(issue), duplicate: false } if id == "r-1" && note_token == "tok" && issue.number == 12)
    );
    assert_eq!(
        post_note(&to(&base), "r-1", "tok", "cerita"),
        NoteAnswer::Added
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].0, "POST /v1/reports HTTP/1.1");
    let sent: serde_json::Value = serde_json::from_str(&seen[0].2).unwrap();
    assert_eq!(
        (
            sent["envelope"].as_u64(),
            sent["how"].as_str(),
            sent["note"].as_str()
        ),
        (Some(1), Some("manual"), Some("halo"))
    );
    assert_eq!(seen[1].0, "POST /v1/reports/r-1/note HTTP/1.1");
    assert_eq!(seen[1].1, "authorization: Bearer tok");
}

#[test]
fn the_relays_other_answers() {
    let (base, _) = relay(vec![
        (503, "", r#"{"error":"later"}"#),
        (422, "", r#"{"error":"personal","found":["email"]}"#),
        (429, "retry-after: 30\r\n", "{}"),
        (502, "", "bad gateway"),
    ]);
    let r = report();
    let relay = to(&base);
    assert_eq!(post_report(&relay, &envelope(&r)), Posted::Stored);
    assert_eq!(
        post_report(&relay, &envelope(&r)),
        Posted::Refused {
            reason: Refusal::Personal,
            found: vec!["email".into()]
        }
    );
    assert_eq!(
        post_report(&relay, &envelope(&r)),
        Posted::Later {
            offline: false,
            after: Some(30_000.0)
        }
    );
    assert_eq!(
        post_report(&relay, &envelope(&r)),
        Posted::Later {
            offline: false,
            after: None
        }
    );
}

#[test]
fn only_an_https_address_is_a_relay() {
    assert_eq!(
        relay_base("https://relay.example.com/"),
        Some("https://relay.example.com".into())
    );
    assert_eq!(
        relay_base("https://relay.example.com/a/b//"),
        Some("https://relay.example.com/a/b".into())
    );
    for bad in [
        "http://relay.example.com",
        "https://u:p@relay.example.com",
        "https://relay.example.com/?x=1",
        "https://relay.example.com/#a",
        "",
        "relay",
    ] {
        assert_eq!(relay_base(bad), None, "{bad}");
    }
}

#[cfg(not(feature = "real-writes"))]
#[test]
fn the_real_relay_is_refused_by_the_write_wall() {
    let transport: Arc<dyn Transport> = Arc::new(HttpTransport::new(None));
    let real = Relay {
        base: "https://edunex-plus-relay.edunex-plus.workers.dev".into(),
        transport,
        user_agent: "x".into(),
    };
    let r = report();
    // Nothing left this computer: as no answer at all.
    assert_eq!(
        post_report(&real, &envelope(&r)),
        Posted::Later {
            offline: true,
            after: None
        }
    );
}
