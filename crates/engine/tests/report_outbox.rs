//! The reports that send themselves (`report-sending.test.ts`'s rules), against a pretend relay on loopback:
//! a problem goes once, by its signature; it goes again only once it went away and came back a week on; asked
//! about once when the Student said to ask; nothing while every source gets no answer.

use edunex_core::models::{
    LogLevel, ProblemReport, ReportSending, ReportsState, Settings, SkippedRow,
};
use edunex_engine::http::transport::HttpTransport;
use edunex_engine::report::kept::{Kept, KeptKind};
use edunex_engine::report::outbox::{Outbox, OutboxDeps};
use edunex_engine::report::relay::Relay;
use edunex_engine::store::MemoryStorage;
use serde_json::json;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

const DAY: f64 = 86_400_000.0;

fn pretend_relay() -> (String, Arc<Mutex<usize>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let posts = Arc::new(Mutex::new(0));
    let counted = posts.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header == "\r\n" || header.is_empty() {
                    break;
                }
                if let Some(v) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let n = {
                let mut posts = counted.lock().unwrap();
                *posts += 1;
                *posts
            };
            let answer = format!(
                r#"{{"id":"r-{n}","noteToken":"t","issue":null,"duplicate":false,"seen":1}}"#
            );
            let _ = write!(
                stream,
                "HTTP/1.1 201 Created\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (base, posts)
}

struct Deps {
    now: Mutex<f64>,
    settings: Mutex<Settings>,
    kept: Mutex<Option<Kept>>,
    state: Mutex<Option<ReportsState>>,
    online: Mutex<bool>,
}

impl OutboxDeps for Deps {
    fn now(&self) -> f64 {
        *self.now.lock().unwrap()
    }
    fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }
    fn os(&self) -> String {
        "Linux".into()
    }
    fn kept_for(&self, feed: &str) -> Option<Kept> {
        self.kept.lock().unwrap().clone().filter(|k| k.feed == feed)
    }
    fn build(&self, feed: &str) -> ProblemReport {
        serde_json::from_value(json!({
            "format": 2, "version": "2.0.0-test", "at": 0, "sources": [], "log": [],
            "problems": [{ "feed": feed, "datasets": [], "kind": "skipped", "check": "x", "rows": [], "at": 0, "pages": [] }]
        }))
        .unwrap()
    }
    fn get(&self) -> Option<ReportsState> {
        self.state.lock().unwrap().clone()
    }
    fn set(&self, state: ReportsState) {
        *self.state.lock().unwrap() = Some(state);
    }
    fn online(&self) -> bool {
        *self.online.lock().unwrap()
    }
    fn log(&self, _level: LogLevel, _message: &str) {}
}

fn settings(sending: &str) -> Settings {
    serde_json::from_value(json!({
        "theme": "system", "lang": "id", "mutedAlerts": [], "closeToTray": true, "trayExplained": false,
        "deadlineReminders": [48, 24, 3], "classSoonAlerts": false, "phoneQuietHours": null,
        "attendanceTarget": 80, "attendanceTargets": {}, "needsAhead": 7, "openWith": {}, "autoUpdate": true,
        "firstScanDone": true, "reportSending": sending, "reportAsked": false
    }))
    .unwrap()
}

fn kept(check: &str) -> Kept {
    Kept {
        feed: "six.bills".into(),
        kind: KeptKind::Skipped,
        check: check.into(),
        rows: vec![SkippedRow {
            row: "1 - Ganjil · 5.400.000".into(),
            why: check.into(),
            blank: None,
        }],
        datasets: vec!["six.bills".into()],
        at: 0.0,
        pages: vec![],
        affects: vec![],
        last_good_at: None,
    }
}

fn outbox(sending: &str) -> (Outbox, Arc<Deps>, Arc<Mutex<usize>>) {
    let (base, posts) = pretend_relay();
    let deps = Arc::new(Deps {
        now: Mutex::new(1_000.0),
        settings: Mutex::new(settings(sending)),
        kept: Mutex::new(None),
        state: Mutex::new(None),
        online: Mutex::new(true),
    });
    let relay = Relay {
        base,
        transport: Arc::new(HttpTransport::new(None)),
        user_agent: "EdunexPlus/test".into(),
    };
    let mut outbox = Outbox::new(
        deps.clone(),
        Arc::new(MemoryStorage::default()),
        Some(relay),
    );
    outbox.load();
    (outbox, deps, posts)
}

#[test]
fn a_problem_goes_once_and_again_only_after_it_went_away_for_a_week() {
    let (mut outbox, deps, posts) = outbox("auto");
    let problem = kept("Kolom tidak dikenal 9");
    *deps.kept.lock().unwrap() = Some(problem.clone());
    outbox.on_kept(&problem);
    outbox.tick();
    assert_eq!(*posts.lock().unwrap(), 1);
    assert_eq!(deps.get().unwrap().sent.len(), 1);

    // The same problem again, its numbers aside: it went already.
    outbox.on_kept(&kept("Kolom tidak dikenal 12"));
    outbox.tick();
    assert_eq!(*posts.lock().unwrap(), 1);

    // It went away (its page read well) and came back a week later: it goes again.
    *deps.now.lock().unwrap() += DAY;
    outbox.on_forgotten(&problem, true);
    *deps.now.lock().unwrap() += 7.0 * DAY;
    outbox.on_kept(&problem);
    outbox.tick();
    assert_eq!(*posts.lock().unwrap(), 2);
}

#[test]
fn nothing_goes_while_nothing_answers_and_it_goes_when_something_does() {
    let (mut outbox, deps, posts) = outbox("auto");
    let problem = kept("x");
    *deps.kept.lock().unwrap() = Some(problem.clone());
    *deps.online.lock().unwrap() = false;
    outbox.on_kept(&problem);
    outbox.tick();
    assert_eq!(*posts.lock().unwrap(), 0);
    let wait = outbox.next_wake().unwrap();
    assert_eq!(wait - deps.now(), 5.0 * 60_000.0);
    *deps.online.lock().unwrap() = true;
    outbox.wake();
    outbox.tick();
    assert_eq!(*posts.lock().unwrap(), 1);
}

#[test]
fn asked_once_when_the_student_said_to_ask() {
    let (mut outbox, deps, posts) = outbox("ask");
    let problem = kept("x");
    *deps.kept.lock().unwrap() = Some(problem.clone());
    outbox.on_kept(&problem);
    let asking = deps.get().unwrap().asking.unwrap();
    assert!(asking.first);
    assert_eq!(asking.feed, "six.bills");
    assert!(outbox.dismiss());
    outbox.on_kept(&problem);
    assert!(deps.get().unwrap().asking.is_none(), "asked once");
    assert_eq!(*posts.lock().unwrap(), 0);
    // Answering "send them by themselves" sends the one asked about.
    deps.settings.lock().unwrap().report_sending = Some(ReportSending::Auto);
    let other = Kept {
        feed: "six.krs".into(),
        ..kept("y")
    };
    *deps.kept.lock().unwrap() = Some(other.clone());
    deps.settings.lock().unwrap().report_sending = Some(ReportSending::Ask);
    deps.settings.lock().unwrap().report_asked = Some(true);
    outbox.on_kept(&other);
    assert!(deps.get().unwrap().asking.is_some());
    outbox.chose(ReportSending::Auto);
    deps.settings.lock().unwrap().report_sending = Some(ReportSending::Auto);
    outbox.tick();
    assert_eq!(*posts.lock().unwrap(), 1);
}
