//! The pretend world for Edunex's Rust tests: the same pretend Edunex the TypeScript tests use (`test/pretend`),
//! served on loopback by the harness's server (`test/differential/serve.ts`), started once per test binary.
//! Tests take turns on it (one world), each from a fresh reset. Without Node and the repo's `node_modules`,
//! [`World::take`] says so and the tests pass without running: the parity and in-memory tests still hold.
//!
//! A [`Harness`] is Edunex started on a [`MemoryContext`] through the harness's wire: "signing in" runs every
//! feed as a start does, "refresh" runs them again as a refresh does (the scheduler, which runs them on its
//! timers, is the engine's). The world's clock follows the engine's: each request carries it, and builders run
//! after the world is moved to it.
#![allow(dead_code)]

use edunex_core::models::Task;
use edunex_core::models::datasets as ds;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::EngineError;
use edunex_engine::http::transport::{
    HttpTransport, Method, NetworkError, Request, Response, Transport,
};
use edunex_engine::sources::edunex::differential::{BodyKind, FEEDS, Run};
use edunex_engine::sources::six::differential::PretendWire;
use edunex_engine::sources::source::Datasets;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

pub const MINUTE: Millis = 60_000;
pub const HOUR: Millis = 60 * MINUTE;
pub const TOKEN: &str = "pretend-edunex-token";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `Date.parse` of an ISO time with its zone, for expectations.
pub fn at(text: &str) -> f64 {
    edunex_engine::sources::edunex::times::parse_zoned(text).unwrap_or_else(|| panic!("{text}"))
        as f64
}

#[derive(Default)]
pub struct JumpClock(pub Mutex<Millis>);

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

struct Server {
    base: String,
    _child: Child,
}

/// The loopback world, shared by a test binary's tests one at a time.
pub struct World {
    base: String,
    _turn: MutexGuard<'static, ()>,
}

fn server() -> Option<&'static Server> {
    static SERVER: OnceLock<Option<Server>> = OnceLock::new();
    SERVER
        .get_or_init(|| {
            let root = root();
            if !root.join("node_modules/.bin/jiti").exists() {
                eprintln!("edunex tests: no node_modules; the pretend world isn't served, so this test doesn't run");
                return None;
            }
            let node = Path::new("/home/pabs/tools/node22/bin");
            let path = match std::env::var("PATH") {
                Ok(path) if node.exists() => format!("{}:{path}", node.display()),
                Ok(path) => path,
                Err(_) => String::new(),
            };
            // The shell stops the server once this process's end of its input closes (the tests are over).
            let mut child = Command::new("sh")
                .args([
                    "-c",
                    "node_modules/.bin/jiti test/differential/serve.ts --port 0 & pid=$!; cat >/dev/null; kill $pid",
                ])
                .current_dir(&root)
                .env("PATH", path)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            let mut line = String::new();
            BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
            let port = serde_json::from_str::<Value>(&line).ok()?["port"].as_u64()?;
            Some(Server {
                base: format!("http://127.0.0.1:{port}"),
                _child: child,
            })
        })
        .as_ref()
}

impl World {
    /// The world, once the tests before this one are done with it; None without Node.
    pub fn take() -> Option<World> {
        static TURN: Mutex<()> = Mutex::new(());
        let turn = TURN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let server = server()?;
        Some(World {
            base: server.base.clone(),
            _turn: turn,
        })
    }

    pub fn control(&self, path: &str, body: Option<Value>) -> Value {
        control(&self.base, path, body)
    }

    /// A fresh world at `now` (default: the recordings' 2026-10-08 08:12 WIB); its t0.
    pub fn reset(&self, now: Option<&str>) -> Millis {
        let body = match now {
            Some(now) => json!({ "now": now }),
            None => json!({}),
        };
        self.control("reset", Some(body))["t0"].as_i64().unwrap()
    }
}

/// A control call to the world at `base`.
pub fn control(base: &str, path: &str, body: Option<Value>) -> Value {
    {
        let url = format!("{base}/__control/{path}");
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut response = match body {
            Some(body) => agent
                .post(&url)
                .header("content-type", "application/json")
                .send(body.to_string())
                .unwrap(),
            None => agent.get(&url).call().unwrap(),
        };
        let text = response.body_mut().read_to_string().unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert!(value.get("error").is_none(), "/__control/{path}: {value}");
        value
    }
}

