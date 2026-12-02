//! The differential harness's runner on the Rust side (`test/differential/README.md`, "Plugging in the Rust
//! engine"): the pretend world served by `test/differential/serve.ts`, the wire to it, and a scenario played
//! through the Rust engine exactly as `test/differential/run.ts` plays it through the TS engine. Shared by
//! `tests/differential.rs` and `benches/sync.rs`.
#![allow(dead_code)]

use edunex_core::models::SourceId;
use edunex_engine::alerts::{LocalZone, ZoneWall};
use edunex_engine::engine::source_name;
use edunex_engine::engine::wiring::{Wiring, WiringDeps};
use edunex_engine::http::transport::{
    FailReason, HttpTransport, NetworkError, Redirect, Request, Response, Transport,
};
use edunex_engine::store::{MemoryStorage, MemoryVault, Storage};
use edunex_engine::sync::StepClock;
use edunex_engine::{Clock, Engine, EngineDeps, EngineError};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

pub const PRETEND_EDUNEX_TOKEN: &str = "pretend-edunex-token";
pub const PRETEND_SIX_COOKIE: &str = "khongguan=pretend-six-session";

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `node_modules/.bin/jiti`, with Node from `EDUNEX_NODE_BIN` (a folder) first on PATH when it's set.
pub fn jiti() -> Command {
    let root = repo_root();
    let mut command = Command::new(root.join("node_modules/.bin/jiti"));
    command.current_dir(&root);
    if let Ok(bin) = std::env::var("EDUNEX_NODE_BIN") {
        let path = std::env::var("PATH").unwrap_or_default();
        command.env("PATH", format!("{bin}:{path}"));
    }
    command
}

/// The pretend world over loopback HTTP, in its own Node process for as long as this lives.
pub struct Server {
    child: Child,
    pub port: u16,
}

