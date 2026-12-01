//! The window's data (ADR 0001, "Saved data first"): the engine, started on the datasets saved in this
//! computer's data folder, whose snapshot the window draws before anything is asked of the network; then
//! every change the engine publishes, handed to the window as a fresh [`Snapshot`].
//!
//! - **Where:** the OS data folder's `edunex-plus-native` (`EDUNEX_DATA_DIR` instead, for tests), never the
//!   Electron app's folder. Sessions and the phone's topic: the OS keyring, service `edunex-plus`.
//! - **The demo** (`--demo`, `EDUNEX_DEMO=1`): the demo's saved datasets (`scripts/rust/demo-snapshot.json`) in
//!   a store in memory, on a clock stopped at the demo's moment, with no feeds: the pictures and the bench
//!   come out the same every time.
//! - **Alerts:** the engine's own ([`Wiring`]); each notice goes to a [`Notifier`] (the OS's notifications).
//!
//! Toolkit-free: the window passes how a snapshot reaches its thread (`slint::invoke_from_event_loop`), and
//! tests pass a channel.

use crate::notify::{Notifier, notice_text};
use edunex_core::models::SourceStatus;
use edunex_engine::alerts::LocalZone;
use edunex_engine::engine::wiring::{Wiring, WiringDeps};
use edunex_engine::http::transport::{HttpTransport, Transport};
use edunex_engine::store::{DatasetStore, FileStorage, MemoryStorage, MemoryVault, Storage, Vault};
use edunex_engine::sync::{RealTimers, StepClock, Timers};
use edunex_engine::{Engine, EngineDeps, Event};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The demo's saved data, as `scripts/rust/demo-snapshot.mjs` wrote it.
pub const DEMO: &str = include_str!("../../../scripts/rust/demo-snapshot.json");
/// The keyring's service for this app's secrets. Never the sign-in spike's (`edunex-plus-spike*`).
pub const KEYRING_SERVICE: &str = "edunex-plus";
/// This app's folder in the OS data folder: its own, apart from the Electron app's.
const FOLDER: &str = "edunex-plus-native";

/// What the window draws from: every dataset by name, each source's status, the Student's settings.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Shared, so handing the window a new snapshot copies no dataset.
    pub datasets: BTreeMap<String, Arc<Value>>,
    /// As the bridge sends them (`SourceStatus` JSON), Edunex, SIX, ITB.
    pub statuses: Vec<Value>,
    pub settings: Value,
    /// The engine's clock when this was taken.
    pub now: i64,
    /// The demo only: Beranda's reasoning as the TS core worked it out (`derived` in the demo's file), until
    /// `crates/core` does it.
    pub derived: Option<Arc<Value>>,
}

impl Snapshot {
    pub fn dataset(&self, name: &str) -> Option<&Value> {
        self.datasets.get(name).map(|v| v.as_ref())
    }

    /// The demo's file as it is, without an engine (the view model's tests).
    pub fn demo() -> Snapshot {
        let demo: Value = serde_json::from_str(DEMO).expect("demo-snapshot.json is JSON");
        Snapshot {
            datasets: demo["datasets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|d| {
                    Some((
                        d["name"].as_str()?.to_string(),
                        Arc::new(js_numbers(d["value"].clone())),
                    ))
                })
                .collect(),
            statuses: demo["statuses"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(js_numbers)
                .collect(),
            settings: demo["settings"].clone(),
            now: demo["now"].as_i64().unwrap_or_default(),
            derived: Some(Arc::new(demo["derived"].clone())),
        }
    }

    fn of(engine: &Engine, derived: Option<Arc<Value>>) -> Snapshot {
        let taken = engine.snapshot();
        Snapshot {
            datasets: taken
                .datasets
                .into_iter()
                .map(|d| (d.name, Arc::new(js_numbers(d.value))))
                .collect(),
            statuses: taken.statuses.iter().map(status_json).collect(),
            settings: js_numbers(serde_json::to_value(&taken.settings).unwrap_or(Value::Null)),
            now: engine.now(),
            derived,
        }
    }

    /// One event from the engine, as the window's copy takes it.
    fn apply(&mut self, event: &Event, now: i64) {
        match event {
            Event::Dataset { dataset } => {
                self.datasets.insert(
                    dataset.name.clone(),
                    Arc::new(js_numbers(dataset.value.clone())),
                );
            }
            Event::DatasetRemoved { name } => {
                self.datasets.remove(name);
            }
            Event::Status { status } => {
                let json = status_json(status);
                match self
                    .statuses
                    .iter_mut()
                    .find(|s| s["source"] == json["source"])
                {
                    Some(slot) => *slot = json,
                    None => self.statuses.push(json),
                }
            }
            Event::Settings { settings } => {
                self.settings = js_numbers(serde_json::to_value(settings).unwrap_or(Value::Null));
            }
        }
        self.now = now;
    }
}

