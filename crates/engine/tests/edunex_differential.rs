//! Edunex's feeds and actions against the differential harness's loopback world (`test/differential`): for
//! every scenario, the Edunex datasets the Rust feeds publish must have the hashes the TS engine's goldens hold,
//! the world must see the same Edunex requests (method, path with query, status, ms after the start), and the
//! Student's hand-in actions must return what TS returned. Opt in: start
//! `node_modules/.bin/jiti test/differential/serve.ts --port 0` and run
//!
//!   EDUNEX_DIFFERENTIAL_BASE=http://127.0.0.1:<port> EDUNEX_DIFFERENTIAL_GOLDEN=<repo>/test/differential/golden \
//!   cargo test -p edunex-engine --test edunex_differential -- --ignored --nocapture
//!
//! As the TS run does: Edunex is read at the start (t0), the world changes and Edunex is read again at t0 + 40 s
//! (after SIX's first read in the TS run), and the Student's actions follow a second apart from t0 + 40 s.

use edunex_core::hash_of;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::http::transport::{HttpTransport, Transport};
use edunex_engine::sources::edunex::differential::{BodyKind, FEEDS, Run};
use edunex_engine::sources::six::differential::PretendWire;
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

fn control(base: &str, path: &str, body: Option<Value>) -> Value {
    let url = format!("{base}/__control/{path}");
    let mut response = match body {
        Some(body) => ureq::post(&url)
            .header("content-type", "application/json")
            .send(body.to_string())
            .unwrap(),
        None => ureq::get(&url).call().unwrap(),
    };
    serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap()
}

/// When the TS run reads Edunex again after the world changed, and when the Student's first action runs.
const AFTER: Millis = 40_000;
/// When the scheduler tries a failed feed again.
const RETRY: Millis = 30_000;

fn edunex_host(host: &str) -> bool {
    host == "api-edunex.cognisia.id" || host.ends_with(".blob.core.windows.net")
}

/// A request as the golden form keeps it, sorted.
fn requests(list: &Value, time: &str) -> Vec<String> {
    let mut out: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| edunex_host(r["host"].as_str().unwrap_or("")))
        .map(|r| {
            format!(
                "{} {} {}{} {}",
                r[time],
                r["method"].as_str().unwrap(),
                r["host"].as_str().unwrap(),
                r["path"].as_str().unwrap(),
                r["status"]
            )
        })
        .collect();
    out.sort();
    out
}

/// Numbers as numbers, whatever their JSON spelling.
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

/// The Student's actions of the scenarios that hand in, as the TS scenarios write them.
fn actions(id: &str, run: &Run, clock: &JumpClock, t0: Millis) -> Vec<(String, Value)> {
    const OPEN: u64 = 117_003;
    let mut out = Vec::new();
    let mut at = t0 + AFTER;
    let mut act = |name: &str, action: &str, input: Value| {
        clock.0.lock().map(|mut now| *now = (*now).max(at)).unwrap();
        let result = match run.act(action, &input) {
            Ok(value) => json!({ "ok": true, "value": value }),
            Err(error) => {
                json!({ "ok": false, "kind": format!("{:?}", error.kind), "message": error.message })
            }
        };
        // What the action asked to run (the Presence after a hand-in), as the scheduler would.
        for feed in run.context.take_asked(&FEEDS) {
            let _ = run.feed(&feed);
        }
        out.push((name.to_string(), result.clone()));
        at += 1_000;
        result
    };
    match id {
        "hand-in" => {
            let bytes: Vec<u8> = b"%PDF-1.7 jawaban".to_vec();
            let uploaded = act(
                "uploadFile",
                "uploadFile",
                json!({ "taskId": OPEN, "name": "jawaban.pdf", "contentType": "application/pdf", "bytes": bytes }),
            );
            let file = json!({ "name": "jawaban.pdf", "url": uploaded["value"]["url"] });
            let hand_in =
                json!({ "taskId": OPEN, "files": [file], "text": "<p>Berikut jawaban saya.</p>" });
            act("saveDraft", "saveDraft", hand_in.clone());
            act("saveDraft again", "saveDraft", hand_in.clone());
            act("submit", "submit", hand_in);
        }
        "hand-in-export-fails" => {
            act(
                "submit",
                "submit",
                json!({ "taskId": OPEN, "files": [], "text": "<p>Jawaban.</p>" }),
            );
        }
        _ => {}
    }
    out
}