/// What the engine sent that wasn't a read: method, path and JSON body (or the bytes' length).
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    pub method: &'static str,
    pub host: String,
    pub path: String,
    pub body: Value,
    pub headers: Vec<(String, String)>,
}

type Before = Box<dyn Fn(&Request) + Send + Sync>;
type After = Box<dyn Fn(&Request, Response) -> Response + Send + Sync>;

/// Notes every write the engine sends; a test can act just before a request leaves (`before`), or on its
/// answer before the engine gets it (`after`: the world changing at that moment, or an answer edited).
pub struct Writes {
    inner: Arc<dyn Transport>,
    pub sent: Mutex<Vec<Sent>>,
    pub before: Mutex<Option<Arc<Before>>>,
    pub after: Mutex<Option<Arc<After>>>,
}

impl Writes {
    pub fn before(&self, hook: impl Fn(&Request) + Send + Sync + 'static) {
        *self.before.lock().unwrap() = Some(Arc::new(Box::new(hook)));
    }

    pub fn after(&self, hook: impl Fn(&Request, Response) -> Response + Send + Sync + 'static) {
        *self.after.lock().unwrap() = Some(Arc::new(Box::new(hook)));
    }

    pub fn clear(&self) {
        *self.before.lock().unwrap() = None;
        *self.after.lock().unwrap() = None;
    }

    fn noted(&self, request: &Request) -> Result<Response, NetworkError> {
        let before = self.before.lock().unwrap().clone();
        if let Some(before) = before {
            before(request);
        }
        let response = self.inner.request(request)?;
        let after = self.after.lock().unwrap().clone();
        Ok(match after {
            Some(after) => after(request, response),
            None => response,
        })
    }
}

impl Transport for Writes {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        if request.method != Method::Get {
            let url = url::Url::parse(&request.url).unwrap();
            let body = match &request.body {
                None => Value::Null,
                Some(bytes) => {
                    serde_json::from_slice(bytes).unwrap_or(json!({ "bytes": bytes.len() }))
                }
            };
            self.sent.lock().unwrap().push(Sent {
                method: request.method.as_str(),
                host: url.host_str().unwrap_or("").to_string(),
                path: url.path().to_string(),
                body,
                headers: request.headers.clone(),
            });
        }
        self.noted(request)
    }
}

pub struct Harness {
    pub world: World,
    pub clock: Arc<JumpClock>,
    pub run: Run,
    pub writes: Arc<Writes>,
    /// Each feed's last outcome.
    pub outcomes: Mutex<BTreeMap<String, Result<(), EngineError>>>,
}

impl Harness {
    /// Edunex started over a fresh world at `now`, with `saved` datasets, not yet read.
    pub fn start(world: World, now: Option<&str>, saved: BTreeMap<String, Value>) -> Harness {
        let t0 = world.reset(now);
        let clock = Arc::new(JumpClock(Mutex::new(t0)));
        let wire: Arc<dyn Transport> = Arc::new(BodyKind::new(Arc::new(PretendWire::new(
            Arc::new(HttpTransport::pretend(&world.base)),
            clock.clone(),
        ))));
        let writes = Arc::new(Writes {
            inner: wire,
            sent: Mutex::default(),
            before: Mutex::default(),
            after: Mutex::default(),
        });
        let run = Run::start(writes.clone(), clock.clone(), TOKEN, saved).unwrap();
        Harness {
            world,
            clock,
            run,
            writes,
            outcomes: Mutex::default(),
        }
    }

    /// Signed in to Edunex: every feed read once, as a start does. None without Node.
    pub fn signed_in(now: Option<&str>) -> Option<Harness> {
        let h = Harness::start(World::take()?, now, BTreeMap::new());
        h.refresh();
        Some(h)
    }

    /// Every feed again, as a refresh does; each feed's outcome kept.
    pub fn refresh(&self) {
        for (feed, outcome) in self.run.pass(&FEEDS) {
            self.outcomes.lock().unwrap().insert(feed, outcome);
        }
    }

    /// One feed now.
    pub fn feed(&self, name: &str) -> Result<(), EngineError> {
        self.run.feed(name)
    }

    pub fn now(&self) -> Millis {
        self.clock.now()
    }

    /// Moves the engine's clock on (the world follows with the next request or builder).
    pub fn advance(&self, ms: Millis) {
        *self.clock.0.lock().unwrap() += ms;
    }