fn status_json(status: &SourceStatus) -> Value {
    js_numbers(serde_json::to_value(status).unwrap_or(Value::Null))
}

/// Whole numbers as JSON writes them (`1`, not `1.0`): the engine keeps every number as JS does, an f64,
/// and the screens read times and counts as integers, as they read the saved files.
pub fn js_numbers(value: Value) -> Value {
    match value {
        Value::Number(n) if n.is_f64() => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 => {
                Value::from(f as i64)
            }
            _ => Value::Number(n),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(js_numbers).collect()),
        Value::Object(map) => {
            Value::Object(map.into_iter().map(|(k, v)| (k, js_numbers(v))).collect())
        }
        other => other,
    }
}

/// How a snapshot reaches the window's thread.
pub type Deliver = Arc<dyn Fn(Snapshot) + Send + Sync>;

/// How the data layer starts.
pub struct Options {
    /// The demo's saved data, no feeds.
    pub demo: bool,
    /// Where the datasets and the state are saved; the OS data folder's by default.
    pub dir: Option<PathBuf>,
    /// The network; the real one (behind the write wall) by default.
    pub transport: Option<Arc<dyn Transport>>,
    /// The keyring; the OS's, under [`KEYRING_SERVICE`], by default.
    pub vault: Option<Arc<dyn Vault>>,
    pub clock: Option<Arc<dyn Timers>>,
    pub notifier: Arc<dyn Notifier>,
    pub version: String,
}

impl Options {
    /// From the command line and the environment: `--demo` or `EDUNEX_DEMO=1`, `EDUNEX_DATA_DIR`.
    pub fn from_env(notifier: Arc<dyn Notifier>) -> Options {
        let demo = std::env::args().any(|a| a == "--demo")
            || std::env::var("EDUNEX_DEMO").is_ok_and(|v| v == "1");
        Options {
            demo,
            dir: std::env::var_os("EDUNEX_DATA_DIR").map(PathBuf::from),
            transport: None,
            vault: None,
            clock: None,
            notifier,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}

/// The running data layer: the engine (in the demo, one with no sources that is never started) and the
/// window's copy of what it publishes.
pub struct DataLayer {
    engine: Engine,
    wiring: Option<Arc<Wiring>>,
    current: Arc<Mutex<Snapshot>>,
    demo: bool,
}

impl DataLayer {
    /// Loads what's saved (no network) and returns at once with it; the engine then reads on its own
    /// threads, and every change reaches `deliver`, a few at a time.
    pub fn start(options: Options, deliver: Deliver) -> io::Result<DataLayer> {
        if options.demo {
            return Self::demo(deliver);
        }
        let dir = match &options.dir {
            Some(dir) => dir.clone(),
            None => data_folder().ok_or_else(|| io::Error::other("no data folder"))?,
        };
        std::fs::create_dir_all(&dir)?;
        let storage: Arc<dyn Storage> = Arc::new(FileStorage::new(&dir));
        let clock = options
            .clock
            .clone()
            .unwrap_or_else(|| Arc::new(RealTimers::new()));
        let transport = options
            .transport
            .clone()
            .unwrap_or_else(|| Arc::new(HttpTransport::new(None)));
        let vault = options
            .vault
            .clone()
            .unwrap_or_else(|| Arc::new(KeyringVault));
        let mut deps = EngineDeps::new(transport, clock, storage, vault);
        deps.version = options.version.clone();
        deps.random = Arc::new(random);
        let current = Arc::new(Mutex::new(Snapshot::default()));
        deps.emit = Self::follow(current.clone(), deliver, deps.clock.clone());
        let mut wiring = WiringDeps::new(local_zone());
        let shown = options.notifier.clone();
        let lang_of: Arc<Mutex<Option<edunex_engine::engine::WeakEngine>>> = Arc::default();
        let engine_for_lang = lang_of.clone();
        wiring.notify = Arc::new(move |notice| {
            let lang = engine_for_lang
                .lock()
                .ok()
                .and_then(|e| e.as_ref().and_then(|e| e.upgrade()))
                .map(|e| e.settings().lang);
            let (title, body) = notice_text(notice, lang);
            shown.show(&title, &body);
        });
        wiring.os = Arc::new(os_name);
        let (engine, wiring) = Wiring::engine(deps, wiring);
        *lang_of.lock().expect("engine") = Some(engine.downgrade());
        engine.load();
        *current.lock().expect("snapshot") = Snapshot::of(&engine, None);
        engine.start();
        Ok(DataLayer {
            engine,
            wiring: Some(wiring),
            current,
            demo: false,
        })
    }

    /// The demo's saved datasets in a store in memory, loaded the way saved data is, and no feeds.
    fn demo(deliver: Deliver) -> io::Result<DataLayer> {
        let demo: Value = serde_json::from_str(DEMO).map_err(io::Error::other)?;
        let now = demo["now"].as_i64().unwrap_or_default();
        let storage = Arc::new(MemoryStorage::default());
        let saving = DatasetStore::new(Box::new(storage.clone()), |_| {}, None);
        for dataset in demo["datasets"].as_array().into_iter().flatten() {
            let (Some(name), Some(at)) = (dataset["name"].as_str(), dataset["fetchedAt"].as_f64())
            else {
                continue;
            };
            saving.set_value(name, dataset["value"].clone(), at)?;
        }
        let state = json!({
            "format": 1,
            "settings": demo["settings"],
            "statuses": demo["statuses"],
            "feeds": {},
        });
        storage.write("state.json", &edunex_core::json::stringify(&state))?;
        let clock: Arc<dyn Timers> = Arc::new(StepClock::new(now));
        let mut deps = EngineDeps::new(
            Arc::new(HttpTransport::new(None)),
            clock.clone(),
            storage,
            Arc::new(MemoryVault::default()),
        );
        // Nothing to read: the demo is what was saved.
        deps.sources = Vec::new();
        let current = Arc::new(Mutex::new(Snapshot::default()));
        deps.emit = Self::follow(current.clone(), deliver, clock);
        let engine = Engine::new(deps);
        engine.load();
        let derived = Some(Arc::new(demo["derived"].clone()));
        *current.lock().expect("snapshot") = Snapshot::of(&engine, derived);
        Ok(DataLayer {
            engine,
            wiring: None,
            current,
            demo: true,
        })
    }

    /// The engine's events into the window's copy; a burst of them reaches the window as one snapshot.
    fn follow(
        current: Arc<Mutex<Snapshot>>,
        deliver: Deliver,
        clock: Arc<dyn Timers>,
    ) -> edunex_engine::engine::Emit {
        let pending = Arc::new(Mutex::new(false));
        Box::new(move |event: &Event| {
            current.lock().expect("snapshot").apply(event, clock.now());
            let mut waiting = pending.lock().expect("pending");
            if *waiting {
                return;
            }
            *waiting = true;
            drop(waiting);
            let (current, pending, deliver) = (current.clone(), pending.clone(), deliver.clone());
            // Off the engine's thread: the window takes it when it can, with whatever arrived meanwhile.
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(16));
                *pending.lock().expect("pending") = false;
                let snapshot = current.lock().expect("snapshot").clone();
                deliver(snapshot);
            });
        })
    }

    /// What the window draws now.
    pub fn snapshot(&self) -> Snapshot {
        self.current.lock().expect("snapshot").clone()
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn wiring(&self) -> Option<&Arc<Wiring>> {
        self.wiring.as_ref()
    }

    pub fn is_demo(&self) -> bool {
        self.demo
    }

    pub fn stop(&self) {
        if !self.demo {
            self.engine.stop();
        }
    }
}