#[test]
#[ignore = "needs the harness's loopback world running"]
fn edunex_scenarios_publish_the_goldens_datasets_with_the_same_requests() {
    let (Ok(base), Ok(golden)) = (
        std::env::var("EDUNEX_DIFFERENTIAL_BASE"),
        std::env::var("EDUNEX_DIFFERENTIAL_GOLDEN"),
    ) else {
        eprintln!(
            "edunex_differential: EDUNEX_DIFFERENTIAL_BASE and EDUNEX_DIFFERENTIAL_GOLDEN aren't set"
        );
        return;
    };
    let only = std::env::var("EDUNEX_DIFFERENTIAL_ONLY").ok();
    let scenarios = control(&base, "scenarios", None);
    let mut compared = 0;
    let mut differ = Vec::new();
    for scenario in scenarios.as_array().unwrap() {
        let id = scenario["id"].as_str().unwrap();
        if scenario["edunex"] == json!(false)
            || scenario["inMemoryOnly"].is_string()
            || only.as_deref().is_some_and(|o| o != id)
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(format!("{golden}/{id}.json")) else {
            continue;
        };
        let golden_run: Value = serde_json::from_str(&text).unwrap();
        let golden_requests: Value = serde_json::from_str(
            &std::fs::read_to_string(format!("{golden}/{id}.requests.json")).unwrap(),
        )
        .unwrap();
        let t0 = control(&base, "reset", Some(json!({ "scenario": id })))["t0"]
            .as_i64()
            .unwrap();
        let clock = Arc::new(JumpClock(Mutex::new(t0)));
        let wire: Arc<dyn Transport> = Arc::new(BodyKind::new(Arc::new(PretendWire::new(
            Arc::new(HttpTransport::pretend(&base)),
            clock.clone(),
        ))));
        let run = Run::start(wire, clock.clone(), "pretend-edunex-token", BTreeMap::new()).unwrap();
        let mut outcomes: Vec<String> = Vec::new();
        let pass = |outcomes: &mut Vec<String>, feeds: &[&str]| {
            let mut failed = Vec::new();
            for (feed, result) in run.pass(feeds) {
                if let Err(error) = result {
                    outcomes.push(format!("{feed}: {:?}: {}", error.kind, error.message));
                    failed.push(feed);
                }
            }
            failed
        };
        let failed = pass(&mut outcomes, &FEEDS);
        // The scheduler tries a failed feed again half a minute later (its first back-off), unless the session
        // ended (the liveness feed refused).
        let ended = outcomes
            .iter()
            .any(|o| o.starts_with("edunex.account: Unauthorized"));
        if !failed.is_empty() && !ended {
            *clock.0.lock().unwrap() = t0 + RETRY;
            let failed: Vec<&str> = failed.iter().map(String::as_str).collect();
            pass(&mut outcomes, &failed);
        }
        // The world changes after the first read; Edunex is read again when the refresh is Edunex's.
        let refresh = scenario["refresh"].as_str();
        if scenario["change"] == json!(true) {
            *clock.0.lock().unwrap() = t0 + AFTER;
            control(&base, "change", Some(json!({ "now": t0 + AFTER })));
            if matches!(refresh, Some("edunex" | "all")) {
                pass(&mut outcomes, &FEEDS);
            }
        }
        let acted = actions(id, &run, &clock, t0);
        compared += 1;

        // The datasets.
        let ours = run.context.datasets();
        let theirs = golden_run["datasets"].as_object().unwrap();
        let names: std::collections::BTreeSet<&str> = theirs
            .keys()
            .map(String::as_str)
            .chain(ours.keys().map(String::as_str))
            .filter(|n| n.starts_with("edunex.") || *n == "local.owner")
            .collect();
        for name in names {
            let expected = theirs.get(name).and_then(|d| d["hash"].as_str());
            let got = ours.get(name).map(hash_of);
            if expected != got.as_deref() {
                differ.push(format!(
                    "{id} {name}: golden {expected:?}, rust {got:?} ({outcomes:?})"
                ));
            }
        }
        // The actions.
        for (name, result) in &acted {
            let expected = golden_run["actions"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["name"] == json!(name))
                .map(|a| a["result"].clone());
            if expected.as_ref().map(normalise) != Some(normalise(result)) {
                differ.push(format!(
                    "{id} action {name}:\n   rust {result}\n golden {}",
                    expected.unwrap_or(Value::Null)
                ));
            }
        }
        // The requests.
        let theirs = requests(&golden_requests, "at");
        let ours = requests(&control(&base, "log", None), "sinceT0");
        // Where a feed failed or Edunex ended other than live, how many requests the TS engine sends depends on
        // its scheduler (feeds side by side and the line giving up on the waiting ones, a 401 checked again on the
        // liveness feed, a refused liveness check stopping the others): said, not failed. So is a long tail,
        // where the scheduler's own timers read Edunex again.
        let live = golden_run["statuses"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["source"] == json!("edunex") && s["state"] == json!("live"));
        let strict = live && outcomes.is_empty() && scenario["tailMs"].as_i64().unwrap_or(0) == 0;
        if theirs != ours && !strict {
            eprintln!(
                "edunex_differential: {id} (a feed failed, or a long tail): requests golden {}, rust {}",
                theirs.len(),
                ours.len()
            );
        } else if theirs != ours {
            let extra: Vec<&String> = ours
                .iter()
                .filter(|r| !theirs.contains(r))
                .take(5)
                .collect();
            let missing: Vec<&String> = theirs
                .iter()
                .filter(|r| !ours.contains(r))
                .take(5)
                .collect();
            differ.push(format!(
                "{id} requests: golden {}, rust {}; rust only {extra:?}; golden only {missing:?}",
                theirs.len(),
                ours.len()
            ));
        }
    }
    eprintln!("edunex_differential: {compared} scenarios compared");
    assert!(compared > 0);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