impl Server {
    pub fn start() -> Self {
        let mut child = jiti()
            .args(["test/differential/serve.ts", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("node_modules/.bin/jiti (copy node_modules in: docs/rust/README.md)");
        let mut line = String::new();
        BufReader::new(child.stdout.take().expect("stdout"))
            .read_line(&mut line)
            .expect("the server's first line");
        let port = serde_json::from_str::<Value>(&line).expect("{\"port\":…}")["port"]
            .as_u64()
            .expect("a port") as u16;
        Self { child, port }
    }

    pub fn base(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn control(&self, path: &str, body: Option<Value>) -> Value {
        control(self.port, path, body)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn control(port: u16, path: &str, body: Option<Value>) -> Value {
    let url = format!("http://127.0.0.1:{port}/__control/{path}");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build()
        .into();
    let mut response = match body {
        Some(body) => agent
            .post(&url)
            .header("content-type", "application/json")
            .send(body.to_string()),
        None => agent.get(&url).call(),
    }
    .unwrap_or_else(|e| panic!("/__control/{path}: {e}"));
    let text = response.body_mut().read_to_string().expect("a body");
    let value: Value = serde_json::from_str(&text).expect("JSON");
    assert!(
        response.status().is_success(),
        "/__control/{path}: {}",
        value["error"]
    );
    value
}

/// The wire (README, "The wire"): every request to the world on loopback with its real host, the engine's
/// clock, whether redirects are followed (by the world, never here) and its timeout; counted as in flight on
/// the step clock until its answer is read, so the clock waits for it.
pub struct Wire {
    inner: HttpTransport,
    clock: StepClock,
}

/// The CPU time (ns) the HTTP client took on the engine's threads, for the sync bench's breakdown.
pub static HTTP_CPU_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Wire {
    pub fn new(base: &str, clock: StepClock) -> Self {
        Self {
            inner: HttpTransport::pretend(base),
            clock,
        }
    }
}

impl Transport for Wire {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let _busy = self.clock.busy();
        let mut wired = request.clone();
        let header = |wired: &mut Request, name: &str, value: String| {
            wired.headers.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            wired.headers.push((name.into(), value));
        };
        header(&mut wired, "x-pretend-now", self.clock.now().to_string());
        let follow = if request.redirect == Redirect::Manual {
            "manual"
        } else {
            "follow"
        };
        header(&mut wired, "x-pretend-redirect", follow.into());
        if let Some(timeout) = request.timeout_ms {
            header(&mut wired, "x-pretend-timeout-ms", timeout.to_string());
        }
        // The world plays the timeout on its clock: none in real time, where a busy box's slow answer from the
        // world (one request at a time) would read as the site not answering.
        wired.timeout_ms = None;
        if request.body.is_some() {
            // Edunex's JSON writes are text, storage uploads bytes.
            let text = request.headers.iter().any(|(n, v)| {
                n.eq_ignore_ascii_case("content-type")
                    && (v.contains("json") || v.starts_with("text/"))
            });
            header(
                &mut wired,
                "x-pretend-body",
                if text { "text" } else { "bytes" }.into(),
            );
        }
        wired.redirect = Redirect::Manual;
        let ticket = self.clock.answer_ticket();
        let before = edunex_engine::sync::step_clock::thread_cpu_ns();
        let answer = self.inner.request(&wired);
        HTTP_CPU_NS.fetch_add(
            edunex_engine::sync::step_clock::thread_cpu_ns().saturating_sub(before),
            std::sync::atomic::Ordering::Relaxed,
        );
        // What runs at once starts before any answer is handled, and answers are handled one at a time in
        // the order they came, as in TS.
        self.clock.answer_in_turn(ticket);
        let mut response = answer?;
        if response.status == 599
            && let Some(kind) = response.headers.get("x-pretend-network-error")
        {
            let reason = match kind.as_str() {
                "offline" => FailReason::Offline,
                "timeout" => FailReason::Timeout,
                _ => FailReason::Failed,
            };
            return Err(NetworkError::new(reason, response.body));
        }
        if let Some(url) = response.headers.get("x-pretend-url") {
            response.url = url.clone();
        }
        response.headers.retain(|name, _| {
            !name.starts_with("x-pretend-")
                && !matches!(
                    name.as_str(),
                    "connection" | "date" | "content-length" | "transfer-encoding" | "keep-alive"
                )
        });
        Ok(response)
    }
}

/// A world reset to a scenario, and the clock the engine runs on.
pub struct World {
    pub port: u16,
    pub base: String,
    pub clock: StepClock,
    pub t0: i64,
}

impl World {
    pub fn reset(server: &Server, scenario: &str) -> Self {
        let t0 = server.control("reset", Some(json!({ "scenario": scenario })))["t0"]
            .as_i64()
            .expect("t0");
        Self {
            port: server.port,
            base: server.base(),
            clock: StepClock::new(t0),
            t0,
        }
    }

    pub fn wire(&self) -> Arc<Wire> {
        Arc::new(Wire::new(&self.base, self.clock.clone()))
    }

    /// Lets the clock run a second at a time until `work` is done (SIX is read 2 s a page), at most ten minutes.
    pub fn until<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> T {
        let handle = std::thread::spawn(work);
        for _ in 0..600 {
            if handle.is_finished() {
                break;
            }
            self.clock.advance(1_000);
        }
        assert!(handle.is_finished(), "still waiting after ten minutes");
        handle.join().expect("the work")
    }

    /// Every request the world saw, as the RawDump has them.
    pub fn log(&self) -> Vec<Value> {
        control(self.port, "log", None)
            .as_array()
            .expect("a log")
            .iter()
            .map(|r| {
                json!({
                    "at": r["at"],
                    "method": r["method"],
                    "url": format!("https://{}{}", r["host"].as_str().unwrap_or(""), r["path"].as_str().unwrap_or("")),
                    "status": r["status"],
                })
            })
            .collect()
    }
}

#[derive(Default, Clone)]
pub struct Options {
    pub check_for_updates: bool,
    pub start_due_only: bool,
    pub quick_refresh: bool,
}

/// The engine as `startTsEngine` builds it: in-memory disk and keyring, Bahasa Indonesia on a first start,
/// version 2.0.0-test, randomness at 0.5, with its alerts.
pub fn start_engine(
    world: &World,
    options: &Options,
    storage: Arc<MemoryStorage>,
    vault: Arc<MemoryVault>,
) -> Engine {
    let mut deps = EngineDeps::new(
        world.wire(),
        Arc::new(world.clock.clone()),
        storage.clone(),
        vault,
    );
    deps.check_for_updates = options.check_for_updates;
    deps.start_due_only = options.start_due_only;
    deps.quick_refresh = options.quick_refresh;
    // With the alerts, the phone channel (unlinked) and the report's outbox, as createEngine builds them; this
    // computer's clock on WIB, as the TS runner's TZ.
    let wiring = WiringDeps::new(LocalZone::fixed(7.0 * 3_600_000.0));
    let (engine, _) = Wiring::engine(deps, wiring);
    let first = storage.read("state.json").ok().flatten().is_none();
    engine.load();
    if first {
        let patch = json!({ "lang": "id" });
        engine
            .update_settings(patch.as_object().expect("a patch"))
            .expect("lang id");
    }
    engine.start();
    engine
}

/// An action's result as the bridge would carry it: the value, or the error's kind.
pub fn settled(result: Result<Value, EngineError>) -> Value {
    match result {
        Ok(value) => json!({ "ok": true, "value": value }),
        Err(error) => json!({
            "ok": false,
            "kind": serde_json::to_value(error.kind).unwrap_or_default(),
            "message": error.message,
        }),
    }
}

pub fn registered() -> Vec<SourceId> {
    edunex_engine::sources::sources()
        .iter()
        .map(|s| s.id())
        .collect()
}

/// The first full read: Edunex, then SIX, then five seconds for ITB's calendar and what's left. A source
/// the Rust engine doesn't have yet isn't signed in to.
pub fn first_read(
    engine: &Engine,
    world: &World,
    edunex: bool,
    six: bool,
    actions: &mut Vec<Value>,
) {
    let have = registered();
    for (id, wanted, session) in [
        (
            SourceId::Edunex,
            edunex,
            json!({ "token": PRETEND_EDUNEX_TOKEN }),
        ),
        (SourceId::Six, six, json!({ "cookie": PRETEND_SIX_COOKIE })),
    ] {
        if !wanted || !have.contains(&id) {
            continue;
        }
        let e = engine.clone();
        let result = world.until(move || e.sign_in(id, &session, None).map(|()| Value::Null));
        actions.push(
            json!({ "name": format!("signIn {}", source_name(id)), "result": settled(result) }),
        );
    }
    world.clock.advance(5_000);
}

fn source_named(name: &str) -> Option<SourceId> {
    match name {
        "edunex" => Some(SourceId::Edunex),
        "six" => Some(SourceId::Six),
        "itb" => Some(SourceId::Itb),
        _ => None,
    }
}

/// Plays one scenario (as `runScenario`) and returns its RawDump.
pub fn run_scenario(server: &Server, scenario: &Value) -> Value {
    let id = scenario["id"].as_str().expect("an id");
    let world = World::reset(server, id);
    let options = Options {
        check_for_updates: scenario["checkForUpdates"] == json!(true),
        ..Options::default()
    };
    let engine = start_engine(&world, &options, Arc::default(), Arc::default());
    let mut actions = Vec::new();
    first_read(
        &engine,
        &world,
        scenario["edunex"] != json!(false),
        scenario["six"] != json!(false),
        &mut actions,
    );
    if scenario["change"] == json!(true) {
        server.control("change", Some(json!({ "now": world.clock.now() })));
        let refresh = scenario["refresh"].as_str().unwrap_or("all");
        let only = source_named(refresh);
        let e = engine.clone();
        let result = world.until(move || {
            e.refresh(only);
            Ok(Value::Null)
        });
        // A refresh of a source the Rust engine doesn't have yet reads nothing, and isn't compared.
        if only.is_none_or(|s| registered().contains(&s)) {
            actions
                .push(json!({ "name": format!("refresh {refresh}"), "result": settled(result) }));
        }
        world.clock.advance(5_000);
    }
    if let Some(tail) = scenario["tailMs"].as_i64().filter(|t| *t > 0) {
        world.clock.advance(tail);
    }
    let snapshot = engine.snapshot();
    engine.stop();
    if std::env::var("DIFFERENTIAL_DEBUG").is_ok() {
        for entry in engine.log().entries() {
            eprintln!(
                "  log {} {:?} {} {}",
                entry.at as i64 - world.t0,
                entry.level,
                entry.area,
                entry.message
            );
        }
    }
    json!({
        "scenario": id,
        "t0": world.t0,
        "now": world.clock.now(),
        "datasets": serde_json::to_value(&snapshot.datasets).expect("datasets"),
        "statuses": serde_json::to_value(&snapshot.statuses).expect("statuses"),
        "settings": serde_json::to_value(&snapshot.settings).expect("settings"),
        "actions": actions,
        "requests": world.log(),
    })
}

/// Which source a dataset belongs to; None for the app's own (the update notice, the alerts).
pub fn dataset_owner(name: &str) -> Option<Option<SourceId>> {
    match name.split('.').next() {
        Some("edunex") | Some("local") => Some(Some(SourceId::Edunex)),
        Some("six") => Some(Some(SourceId::Six)),
        Some("itb") => Some(Some(SourceId::Itb)),
        Some("app") if name == "app.update" => Some(None),
        _ => None,
    }
}

/// Which source a request belongs to: SIX's public catalog is ITB's, on SIX's site; None for the app's own.
pub fn request_owner(host: &str, path: &str) -> Option<SourceId> {
    match host {
        "six.itb.ac.id" if path.starts_with("/pub/") || path == "/pub" => Some(SourceId::Itb),
        "six.itb.ac.id" => Some(SourceId::Six),
        "goitb.id" => Some(SourceId::Itb),
        "api.github.com" => None,
        _ => Some(SourceId::Edunex),
    }
}

/// Datasets whose value holds when they were read: compared only whole (every source ported).
pub const TIMED: [&str; 3] = ["six.checkIn", "six.countLog", "six.classResults"];

/// A scenario run while some sources aren't ported: what can match without them. Their datasets, statuses,
/// actions and requests are left out, and so are the milliseconds (ITB's catalog shares SIX's line, so SIX's
/// pages land later in TS's run), but every dataset's hash and every request's order must match.
/// Returns what differs, and apart from it what may differ only because the milliseconds do: the requests
/// (a retry landing inside the run or after its end, or in another order).
pub fn compare_partial(
    golden: &Value,
    golden_requests: &Value,
    dump: &Value,
    have: &[SourceId],
) -> (Vec<String>, Vec<String>) {
    let mine = |owner: Option<SourceId>| owner.is_none_or(|s| have.contains(&s));
    let mut lines = Vec::new();
    let empty = serde_json::Map::new();
    let golden_sets = golden["datasets"].as_object().unwrap_or(&empty);
    let ours: std::collections::BTreeMap<&str, &Value> = dump["datasets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| Some((d["name"].as_str()?, d)))
        .collect();
    let names: std::collections::BTreeSet<&str> = golden_sets
        .keys()
        .map(String::as_str)
        .chain(ours.keys().copied())
        .filter(|n| dataset_owner(n).is_some_and(mine))
        .collect();
    for name in names {
        // These carry the moment of the read (the count's history, what SIX did after a class, the check-in
        // window's reads), which moves with the milliseconds.
        if TIMED.contains(&name) {
            if golden_sets.contains_key(name) != ours.contains_key(name) {
                lines.push(format!("dataset {name}: in one run only"));
            }
            continue;
        }
        match (golden_sets.get(name), ours.get(name)) {
            (Some(_), None) => lines.push(format!("dataset {name}: missing from the run")),
            (None, Some(d)) => lines.push(format!(
                "dataset {name}: not in the golden (hash {})",
                d["hash"]
            )),
            (Some(g), Some(d)) if g["hash"] != d["hash"] => lines.push(format!(
                "dataset {name}: hash {} → {}",
                g["hash"], d["hash"]
            )),
            _ => {}
        }
    }
    let without_time = |s: &Value| {
        let mut s = s.clone();
        if let Some(o) = s.as_object_mut() {
            o.remove("updatedAt");
        }
        s
    };
    for status in golden["statuses"].as_array().into_iter().flatten() {
        let Some(source) = status["source"].as_str().and_then(source_named) else {
            continue;
        };
        if !have.contains(&source) {
            continue;
        }
        let ours = dump["statuses"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|s| s["source"] == status["source"]);
        let theirs = edunex_core::json::stringify_sorted(&without_time(status));
        let ours = ours.map(|s| edunex_core::json::stringify_sorted(&without_time(s)));
        if ours.as_deref() != Some(theirs.as_str()) {
            lines.push(format!(
                "status {}: {theirs} → {}",
                status["source"],
                ours.unwrap_or_default()
            ));
        }
    }
    let action_mine = |a: &Value| {
        let name = a["name"].as_str().unwrap_or("");
        let source = name.rsplit(' ').next().and_then(source_named);
        source.is_none_or(|s| have.contains(&s))
    };
    let theirs: Vec<&Value> = golden["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|a| action_mine(a))
        .collect();
    let ours: Vec<&Value> = dump["actions"].as_array().into_iter().flatten().collect();
    if theirs.len() != ours.len()
        || theirs.iter().zip(&ours).any(|(a, b)| {
            edunex_core::json::stringify_sorted(a) != edunex_core::json::stringify_sorted(b)
        })
    {
        lines.push(format!("actions: {theirs:?} → {ours:?}"));
    }
    if edunex_core::json::stringify_sorted(&golden["settings"])
        != edunex_core::json::stringify_sorted(&dump["settings"])
    {
        lines.push("settings differ".into());
    }
    let key = |method: &str, host: &str, path: &str, status: &Value| {
        format!("{method} {host}{path} {status}")
    };
    let theirs: Vec<String> = golden_requests
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            mine(request_owner(
                r["host"].as_str().unwrap_or(""),
                r["path"].as_str().unwrap_or(""),
            ))
        })
        .map(|r| {
            key(
                r["method"].as_str().unwrap_or(""),
                r["host"].as_str().unwrap_or(""),
                r["path"].as_str().unwrap_or(""),
                &r["status"],
            )
        })
        .collect();
    let mut ours: Vec<(i64, String)> = dump["requests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let url = r["url"].as_str()?.strip_prefix("https://")?;
            let (host, path) = url.split_at(url.find('/').unwrap_or(url.len()));
            Some((
                r["at"].as_i64()?,
                key(r["method"].as_str()?, host, path, &r["status"]),
            ))
        })
        .collect();
    ours.sort();
    let ours: Vec<String> = ours.into_iter().map(|(_, k)| k).collect();
    let mut timing = Vec::new();
    match theirs.iter().zip(&ours).position(|(g, a)| g != a) {
        // The milliseconds move the order too (a retry's timer, ITB's catalog taking a turn in SIX's line):
        // the run against the TS engine with the same sources says whether the order is right.
        Some(i) => timing.push(format!("request {i}: {} → {}", theirs[i], ours[i])),
        None if theirs.len() != ours.len() => {
            let extra = if theirs.len() > ours.len() {
                &theirs[ours.len()..]
            } else {
                &ours[theirs.len()..]
            };
            timing.push(format!(
                "requests: {} → {} (the same up to {:?})",
                theirs.len(),
                ours.len(),
                extra
            ));
        }
        None => {}
    }
    (lines, timing)
}
