//! SIX's feeds against the differential harness's loopback world (`test/differential`, from the harness
//! child): for each SIX scenario, the datasets the Rust feeds publish must have the hashes the TS engine's
//! goldens hold. Opt in: start `node_modules/.bin/jiti test/differential/serve.ts --port 0` and run
//!
//!   SIX_DIFFERENTIAL_BASE=http://127.0.0.1:<port> SIX_DIFFERENTIAL_GOLDEN=<repo>/test/differential/golden \
//!   cargo test -p edunex-engine --test six_differential -- --ignored --nocapture
//!
//! Only the datasets that don't depend on when they were read are compared (the count's history and what SIX
//! did after a class carry the read's moment, and the engine child's scheduler decides those).

use edunex_core::hash_of;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::http::transport::HttpTransport;
use edunex_engine::sources::six::differential::{PretendWire, run_six_feeds};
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

const COMPARED: [&str; 10] = [
    "six.student",
    "six.courses",
    "six.schedule",
    "six.scheduleMonths",
    "six.scheduleUnread",
    "six.transcript",
    "six.progress",
    "six.curriculum",
    "six.krs",
    "six.bills",
];
const FEEDS: [&str; 6] = [
    "six.status",
    "six.schedule",
    "six.transcript",
    "six.curriculum",
    "six.krs",
    "six.bills",
];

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

#[test]
#[ignore = "needs the harness's loopback world running"]
fn six_scenarios_publish_the_goldens_datasets() {
    let (Ok(base), Ok(golden)) = (
        std::env::var("SIX_DIFFERENTIAL_BASE"),
        std::env::var("SIX_DIFFERENTIAL_GOLDEN"),
    ) else {
        eprintln!("six_differential: SIX_DIFFERENTIAL_BASE and SIX_DIFFERENTIAL_GOLDEN aren't set");
        return;
    };
    let scenarios = control(&base, "scenarios", None);
    let mut compared = 0;
    let mut differ = Vec::new();
    for scenario in scenarios.as_array().unwrap() {
        let id = scenario["id"].as_str().unwrap();
        // SIX's own scenarios: read once, then (with a change to the world) read again, as a refresh would.
        let plain = scenario["six"] != json!(false)
            && scenario["act"].is_null()
            && scenario["inMemoryOnly"] != json!(true);
        if !id.starts_with("six-") && !id.starts_with("report-") || !plain {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(format!("{golden}/{id}.json")) else {
            continue;
        };
        let golden: Value = serde_json::from_str(&text).unwrap();
        let t0 = control(&base, "reset", Some(json!({ "scenario": id })))["t0"]
            .as_i64()
            .unwrap();
        let clock = Arc::new(JumpClock(Mutex::new(t0)));
        let wire = Arc::new(PretendWire::new(
            Arc::new(HttpTransport::pretend(&base)),
            clock.clone(),
        ));
        // A change to the world after the first read, then the feeds again, as a refresh would.
        // A scenario that waits a while after (`tailMs`: SIX's 429 pause) gets its feeds' next runs after it.
        let tail = scenario["tailMs"].as_i64().unwrap_or(0);
        let changes = scenario["change"] == json!(true);
        let change = || {
            if changes {
                control(&base, "change", Some(json!({ "now": clock.now() })));
            }
            clock.sleep_until(clock.now() + tail);
        };
        let changes = changes || tail > 0;
        let runs = run_six_feeds(
            wire,
            clock.clone(),
            "khongguan=pretend-six-session",
            BTreeMap::new(),
            false,
            &FEEDS,
            changes.then_some(&change as &dyn Fn()),
        )
        .unwrap();
        let last = runs.last().unwrap();
        compared += 1;
        for name in COMPARED {
            let expected = golden["datasets"][name]["hash"].as_str();
            let ours = last
                .datasets
                .get(name)
                .map(|json| hash_of(&serde_json::from_str(json).unwrap()));
            if expected != ours.as_deref() {
                let outcomes: Vec<&str> = runs.iter().map(|r| r.outcome.as_str()).collect();
                differ.push(format!(
                    "{id} {name}: golden {expected:?}, rust {ours:?} ({outcomes:?})"
                ));
            }
        }
    }
    eprintln!("six_differential: {compared} SIX scenarios compared");
    assert!(compared > 0);
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