    /// A builder of the pretend world (`target`: "edunex" or "world"), run at the engine's time.
    pub fn call(&self, target: &str, method: &str, args: Value) -> Value {
        self.world
            .control("clock", Some(json!({ "set": self.now() })));
        self.world.control(
            "call",
            Some(json!({ "target": target, "method": method, "args": args })),
        )["value"]
            .clone()
    }

    pub fn edunex(&self, method: &str, args: Value) -> Value {
        self.call("edunex", method, args)
    }

    /// `h.world.edunex.task(id).attributes.answers`.
    pub fn answers_on(&self, task_id: u64) -> Vec<Value> {
        self.edunex("task", json!([task_id]))["attributes"]["answers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Every request the world saw: (method, host, path with query, status).
    pub fn log(&self) -> Vec<(String, String, String, Value)> {
        self.world
            .control("log", None)
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["method"].as_str().unwrap().to_string(),
                    r["host"].as_str().unwrap().to_string(),
                    r["path"].as_str().unwrap().to_string(),
                    r["status"].clone(),
                )
            })
            .collect()
    }

    pub fn tasks(&self) -> Vec<Task> {
        self.run
            .context
            .get::<ds::EdunexTasks>()
            .unwrap_or_default()
    }

    pub fn task(&self, id: u64) -> Task {
        self.tasks()
            .into_iter()
            .find(|t| t.id == id as f64)
            .unwrap_or_else(|| panic!("Task {id} isn't in the list"))
    }

    pub fn dataset(&self, name: &str) -> Option<Value> {
        self.run.context.datasets().get(name).cloned()
    }

    /// The first failure of the last refresh, if any (what the source's status would say).
    pub fn failure(&self) -> Option<EngineError> {
        self.outcomes
            .lock()
            .unwrap()
            .values()
            .find_map(|o| o.clone().err())
    }

    pub fn act(&self, name: &str, input: Value) -> Result<Value, EngineError> {
        let result = self.run.act(name, &input);
        // What an action asked to run (the Presence after a hand-in), as the scheduler would.
        let names: Vec<&str> = FEEDS.to_vec();
        for feed in self.run.context.take_asked(&names) {
            let _ = self.run.feed(&feed);
        }
        result
    }

    /// The writes the engine sent to Edunex's API, as "METHOD /path" with ids as ":id".
    pub fn answer_writes(&self) -> Vec<String> {
        self.writes
            .sent
            .lock()
            .unwrap()
            .iter()
            .filter(|w| w.path.starts_with("/course/task/answers"))
            .map(|w| {
                let path = w.path.trim_end_matches(|c: char| c.is_ascii_digit());
                let path = if path.len() < w.path.len() {
                    format!("{path}:id")
                } else {
                    path.to_string()
                };
                format!("{} {path}", w.method)
            })
            .collect()
    }

    /// The last write of a kind, with the fields Edunex reads (`data.attributes` when it's there).
    pub fn last_write(&self, method: &str, path: &str) -> Option<Value> {
        self.writes
            .sent
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|w| w.method == method && regex::Regex::new(path).unwrap().is_match(&w.path))
            .map(|w| {
                let fields = &w.body["data"]["attributes"];
                if fields.is_null() {
                    w.body.clone()
                } else {
                    fields.clone()
                }
            })
    }

    /// The writes sent to Edunex's API (not its storage).
    pub fn edunex_writes(&self) -> Vec<Sent> {
        self.writes
            .sent
            .lock()
            .unwrap()
            .iter()
            .filter(|w| w.host == "api-edunex.cognisia.id")
            .cloned()
            .collect()
    }

    /// A handle on the world's builders that a hook can keep.
    pub fn controller(&self) -> Controller {
        Controller {
            base: self.world.base.clone(),
            clock: self.clock.clone(),
        }
    }
}

/// The world's builders, for a hook to call while a request is under way.
#[derive(Clone)]
pub struct Controller {
    base: String,
    clock: Arc<JumpClock>,
}

impl Controller {
    pub fn edunex(&self, method: &str, args: Value) -> Value {
        control(
            &self.base,
            "clock",
            Some(json!({ "set": self.clock.now() })),
        );
        control(
            &self.base,
            "call",
            Some(json!({ "target": "edunex", "method": method, "args": args })),
        )["value"]
            .clone()
    }
}

/// A regular expression as the world's builders take it.
pub fn re(pattern: &str) -> Value {
    json!({ "$re": pattern })
}
