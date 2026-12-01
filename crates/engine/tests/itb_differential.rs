//! ITB's feeds against the differential harness's loopback world (`test/differential`): for every scenario
//! the loopback server can play, the calendar and catalog the Rust feeds publish must have the hashes the TS
//! engine's goldens hold. Opt in: start `node_modules/.bin/jiti test/differential/serve.ts --port 0` and run
//!
//!   ITB_DIFFERENTIAL_BASE=http://127.0.0.1:<port> ITB_DIFFERENTIAL_GOLDEN=<repo>/test/differential/golden \
//!   cargo test -p edunex-engine --test itb_differential -- --ignored --nocapture
//!
//! The catalog's golden is a moment in the TS engine's whole run: the pages it had read by then, each stamped
//! with when it was read, and SIX's own pages (in the same line) decided those moments. So ITB's feeds run
//! here on their own, but each request goes out at the moment the golden's request log saw it, and the run
//! counts as over (its session ended: nothing more is stored) where that log has no more of ITB's requests.
//! What's compared is everything else: which pages, in what order, what was read from them and stored, and
//! when it was saved.

use edunex_core::hash_of;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::http::transport::{
    FailReason, HttpTransport, NetworkError, Request, Response, Transport,
};
use edunex_engine::sources::itb::differential::run_itb_feeds;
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

const ITB_HOSTS: [&str; 2] = ["goitb.id", "publik.akademik.itb.ac.id"];

fn is_itb(host: &str, path: &str) -> bool {
    ITB_HOSTS.contains(&host) || (host == "six.itb.ac.id" && path.starts_with("/pub/kur2024"))
}

/// Sends each of ITB's requests at the moment the golden's log saw it; past the log's last one, the run is over.
struct Replay {
    inner: Arc<dyn Transport>,
    clock: Arc<JumpClock>,
    t0: Millis,
    /// (host, path, ms after t0, taken)
    log: Mutex<Vec<(String, String, Millis, bool)>>,
    over: Mutex<bool>,
}

impl Replay {
    fn over(&self) -> bool {
        *self.over.lock().unwrap()
    }
}

impl Transport for Replay {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let url = url::Url::parse(&request.url).unwrap();
        let host = url.host_str().unwrap_or("").to_string();
        let path = match url.query() {
            Some(query) => format!("{}?{query}", url.path()),
            None => url.path().to_string(),
        };
        let at = {
            let mut log = self.log.lock().unwrap();
            let found = log
                .iter_mut()
                .find(|(h, p, _, taken)| !taken && *h == host && *p == path);
            match found {
                Some(entry) => {
                    entry.3 = true;
                    Some(entry.2)
                }
                None => None,
            }
        };
        let Some(at) = at else {
            *self.over.lock().unwrap() = true;
            return Err(NetworkError::new(
                FailReason::Offline,
                "past the golden's run",
            ));
        };
        self.clock.sleep_until(self.t0 + at);
        self.inner.request(request)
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

fn read(path: &str) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

#[test]
#[ignore = "needs the harness's loopback world running"]
fn itb_scenarios_publish_the_goldens_calendar_and_catalog() {
    let var = |name: &str| {
        std::env::var(format!("ITB_{name}")).or_else(|_| std::env::var(format!("SIX_{name}")))
    };
    let (Ok(base), Ok(golden_dir)) = (var("DIFFERENTIAL_BASE"), var("DIFFERENTIAL_GOLDEN")) else {
        eprintln!("itb_differential: ITB_DIFFERENTIAL_BASE and ITB_DIFFERENTIAL_GOLDEN aren't set");
        return;
    };
    let first_sync = read(&format!("{golden_dir}/first-sync.json")).expect("first-sync golden");
    let scenarios = control(&base, "scenarios", None);
    let mut compared = Vec::new();
    let mut differ = Vec::new();
    for scenario in scenarios.as_array().unwrap() {
        let id = scenario["id"].as_str().unwrap();
        if scenario["inMemoryOnly"].is_string() || !scenario["act"].is_null() {
            continue;
        }
        let (Some(golden), Some(requests)) = (
            read(&format!("{golden_dir}/{id}.json")),
            read(&format!("{golden_dir}/{id}.requests.json")),
        ) else {
            continue;
        };
        // What the catalog orders its pages by, as the TS run had it: a dataset without a value is first-sync's.
        let mut saved = BTreeMap::new();
        for name in ["six.student", "edunex.outline"] {
            let Some(entry) = golden["datasets"].get(name) else {
                continue;
            };
            let value = entry
                .get("value")
                .or_else(|| first_sync["datasets"][name].get("value"))
                .cloned()
                .unwrap();
            saved.insert(name.to_string(), value);
        }
        let log: Vec<(String, String, Millis, bool)> = requests
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["host"].as_str().unwrap().to_string(),
                    r["path"].as_str().unwrap().to_string(),
                    r["at"].as_i64().unwrap(),
                    false,
                )
            })
            .filter(|(host, path, ..)| is_itb(host, path))
            .collect();
        let t0 = control(&base, "reset", Some(json!({ "scenario": id })))["t0"]
            .as_i64()
            .unwrap();
        let clock = Arc::new(JumpClock(Mutex::new(t0)));
        let wire: Arc<dyn Transport> = Arc::new(PretendWire::new(
            Arc::new(HttpTransport::pretend(&base)),
            clock.clone(),
        ));
        let replay = Arc::new(Replay {
            inner: wire,
            clock: clock.clone(),
            t0,
            log: Mutex::new(log),
            over: Mutex::new(false),
        });
        let current = || !replay.over();
        let tail = scenario["tailMs"].as_i64().unwrap_or(0);
        let changes = scenario["change"] == json!(true);
        let change = || {
            if changes {
                control(&base, "change", Some(json!({ "now": clock.now() })));
            }
            clock.sleep_until(clock.now() + tail);
        };
        let runs = run_itb_feeds(
            replay.clone(),
            clock.clone(),
            saved,
            &["itb.calendar", "itb.catalog"],
            &current,
            (changes || tail > 0).then_some(&change as &dyn Fn()),
        )
        .unwrap();
        let last = runs.last().unwrap();
        compared.push(id.to_string());
        for name in ["itb.calendar", "itb.catalog"] {
            let expected = golden["datasets"]
                .get(name)
                .map(|d| d["hash"].as_str().unwrap().to_string());
            let ours = last
                .datasets
                .get(name)
                .map(|json| hash_of(&serde_json::from_str(json).unwrap()));
            if expected != ours {
                let outcomes: Vec<&str> = runs.iter().map(|r| r.outcome.as_str()).collect();
                differ.push(format!(
                    "{id} {name}: golden {expected:?}, rust {ours:?} ({outcomes:?})"
                ));
            }
        }
    }
    eprintln!(
        "itb_differential: {} scenarios compared: {compared:?}",
        compared.len()
    );
    for id in [
        "first-sync",
        "itb-program-500",
        "itb-catalog-layout",
        "itb-calendar-moved",
        "itb-not-a-calendar",
    ] {
        assert!(compared.iter().any(|c| c == id), "{id} was compared");
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