/// This computer's data folder for the app: `$XDG_DATA_HOME` (`~/.local/share`) on Linux, `Application
/// Support` on macOS, `%APPDATA%` on Windows; then [`FOLDER`].
pub fn data_folder() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home.map(|h| h.join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home.map(|h| h.join(".local/share")))
    }?;
    Some(base.join(FOLDER))
}

/// Secrets in the OS keyring (Secret Service, Keychain, Credential Manager), under [`KEYRING_SERVICE`].
pub struct KeyringVault;

impl KeyringVault {
    fn entry(name: &str) -> io::Result<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, name).map_err(io::Error::other)
    }
}

impl Vault for KeyringVault {
    fn get(&self, name: &str) -> io::Result<Option<String>> {
        match Self::entry(name)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(io::Error::other(error)),
        }
    }
    fn set(&self, name: &str, value: &str) -> io::Result<()> {
        Self::entry(name)?
            .set_password(value)
            .map_err(io::Error::other)
    }
    fn delete(&self, name: &str) -> io::Result<()> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(io::Error::other(error)),
        }
    }
}

/// The computer's own offset from UTC at a moment, for times in alert text (ITB's times stay WIB whatever
/// this is): the OS's time zone rules, as JS reads them. WIB where they can't be read.
fn local_zone() -> LocalZone {
    LocalZone::new(|at| offset_at(at).unwrap_or(7.0 * 3_600_000.0))
}

#[cfg(unix)]
fn offset_at(at: f64) -> Option<f64> {
    let seconds = (at / 1000.0).floor() as libc::time_t;
    // SAFETY: localtime_r writes only into `tm`, which lives on this stack frame.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::localtime_r(&seconds, &mut tm) };
    (!done.is_null()).then_some(tm.tm_gmtoff as f64 * 1000.0)
}

#[cfg(not(unix))]
fn offset_at(_at: f64) -> Option<f64> {
    None
}

fn os_name() -> String {
    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
}

/// The engine's jitter: different on every call, without a dependency for it.
fn random() -> f64 {
    use std::hash::{BuildHasher, Hasher};
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    (hasher.finish() >> 11) as f64 / (1u64 << 53) as f64
}
