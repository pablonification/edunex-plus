//! The engine (`src/engine/engine.ts`, ADR 0001): sources, feeds, the dataset store and per-source status,
//! with the network, time, disk and keyring injected. The desktop runs it on its own threads; tests run it
//! whole against the pretend world.
//!
//! What it promises, as TS does: saved data first (a start shows what's saved before anything is asked of
//! the network), feeds independent of each other, a status per source, and writes only when the Student
//! asks. Everything it publishes is the TS engine's JSON.
//!
//! Alerts (`src/engine/alerts`) and the problem report (`src/engine/report`) plug in through [`EngineHooks`],
//! which does nothing by default; [`wiring::Wiring`] is the app's (alerts, the phone, kept pages, the
//! outbox), as `engine.ts` wires them.

pub mod app_log;
pub mod settings;
pub mod updates;
pub mod wiring;

use crate::clock::{Clock, Millis};
use crate::errors::{Detail, EngineError, ErrorKind};
use crate::http::pace::Line;
use crate::http::transport::{NetworkError, Request, Response, Transport};
use crate::sources::source::{Feed, FeedRead, Source, SourceContext, unnoted};
use crate::store::{DatasetStore, Storage, StoreEvent, Vault};
use crate::sync::Timers;
use crate::sync::scheduler::{FeedSpec, Scheduler};
use app_log::{AppLog, error_line};
use edunex_core::models::datasets;
use edunex_core::models::{
    ChangedPage, DatasetPayload, LogLevel, Settings, SkippedRow, SourceAsks, SourceId, SourceState,
    SourceStatus, UpdateCheckResult, UpdateNotice,
};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};
use updates::{UpdateCheck, UpdateDeps, is_newer_release};

const STATE_FORMAT: u64 = 1;
/// Coming back more often than this reads nothing more (recheck_attendance).
const RECHECK_GAP: Millis = 60_000;

/// Every source, in the order TS lists them (`SourceId.options`): statuses keep this order.
pub const SOURCE_IDS: [SourceId; 3] = [SourceId::Edunex, SourceId::Six, SourceId::Itb];

/// What the window hears (`Event` in `src/core/contract.ts`, the engine's part of it).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type")]
pub enum Event {
    #[serde(rename = "dataset")]
    Dataset { dataset: DatasetPayload },
    #[serde(rename = "dataset.removed")]
    DatasetRemoved { name: String },
    #[serde(rename = "status")]
    Status { status: SourceStatus },
    #[serde(rename = "settings")]
    Settings { settings: Settings },
}

/// What the window asks for at start (`Snapshot` in `src/core/snapshot.ts`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Snapshot {
    pub version: String,
    pub datasets: Vec<DatasetPayload>,
    pub statuses: Vec<SourceStatus>,
    pub settings: Settings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relay: Option<bool>,
}

/// Where alerts and the problem report plug in (their own children port them). Every call has a default
/// that does nothing, so the engine runs whole without them.
pub trait EngineHooks: Send + Sync {
    /// Every event the store and the engine emit (alerts watch datasets change).
    fn observe(&self, _event: &Event) {}
    /// A dataset read again with nothing changed: plans that look at when it was read still need to know.
    fn touched(&self, _name: &str) {}
    /// What notes one run of a feed of a signed-in source for a report (`kept.during`); none by default.
    fn read_for(&self, _feed: &str, _shows: Option<&'static [&'static str]>) -> Arc<dyn FeedRead> {
        unnoted()
    }
    /// That run ended (`read` is what [`EngineHooks::read_for`] gave it). `current`: false once the session
    /// it ran under ended.
    fn read_done(
        &self,
        _feed: &str,
        _shows: Option<&'static [&'static str]>,
        _read: &Arc<dyn FeedRead>,
        _outcome: Result<(), &EngineError>,
        _current: bool,
    ) {
    }
    /// Saved data and the state are loaded (`feeds`: each feed's history as saved, or `{}`).
    fn loaded(&self, _feeds: &Value) {}
    /// Each feed's history to save with the state (`kept.histories()`); None keeps what was loaded.
    fn histories(&self) -> Option<Value> {
        None
    }
    /// Another Student's data arrived, or the source was signed out of: what its feeds' reads did is no
    /// one's now (`kept.forgetReads`).
    fn forget_reads(&self, _source: SourceId) {}
    /// A source's session ended (signed out, expired, replaced): what's kept for it goes.
    fn session_ended(&self, _source: SourceId) {}
    /// Signed out of everything: the alerts' and reports' own state goes too.
    fn signed_out_of_everything(&self) {}
    /// A good read of Edunex (the phone's "laptop hasn't checked" warning moves on), or none any more.
    fn edunex_checked(&self, _at: Option<Millis>) {}
    fn start(&self) {}
    fn stop(&self) {}
}

struct NoHooks;
impl EngineHooks for NoHooks {}

pub type Emit = Box<dyn Fn(&Event) + Send + Sync>;
pub type Random = Arc<dyn Fn() -> f64 + Send + Sync>;

pub struct EngineDeps {
    pub transport: Arc<dyn Transport>,
    pub clock: Arc<dyn Timers>,
    pub storage: Arc<dyn Storage>,
    pub vault: Arc<dyn Vault>,
    pub version: String,
    pub emit: Emit,
    pub random: Random,
    pub sources: Vec<Arc<dyn Source>>,
    /// Asks GitHub once a day for a newer release (packaged builds only).
    pub check_for_updates: bool,
    /// Only releases carrying a file this matches are offered (the phone's APK).
    pub release_asset: Option<regex::Regex>,
    /// The app's own log, which the shell writes to as well; one of its own without it.
    pub log: Option<Arc<AppLog>>,
    /// The maintainer's report relay (ADR 0014); "" for none.
    pub relay: String,
    /// Starts like an app opened many times a day (the phone): the sign-in checks at once, every other feed
    /// when it's due, counted from its last good read (saved with the state).
    pub start_due_only: bool,
    /// A manual refresh leaves a feed with a `refresh_after` alone when it read well within that.
    pub quick_refresh: bool,
    /// This build's stamp of the datasets' shapes.
    pub shapes: Option<String>,
    pub hooks: Option<Arc<dyn EngineHooks>>,
}

impl EngineDeps {
    /// The engine as `test/engine/harness.ts` builds it: Bahasa Indonesia once started, fixed randomness,
    /// every source ported so far, nothing that reaches past the transport given.
    pub fn new(
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Timers>,
        storage: Arc<dyn Storage>,
        vault: Arc<dyn Vault>,
    ) -> Self {
        Self {
            transport,
            clock,
            storage,
            vault,
            version: "2.0.0-test".into(),
            emit: Box::new(|_| {}),
            random: Arc::new(|| 0.5),
            sources: crate::sources::sources(),
            check_for_updates: false,
            release_asset: None,
            log: None,
            relay: String::new(),
            start_due_only: false,
            quick_refresh: false,
            shapes: None,
            hooks: None,
        }
    }
}

fn session_key(source: SourceId) -> String {
    format!("{}.session", source_name(source))
}

pub fn source_name(source: SourceId) -> &'static str {
    match source {
        SourceId::Edunex => "edunex",
        SourceId::Six => "six",
        SourceId::Itb => "itb",
    }
}

fn source_of(feed: &str) -> Option<SourceId> {
    match feed.split('.').next() {
        Some("edunex") => Some(SourceId::Edunex),
        Some("six") => Some(SourceId::Six),
        Some("itb") => Some(SourceId::Itb),
        _ => None,
    }
}

/// How much a failure matters in the log: no answer, an ended session or the service waiting on the
/// Student is a warning; a page that changed or a refusal an error.
fn level_of(error: &EngineError) -> LogLevel {
    match error.kind {
        ErrorKind::Offline | ErrorKind::Unauthorized | ErrorKind::ActionNeeded => LogLevel::Warn,
        _ => LogLevel::Error,
    }
}

fn state_name(state: SourceState) -> &'static str {
    match state {
        SourceState::SignedOut => "signed-out",
        SourceState::Connecting => "connecting",
        SourceState::Live => "live",
        SourceState::Offline => "offline",
        SourceState::Expired => "expired",
        SourceState::Changed => "changed",
        SourceState::ActionNeeded => "action-needed",
    }
}

/// A change to a source's status (`Partial<SourceStatus>`): `Some(None)` clears an optional field.
#[derive(Default, Clone)]
struct StatusPatch {
    state: Option<SourceState>,
    updated_at: Option<Option<f64>>,
    detail: Option<Option<String>>,
    changed_pages: Option<Option<Vec<ChangedPage>>>,
    asks: Option<Option<SourceAsks>>,
}

/// The feeds' outcomes and what the engine knows of each (the TS closure's maps).
#[derive(Default)]
struct Book {
    /// The latest outcome of every feed, in the order first seen: None when it worked.
    outcomes: Vec<(String, Option<EngineError>)>,
    /// Orders requests leaving and lost connections landing, so an answer only speaks for what came before it.
    tick: u64,
    /// When each feed's current "no answer at all" outcome landed (a tick).
    unreachable_at: HashMap<String, u64>,
    /// Per source: when the request behind its latest answer left (a tick).
    answered: HashMap<SourceId, u64>,
    background: HashSet<String>,
    refresh_after: HashMap<String, Millis>,
    pages: HashMap<String, &'static [&'static str]>,
    parts: HashMap<String, &'static [&'static str]>,
    cadences: HashMap<String, Millis>,
    rechecked: HashMap<SourceId, Millis>,
}

impl Book {
    fn set_outcome(&mut self, feed: &str, outcome: Option<EngineError>) {
        match self.outcomes.iter_mut().find(|(n, _)| n == feed) {
            Some(slot) => slot.1 = outcome,
            None => self.outcomes.push((feed.to_string(), outcome)),
        }
    }
}

#[derive(Default)]
struct Sessions {
    generations: HashMap<SourceId, u64>,
    sessions: HashMap<SourceId, Value>,
    /// The context each source started its session with: its feeds hold it weakly, so it lives as long as
    /// the session does (and its feeds' runs then land nowhere).
    contexts: HashMap<SourceId, Arc<dyn SourceContext>>,
}

struct Inner {
    deps: EngineDeps,
    hooks: Arc<dyn EngineHooks>,
    log: Arc<AppLog>,
    store: DatasetStore,
    scheduler: Scheduler,
    updates: Option<UpdateCheck>,
    user_agent: String,
    relay: Option<String>,
    statuses: Mutex<Vec<SourceStatus>>,
    settings: Mutex<Settings>,
    book: Mutex<Book>,
    /// When each feed last read without an error, in the order first read (saved when start_due_only).
    last_reads: Mutex<Vec<(String, Millis)>>,
    sessions: Mutex<Sessions>,
    /// Whose data each source holds now (their NIM).
    students: Mutex<HashMap<SourceId, String>>,
    /// The state file's `feeds` (the report's feed histories) as loaded, kept as is until the report
    /// is ported.
    feed_histories: Mutex<Value>,
    lines: Mutex<HashMap<String, Line>>,
    transports: Mutex<HashMap<SourceId, Arc<dyn Transport>>>,
    saving: Mutex<()>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The engine. Cheap to clone: every clone is the same engine.
#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

impl Engine {
    pub fn new(deps: EngineDeps) -> Self {
        let log = deps
            .log
            .clone()
            .unwrap_or_else(|| Arc::new(AppLog::new(deps.clock.clone())));
        let hooks = deps.hooks.clone().unwrap_or_else(|| Arc::new(NoHooks));
        let user_agent = format!(
            "EdunexPlus/{} (+https://github.com/pablonification/edunex-plus)",
            deps.version
        );
        let relay = (!deps.relay.is_empty()).then(|| deps.relay.trim_end_matches('/').to_string());
        let scheduler = {
            let random = deps.random.clone();
            Scheduler::new(
                deps.clock.clone(),
                // Feeds report their own outcome (see add_feed); the scheduler only uses failures to back off.
                |_, _| {},
                move || random(),
                |error| error.kind == ErrorKind::Offline && error.unreachable,
            )
        };
        let defaults = settings::defaults();
        let inner = Arc::new_cyclic(|weak: &std::sync::Weak<Inner>| {
            let events = weak.clone();
            let store = DatasetStore::new(
                Box::new(deps.storage.clone()),
                move |event| {
                    if let Some(inner) = events.upgrade() {
                        Engine { inner }.store_event(event);
                    }
                },
                deps.shapes.clone(),
            );
            let updates = deps.check_for_updates.then(|| {
                let published = weak.clone();
                UpdateCheck::new(UpdateDeps {
                    transport: deps.transport.clone(),
                    clock: deps.clock.clone(),
                    storage: deps.storage.clone(),
                    version: deps.version.clone(),
                    user_agent: user_agent.clone(),
                    log: Some(log.clone()),
                    asset: deps.release_asset.clone(),
                    publish: Box::new(move |notice: Option<UpdateNotice>| {
                        let Some(inner) = published.upgrade() else {
                            return;
                        };
                        let now = inner.deps.clock.now() as f64;
                        let _ = match notice {
                            Some(notice) => inner
                                .store
                                .set_value(
                                    "app.update",
                                    serde_json::to_value(notice).unwrap_or_default(),
                                    now,
                                )
                                .map(|_| ()),
                            None => inner.store.remove("app.update"),
                        };
                    }),
                })
            });
            Inner {
                statuses: Mutex::new(
                    SOURCE_IDS
                        .iter()
                        .map(|source| SourceStatus {
                            source: *source,
                            state: SourceState::SignedOut,
                            updated_at: None,
                            detail: None,
                            changed_pages: None,
                            asks: None,
                        })
                        .collect(),
                ),
                settings: Mutex::new(defaults),
                book: Mutex::default(),
                last_reads: Mutex::default(),
                sessions: Mutex::default(),
                students: Mutex::default(),
                feed_histories: Mutex::new(json!({})),
                lines: Mutex::default(),
                transports: Mutex::default(),
                saving: Mutex::default(),
                store,
                scheduler,
                updates,
                user_agent,
                relay,
                hooks,
                log,
                deps,
            }
        });
        Self { inner }
    }

    /// What the engine was made with.
    pub fn deps(&self) -> &EngineDeps {
        &self.inner.deps
    }

    /// The engine's clock's reading.
    pub fn now(&self) -> Millis {
        self.inner.deps.clock.now()
    }

    /// How the engine names itself to every site.
    pub fn user_agent(&self) -> String {
        self.inner.user_agent.clone()
    }

    fn source(&self, id: SourceId) -> Option<Arc<dyn Source>> {
        self.deps().sources.iter().find(|s| s.id() == id).cloned()
    }

    fn liveness_of(&self, id: SourceId) -> Option<&'static str> {
        self.source(id).and_then(|s| s.liveness())
    }

    /// A handle that doesn't keep the engine alive (for what the engine itself holds, as its hooks).
    pub fn downgrade(&self) -> WeakEngine {
        WeakEngine(Arc::downgrade(&self.inner))
    }

    /// The app's own log.
    pub fn log(&self) -> &Arc<AppLog> {
        &self.inner.log
    }

    /// The dataset store (for the shell's and the hooks' reads).
    pub fn store(&self) -> &DatasetStore {
        &self.inner.store
    }

    fn generation(&self, source: SourceId) -> u64 {
        lock(&self.inner.sessions)
            .generations
            .get(&source)
            .copied()
            .unwrap_or(0)
    }

    fn emit(&self, event: Event) {
        self.emit_ref(&event);
    }

    fn emit_ref(&self, event: &Event) {
        (self.deps().emit)(event);
        self.inner.hooks.observe(event);
    }

    fn store_event(&self, event: StoreEvent) {
        let event = match event {
            StoreEvent::Dataset(dataset) => Event::Dataset { dataset },
            StoreEvent::Removed(name) => Event::DatasetRemoved { name },
        };
        // By reference: a dataset's value can be SIX's whole curriculum.
        self.emit_ref(&event);
        self.follow_student(&event);
    }

    /// Another Student's data arriving on this computer: what the app did and read for the one before
    /// isn't this one's to report.
    fn follow_student(&self, event: &Event) {
        let Event::Dataset { dataset } = event else {
            return;
        };
        let source = match dataset.name.as_str() {
            "edunex.account" => SourceId::Edunex,
            "six.student" => SourceId::Six,
            _ => return,
        };
        let Some(nim) = dataset.value.get("nim").and_then(Value::as_str) else {
            return;
        };
        let before = lock(&self.inner.students).insert(source, nim.to_string());
        if before.is_some_and(|before| before != nim) {
            self.inner.log.clear();
            self.inner.hooks.forget_reads(source);
        }
    }

    fn save_state(&self) {
        let _saving = lock(&self.inner.saving);
        let mut state = Map::new();
        state.insert("format".into(), STATE_FORMAT.into());
        state.insert(
            "settings".into(),
            serde_json::to_value(&*lock(&self.inner.settings)).unwrap_or_default(),
        );
        state.insert(
            "statuses".into(),
            serde_json::to_value(&*lock(&self.inner.statuses)).unwrap_or_default(),
        );
        let feeds = self
            .inner
            .hooks
            .histories()
            .unwrap_or_else(|| lock(&self.inner.feed_histories).clone());
        state.insert("feeds".into(), feeds);
        if self.deps().start_due_only {
            let reads: Map<String, Value> = lock(&self.inner.last_reads)
                .iter()
                .map(|(name, at)| (name.clone(), Value::from(*at)))
                .collect();
            state.insert("lastReads".into(), Value::Object(reads));
        }
        let _ = self.deps().storage.write(
            "state.json",
            &edunex_core::json::stringify(&Value::Object(state)),
        );
    }

    fn set_status(&self, source: SourceId, patch: StatusPatch) {
        let next = {
            let mut statuses = lock(&self.inner.statuses);
            let Some(current) = statuses.iter_mut().find(|s| s.source == source) else {
                return;
            };
            let mut next = current.clone();
            if let Some(state) = patch.state {
                next.state = state;
            }
            if let Some(updated_at) = patch.updated_at {
                next.updated_at = updated_at;
            }
            if let Some(detail) = patch.detail {
                next.detail = detail;
            }
            if let Some(pages) = patch.changed_pages {
                next.changed_pages = pages;
            }
            if let Some(asks) = patch.asks {
                next.asks = asks;
            }
            // What the service asks of the Student goes with the state that says it.
            if next.state != SourceState::ActionNeeded {
                next.asks = None;
            }
            if next == *current {
                return;
            }
            if next.state != current.state {
                let quiet = matches!(
                    next.state,
                    SourceState::Connecting | SourceState::Live | SourceState::SignedOut
                );
                self.inner.log.add(
                    if quiet {
                        LogLevel::Info
                    } else {
                        LogLevel::Warn
                    },
                    source_name(source),
                    &format!("{} → {}", state_name(current.state), state_name(next.state)),
                );
            }
            *current = next.clone();
            next
        };
        self.emit(Event::Status { status: next });
        self.save_state();
    }

    /// A feed finished. The source's status is the worst of its feeds' latest outcomes, except that an
    /// answer to a request sent after a feed got no answer at all ends that outcome.
    fn settle(&self, feed: &str, error: Option<EngineError>) {
        let Some(source) = source_of(feed) else {
            return;
        };
        if let Some(error) = &error
            && error.kind == ErrorKind::Unauthorized
        {
            if self.liveness_of(source) == Some(feed) {
                return self.expire(source);
            }
            // Any other refusal: ask the liveness check, which alone may end the session.
            let me = self.clone();
            std::thread::spawn(move || me.check_liveness(source));
            return;
        }
        let mut book = lock(&self.inner.book);
        let offline_unreachable = error
            .as_ref()
            .is_some_and(|e| e.kind == ErrorKind::Offline && e.unreachable);
        // A background feed that got no answer just tries again on its own.
        let quiet = offline_unreachable && book.background.contains(feed);
        book.set_outcome(feed, if quiet { None } else { error });
        if offline_unreachable && !quiet {
            book.tick += 1;
            let tick = book.tick;
            book.unreachable_at.insert(feed.to_string(), tick);
        } else {
            book.unreachable_at.remove(feed);
        }
        let reached = book.answered.get(&source).copied().unwrap_or(0);
        let ended: Vec<String> = book
            .unreachable_at
            .iter()
            .filter(|(name, at)| source_of(name) == Some(source) && **at <= reached)
            .map(|(name, _)| name.clone())
            .collect();
        for name in ended {
            book.set_outcome(&name, None);
            book.unreachable_at.remove(&name);
        }
        let state = lock(&self.inner.statuses)
            .iter()
            .find(|s| s.source == source)
            .map(|s| s.state);
        if matches!(
            state,
            Some(SourceState::Expired | SourceState::SignedOut) | None
        ) {
            return;
        }
        let mine: Vec<(&String, &Option<EngineError>)> = book
            .outcomes
            .iter()
            .filter(|(name, _)| source_of(name) == Some(source))
            .map(|(n, o)| (n, o))
            .collect();
        let is_change = |o: &EngineError| {
            matches!(
                o.kind,
                ErrorKind::VendorChanged | ErrorKind::Failed | ErrorKind::Rejected
            )
        };
        // A page whose screens say it changed, or the part of a page that changed alone, isn't the whole
        // source changing: the rest reads on.
        let said_on = |name: &str, o: &EngineError| {
            book.pages.get(name).copied().or_else(|| {
                (o.detail == Detail::PartChanged)
                    .then(|| book.parts.get(name).copied())
                    .flatten()
            })
        };
        let changed_pages: Vec<ChangedPage> = mine
            .iter()
            .filter_map(|(name, o)| {
                let o = o.as_ref()?;
                let datasets = said_on(name, o).filter(|_| is_change(o))?;
                Some(ChangedPage {
                    datasets: datasets.iter().map(|d| d.to_string()).collect(),
                    detail: o.message.clone(),
                })
            })
            .collect();
        let pages = Some((!changed_pages.is_empty()).then_some(changed_pages));
        let first = |test: &dyn Fn(&str, &EngineError) -> bool| {
            mine.iter()
                .find_map(|(name, o)| o.as_ref().filter(|o| test(name, o)).cloned())
        };
        let changed = first(&|name, o| is_change(o) && said_on(name, o).is_none());
        let offline = first(&|_, o| o.kind == ErrorKind::Offline);
        let needed = first(&|_, o| o.kind == ErrorKind::ActionNeeded);
        let patch = if let Some(needed) = needed {
            let asks = match needed.detail {
                Detail::ActionNeeded(asks) => asks,
                _ => SourceAsks::Other,
            };
            StatusPatch {
                state: Some(SourceState::ActionNeeded),
                detail: Some(Some(needed.message)),
                asks: Some(Some(asks)),
                changed_pages: pages,
                ..StatusPatch::default()
            }
        } else if let Some(changed) = changed {
            StatusPatch {
                state: Some(SourceState::Changed),
                detail: Some(Some(changed.message)),
                changed_pages: pages,
                ..StatusPatch::default()
            }
        } else if let Some(offline) = offline {
            StatusPatch {
                state: Some(SourceState::Offline),
                detail: Some(Some(offline.message)),
                changed_pages: pages,
                ..StatusPatch::default()
            }
        } else {
            StatusPatch {
                state: Some(SourceState::Live),
                detail: Some(None),
                updated_at: Some(Some(self.now() as f64)),
                changed_pages: pages,
                ..StatusPatch::default()
            }
        };
        let live = patch.state == Some(SourceState::Live);
        // Held across the status change, so two feeds settling at once land in order.
        self.set_status(source, patch);
        drop(book);
        if live && source == SourceId::Edunex {
            self.inner.hooks.edunex_checked(Some(self.now()));
        }
    }

    fn check_liveness(&self, source: SourceId) {
        if let Some(liveness) = self.liveness_of(source) {
            self.inner.scheduler.run_now(|name| name == liveness);
        }
    }

    /// Stops a source's feeds and makes anything still running from them land nowhere.
    fn end_session(&self, source: SourceId) {
        {
            let mut sessions = lock(&self.inner.sessions);
            *sessions.generations.entry(source).or_insert(0) += 1;
            sessions.sessions.remove(&source);
            sessions.contexts.remove(&source);
        }
        self.inner.hooks.session_ended(source);
        let names: Vec<String> = {
            let mut book = lock(&self.inner.book);
            let names: Vec<String> = book
                .outcomes
                .iter()
                .map(|(n, _)| n.clone())
                .filter(|n| source_of(n) == Some(source))
                .collect();
            book.outcomes.retain(|(n, _)| source_of(n) != Some(source));
            for name in &names {
                book.unreachable_at.remove(name);
            }
            names
        };
        // A new session reads everything afresh.
        lock(&self.inner.last_reads).retain(|(n, _)| !names.contains(n));
        for name in names {
            self.inner.scheduler.remove(&name);
        }
    }

    fn expire(&self, source: SourceId) {
        self.end_session(source);
        let _ = self.deps().vault.delete(&session_key(source));
        self.set_status(
            source,
            StatusPatch {
                state: Some(SourceState::Expired),
                detail: Some(None),
                changed_pages: Some(None),
                ..StatusPatch::default()
            },
        );
    }

    /// A feed: fetches, stores its result and reports how it went. A run whose session has ended stores and
    /// reports nothing.
    fn add_feed(&self, source: SourceId, feed: Feed) {
        if source_of(&feed.name) != Some(source) {
            return;
        }
        {
            let mut book = lock(&self.inner.book);
            book.set_outcome(&feed.name, None);
            book.unreachable_at.remove(&feed.name);
            if feed.background {
                book.background.insert(feed.name.clone());
            } else {
                book.background.remove(&feed.name);
            }
            match feed.shows {
                Some(shows) => book.pages.insert(feed.name.clone(), shows),
                None => book.pages.remove(&feed.name),
            };
            match feed.part {
                Some(part) => book.parts.insert(feed.name.clone(), part),
                None => book.parts.remove(&feed.name),
            };
            book.cadences.insert(feed.name.clone(), feed.every);
            match feed.refresh_after {
                Some(after) => book.refresh_after.insert(feed.name.clone(), after),
                None => book.refresh_after.remove(&feed.name),
            };
        }
        let me = self.clone();
        let spec_feed = feed.clone();
        let spec = FeedSpec::new(&feed.name, feed.every, feed.jitter, move || {
            let feed = &spec_feed;
            let session = me.generation(source);
            let current = || me.generation(source) == session;
            // Only a signed-in Student's pages are worth a report.
            let needs_session = me.source(source).is_some_and(|s| s.needs_session());
            let shows = feed.shows.or(feed.part);
            let read = if needs_session {
                me.inner.hooks.read_for(&feed.name, shows)
            } else {
                unnoted()
            };
            let outcome = (feed.run)(&current, read.clone());
            if needs_session {
                me.inner.hooks.read_done(
                    &feed.name,
                    shows,
                    &read,
                    outcome.as_ref().map(|_| ()),
                    current(),
                );
            }
            match outcome {
                Err(error) => {
                    if current() {
                        me.inner
                            .log
                            .add(level_of(&error), &feed.name, &error_line(&error));
                        me.settle(&feed.name, Some(error.clone()));
                    }
                    // So the scheduler backs this feed off.
                    Err(error)
                }
                Ok(()) => {
                    if current() {
                        me.inner.log.add(LogLevel::Info, &feed.name, "ok");
                        let now = me.now();
                        {
                            let mut reads = lock(&me.inner.last_reads);
                            match reads.iter_mut().find(|(n, _)| *n == feed.name) {
                                Some(slot) => slot.1 = now,
                                None => reads.push((feed.name.clone(), now)),
                            }
                        }
                        me.settle(&feed.name, None);
                        if me.deps().start_due_only {
                            me.save_state();
                        }
                    }
                    Ok(())
                }
            }
        })
        .priority(feed.priority);
        self.inner.scheduler.add(spec);
    }

    /// One line per website, shared by every source and kept across sessions (a 429 pause outlives a sign-in).
    fn pace(&self, site: &str) -> Line {
        lock(&self.inner.lines)
            .entry(site.to_string())
            .or_insert_with(|| Line::for_site(self.deps().clock.clone(), site))
            .clone()
    }

    /// A source's door to the network: any answer that isn't "unreachable" (a 5xx or 429) proves the
    /// source can be reached. One per source for the engine's life.
    fn transport_for(&self, source: SourceId) -> Arc<dyn Transport> {
        lock(&self.inner.transports)
            .entry(source)
            .or_insert_with(|| {
                Arc::new(Answering {
                    engine: Arc::downgrade(&self.inner),
                    source,
                })
            })
            .clone()
    }

    fn context_for(&self, source: SourceId, read: Arc<dyn FeedRead>) -> Arc<dyn SourceContext> {
        Arc::new(EngineContext {
            engine: self.clone(),
            source,
            session: self.generation(source),
            read,
        })
    }

    fn start_source(&self, source: &Arc<dyn Source>, session: Value, resumed: bool) {
        let context = self.context_for(source.id(), unnoted());
        {
            let mut sessions = lock(&self.inner.sessions);
            sessions.sessions.insert(source.id(), session.clone());
            sessions.contexts.insert(source.id(), context.clone());
        }
        if let Err(error) = source.start(context, &session, resumed) {
            self.inner.log.add(
                LogLevel::Error,
                source_name(source.id()),
                &error_line(&error),
            );
        }
    }

    fn read_session(source: &Arc<dyn Source>, saved: Option<String>) -> Option<Value> {
        if !source.needs_session() {
            return None;
        }
        let parsed: Value = serde_json::from_str(&saved?).ok()?;
        source.session_ok(&parsed).then_some(parsed)
    }

    /// Whether a manual refresh reads this feed: not a background one, nor one read well within its
    /// refresh_after (quick_refresh).
    fn refreshes(&self, name: &str) -> bool {
        let after = {
            let book = lock(&self.inner.book);
            if book.background.contains(name) {
                return false;
            }
            if self.deps().quick_refresh {
                book.refresh_after.get(name).copied()
            } else {
                None
            }
        };
        let at = lock(&self.inner.last_reads)
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, at)| *at);
        match (after, at) {
            (Some(after), Some(at)) => self.now() - at >= after,
            _ => true,
        }
    }

    /// How long a feed may still wait: 0 when it's due (never read, or its cadence has come round), or it's
    /// a sign-in check.
    fn fresh_for(&self, name: &str) -> Millis {
        if self
            .deps()
            .sources
            .iter()
            .any(|s| s.liveness() == Some(name))
        {
            return 0;
        }
        let at = lock(&self.inner.last_reads)
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, at)| *at);
        let every = lock(&self.inner.book).cadences.get(name).copied();
        match (at, every) {
            (Some(at), Some(every)) => (at + every - self.now()).max(0),
            _ => 0,
        }
    }

    /// Loads saved data and sessions. No network.
    pub fn load(&self) {
        let _ = self.inner.store.load();
        for (source, name) in [
            (SourceId::Edunex, "edunex.account"),
            (SourceId::Six, "six.student"),
        ] {
            if let Some(nim) = self
                .inner
                .store
                .get_value(name)
                .and_then(|v| v.get("nim").and_then(Value::as_str).map(String::from))
            {
                lock(&self.inner.students).insert(source, nim);
            }
        }
        // A notice saved before this version was installed.
        if let Some(notice) = self.inner.store.get_value("app.update")
            && !notice
                .get("version")
                .and_then(Value::as_str)
                .is_some_and(|v| is_newer_release(v, &self.deps().version))
        {
            let _ = self.inner.store.remove("app.update");
        }
        let saved: Value = self
            .deps()
            .storage
            .read("state.json")
            .ok()
            .flatten()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null);
        if saved.get("format").and_then(Value::as_f64) == Some(STATE_FORMAT as f64) {
            *lock(&self.inner.settings) = settings::load(&saved["settings"]);
            if let Some(statuses) = saved.get("statuses").and_then(Value::as_array) {
                let mut current = lock(&self.inner.statuses);
                for status in statuses {
                    if let Ok(status) = serde_json::from_value::<SourceStatus>(status.clone())
                        && let Some(slot) = current.iter_mut().find(|s| s.source == status.source)
                    {
                        *slot = status;
                    }
                }
            }
            if let Some(feeds) = saved.get("feeds").filter(|f| f.is_object()) {
                *lock(&self.inner.feed_histories) = feeds.clone();
            }
            if self.deps().start_due_only
                && let Some(reads) = saved.get("lastReads").and_then(Value::as_object)
            {
                let now = self.now();
                // A read "later" than now (the phone's clock was set back) counts as due.
                let kept: Vec<(String, Millis)> = reads
                    .iter()
                    .filter(|(name, _)| name.len() <= 60)
                    .filter_map(|(name, at)| Some((name.clone(), at.as_f64()? as Millis)))
                    .filter(|(_, at)| *at <= now)
                    .collect();
                if kept.len() == reads.len() {
                    *lock(&self.inner.last_reads) = kept;
                }
            }
        }
        for source in self.deps().sources.clone() {
            let id = source.id();
            if !source.needs_session() {
                self.start_source(&source, Value::Null, true);
                if let Some(status) = lock(&self.inner.statuses)
                    .iter_mut()
                    .find(|s| s.source == id)
                    && status.state == SourceState::SignedOut
                {
                    status.state = SourceState::Connecting;
                }
                continue;
            }
            let saved = self.deps().vault.get(&session_key(id)).ok().flatten();
            match Self::read_session(&source, saved) {
                Some(session) => {
                    self.start_source(&source, session, true);
                    // A saved session counts as signed in at once; the feeds check it in the background.
                    if let Some(status) = lock(&self.inner.statuses)
                        .iter_mut()
                        .find(|s| s.source == id)
                    {
                        status.state = SourceState::Connecting;
                        status.detail = None;
                    }
                }
                None => {
                    if let Some(status) = lock(&self.inner.statuses)
                        .iter_mut()
                        .find(|s| s.source == id)
                        && status.state != SourceState::Expired
                    {
                        status.state = SourceState::SignedOut;
                        status.detail = None;
                    }
                }
            }
        }
        let feeds = lock(&self.inner.feed_histories).clone();
        self.inner.hooks.loaded(&feeds);
    }

    /// Starts the feeds (on the clock), the update check, and saves the datasets again under this build's
    /// stamp.
    pub fn start(&self) {
        if self.deps().start_due_only {
            let me = self.clone();
            self.inner
                .scheduler
                .start(move |spec| me.fresh_for(&spec.name));
        } else {
            self.inner.scheduler.start(|_| 0);
        }
        self.inner.hooks.start();
        if let Some(updates) = &self.inner.updates {
            updates.start();
        }
        let _ = self.inner.store.restamp();
    }

    pub fn stop(&self) {
        self.inner.scheduler.stop();
        self.inner.hooks.stop();
        if let Some(updates) = &self.inner.updates {
            updates.stop();
        }
    }

    /// The session a source is signed in with now, or None.
    pub fn session(&self, source: SourceId) -> Option<Value> {
        lock(&self.inner.sessions).sessions.get(&source).cloned()
    }

    pub fn settings(&self) -> Settings {
        lock(&self.inner.settings).clone()
    }

    pub fn statuses(&self) -> Vec<SourceStatus> {
        lock(&self.inner.statuses).clone()
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            version: self.deps().version.clone(),
            datasets: self.inner.store.snapshot(),
            statuses: self.statuses(),
            settings: self.settings(),
            relay: Some(self.inner.relay.is_some()),
        }
    }

    /// Starts a session from what the source's sign-in captured (Edunex: { token }, SIX: { cookie }). Done
    /// once its first full read is. `accepted` is called earlier, as soon as the source has answered whose
    /// session this is and it holds.
    pub fn sign_in(
        &self,
        id: SourceId,
        raw: &Value,
        accepted: Option<&dyn Fn()>,
    ) -> Result<(), EngineError> {
        let name = source_name(id);
        let source = self
            .source(id)
            .filter(|s| s.needs_session())
            .ok_or_else(|| {
                EngineError::new(ErrorKind::Rejected, format!("{name} has no sign-in"))
            })?;
        if !source.session_ok(raw) {
            return Err(EngineError::new(
                ErrorKind::Rejected,
                format!("That isn't a {name} session"),
            ));
        }
        self.inner.log.add(LogLevel::Info, name, "signing in");
        self.end_session(id);
        let mut saved = raw.as_object().cloned().unwrap_or_default();
        saved.insert("savedAt".into(), Value::from(self.now()));
        let _ = self.deps().vault.set(
            &session_key(id),
            &edunex_core::json::stringify(&Value::Object(saved)),
        );
        self.set_status(
            id,
            StatusPatch {
                state: Some(SourceState::Connecting),
                detail: Some(None),
                changed_pages: Some(None),
                ..StatusPatch::default()
            },
        );
        self.start_source(&source, raw.clone(), false);
        let mine = self.generation(id);
        // Whose session this is comes first: a different Student's data must be gone before anything new lands.
        self.check_liveness(id);
        let state = self
            .statuses()
            .into_iter()
            .find(|s| s.source == id)
            .map(|s| s.state);
        if self.generation(id) == mine
            && !matches!(
                state,
                Some(SourceState::Expired | SourceState::SignedOut) | None
            )
            && let Some(accepted) = accepted
        {
            accepted();
        }
        let liveness = source.liveness();
        self.inner
            .scheduler
            .run_now(|feed| source_of(feed) == Some(id) && Some(feed) != liveness);
        Ok(())
    }

    /// Without a source: sign out of everything (every dataset, every session, what the Student entered).
    pub fn sign_out(&self, only: Option<SourceId>) {
        // What the app did for this Student is theirs alone: the next one's reports start without it.
        self.inner.log.clear();
        for source in self.deps().sources.clone() {
            let id = source.id();
            if !source.needs_session() || only.is_some_and(|only| only != id) {
                continue;
            }
            self.end_session(id);
            self.inner.hooks.forget_reads(id);
            lock(&self.inner.students).remove(&id);
            let _ = self.deps().vault.delete(&session_key(id));
            let _ = self.inner.store.remove(&format!("{}.", source_name(id)));
            self.set_status(
                id,
                StatusPatch {
                    state: Some(SourceState::SignedOut),
                    updated_at: Some(None),
                    detail: Some(None),
                    changed_pages: Some(None),
                    ..StatusPatch::default()
                },
            );
            // Nothing reads Edunex any more: no warning that it hasn't.
            if id == SourceId::Edunex {
                self.inner.hooks.edunex_checked(None);
            }
        }
        // Signing out of everything also forgets what the Student entered, and the next Student on this
        // computer gets their own first-run scan and guide.
        if only.is_none() {
            let _ = self.inner.store.remove("local.");
            self.inner.hooks.signed_out_of_everything();
            let reset = {
                let mut settings = lock(&self.inner.settings);
                let personal = settings.first_scan_done
                    || settings.guide_done != Some(false)
                    || !settings.attendance_targets.is_empty()
                    || settings.budget_explained == Some(true)
                    || settings::report_sending(&settings)
                        != edunex_core::models::ReportSending::Ask
                    || settings.report_asked == Some(true);
                if personal {
                    settings.first_scan_done = false;
                    settings.guide_done = Some(false);
                    settings.attendance_targets.clear();
                    settings.budget_explained = Some(false);
                    settings.report_sending = Some(edunex_core::models::ReportSending::Ask);
                    settings.report_asked = Some(false);
                }
                personal.then(|| settings.clone())
            };
            if let Some(settings) = reset {
                self.save_state();
                self.emit(Event::Settings { settings });
            }
        }
    }

    /// Keeps something the Student entered (course weights, a study plan) on this computer: a "local.*"
    /// dataset.
    pub fn set_local(&self, name: &str, value: Value) -> Result<(), EngineError> {
        if !name.starts_with("local.") || !datasets::NAMES.contains(&name) {
            return Err(EngineError::new(
                ErrorKind::Rejected,
                format!("{name} isn't kept on this computer"),
            ));
        }
        // Colors and highlights arriving with nobody signed in belong to nobody.
        if (name == "local.courseColors" || name == "local.highlights")
            && self.inner.store.get_value("edunex.account").is_none()
            && self.inner.store.get_value("six.student").is_none()
        {
            return Err(EngineError::new(
                ErrorKind::Rejected,
                format!("{name} is kept only while someone is signed in"),
            ));
        }
        if !matches!(datasets::check(name, &value), Some(Ok(()))) {
            return Err(EngineError::new(
                ErrorKind::Rejected,
                format!("That isn't a valid {name}"),
            ));
        }
        self.inner
            .store
            .set_value(name, value, self.now() as f64)
            .map(|_| ())
            .map_err(|e| EngineError::new(ErrorKind::Failed, e.to_string()))
    }

    /// Reads again now ("Perbarui sekarang"): every feed but the background ones.
    pub fn refresh(&self, source: Option<SourceId>) {
        self.inner.scheduler.run_now(|name| {
            source.is_none_or(|s| source_of(name) == Some(s)) && self.refreshes(name)
        });
    }

    /// The Student is back from SIX or Edunex, where they may have done their attendance: reads what shows
    /// it again now. At most once a minute per source.
    pub fn recheck_attendance(&self, source: SourceId) {
        let now = self.now();
        {
            let mut book = lock(&self.inner.book);
            if book
                .rechecked
                .get(&source)
                .is_some_and(|at| now - at < RECHECK_GAP)
            {
                return;
            }
            book.rechecked.insert(source, now);
        }
        self.inner.log.add(
            LogLevel::Info,
            source_name(source),
            "back from it: attendance read again",
        );
        let feeds: &[&str] = match source {
            SourceId::Six => &["six.checkIn", "six.status"],
            SourceId::Edunex => &["edunex.presence", "edunex.tasks"],
            SourceId::Itb => &[],
        };
        self.inner.scheduler.run_now(|name| feeds.contains(&name));
    }

    /// Reads what's due now (a phone's sync with the app closed).
    pub fn refresh_due(&self) {
        self.inner
            .scheduler
            .run_now(|name| self.fresh_for(name) == 0);
    }

    /// Runs a write the Student asked for with the source's current session.
    pub fn act(&self, id: SourceId, name: &str, input: &Value) -> Result<Value, EngineError> {
        let label = format!("{}.{name}", source_name(id));
        let unknown = || EngineError::new(ErrorKind::Rejected, format!("Unknown action {label}"));
        let source = self.source(id).ok_or_else(unknown)?;
        let session = self.session(id);
        if source.needs_session() && session.is_none() {
            return Err(EngineError::new(
                ErrorKind::Unauthorized,
                format!("Sign in to {} first", source_name(id)),
            ));
        }
        let context = self.context_for(id, unnoted());
        let outcome = source
            .action(name, context, &session.unwrap_or(Value::Null), input)
            .ok_or_else(unknown)?;
        match outcome {
            Ok(done) => {
                self.inner.log.add(LogLevel::Info, &label, "ok");
                Ok(done)
            }
            Err(error) => {
                self.inner
                    .log
                    .add(level_of(&error), &label, &error_line(&error));
                // A refusal asks the liveness check; no answer at all asks every signed-in source.
                if error.kind == ErrorKind::Unauthorized {
                    let me = self.clone();
                    std::thread::spawn(move || me.check_liveness(id));
                } else if error.kind == ErrorKind::Offline && error.unreachable {
                    let signed_in: Vec<SourceId> = lock(&self.inner.sessions)
                        .sessions
                        .keys()
                        .copied()
                        .collect();
                    for source in signed_in {
                        let me = self.clone();
                        std::thread::spawn(move || me.check_liveness(source));
                    }
                }
                Err(error)
            }
        }
    }

    /// `Settings.parse({ ...settings, ...patch })`, saved and told to the window.
    pub fn update_settings(&self, patch: &Map<String, Value>) -> Result<Settings, EngineError> {
        let next = {
            let mut settings = lock(&self.inner.settings);
            let next = settings::apply(&settings, patch)
                .map_err(|why| EngineError::new(ErrorKind::Rejected, why))?;
            *settings = next.clone();
            next
        };
        self.save_state();
        self.emit(Event::Settings {
            settings: next.clone(),
        });
        Ok(next)
    }

    /// Asks GitHub for a newer release now; "off" where the app never asks.
    pub fn check_for_updates(&self) -> UpdateCheckResult {
        match &self.inner.updates {
            Some(updates) => updates.check_now(),
            None => UpdateCheckResult::Off,
        }
    }
}

/// An [`Engine`] that may have stopped existing ([`Engine::downgrade`]).
#[derive(Clone, Default)]
pub struct WeakEngine(std::sync::Weak<Inner>);

impl WeakEngine {
    pub fn upgrade(&self) -> Option<Engine> {
        self.0.upgrade().map(|inner| Engine { inner })
    }
}

/// The source's door to the network (`transportFor`).
struct Answering {
    engine: std::sync::Weak<Inner>,
    source: SourceId,
}

impl Transport for Answering {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let Some(inner) = self.engine.upgrade() else {
            return Err(NetworkError::new(
                crate::http::transport::FailReason::Failed,
                "the engine stopped",
            ));
        };
        let sent = {
            let mut book = lock(&inner.book);
            book.tick += 1;
            book.tick
        };
        let response = inner.deps.transport.request(request)?;
        if response.status < 500 && response.status != 429 {
            let mut book = lock(&inner.book);
            let answered = book.answered.entry(self.source).or_insert(0);
            *answered = (*answered).max(sent);
        }
        Ok(response)
    }
}

/// What a source reaches during one session (`contextFor`). Writes from an ended session are dropped.
struct EngineContext {
    engine: Engine,
    source: SourceId,
    session: u64,
    read: Arc<dyn FeedRead>,
}

impl EngineContext {
    fn current(&self) -> bool {
        self.engine.generation(self.source) == self.session
    }
}

impl SourceContext for EngineContext {
    fn transport(&self) -> Arc<dyn Transport> {
        self.engine.transport_for(self.source)
    }

    fn clock(&self) -> Arc<dyn Clock> {
        self.engine.deps().clock.clone()
    }

    fn user_agent(&self) -> String {
        self.engine.inner.user_agent.clone()
    }

    fn get_value(&self, name: &str) -> Option<Value> {
        self.engine.inner.store.get_value(name)
    }

    fn read_value(&self, name: &str, read: &mut dyn FnMut(Option<&Value>)) {
        self.engine.inner.store.read_value(name, read);
    }

    fn set_value(
        &self,
        name: &str,
        value: Value,
        skipped: &[SkippedRow],
    ) -> Result<bool, EngineError> {
        if !self.current() {
            return Ok(false);
        }
        let store = &self.engine.inner.store;
        let now = self.engine.now() as f64;
        let failed =
            |e: std::io::Error| EngineError::new(ErrorKind::Failed, format!("{name}: {e}"));
        let changed = store.set_value(name, value, now).map_err(failed)?;
        self.read.stored(name, skipped);
        if !skipped.is_empty() {
            let rows = if skipped.len() == 1 {
                "1 row left out".to_string()
            } else {
                format!("{} rows left out", skipped.len())
            };
            self.engine.inner.log.add(LogLevel::Warn, name, &rows);
        }
        if !changed {
            self.engine.inner.hooks.touched(name);
        }
        // What a read left out, in "<source>.skipped" (only SIX keeps one); a read that left nothing out
        // clears its entry.
        if self.source == SourceId::Six {
            let notes = "six.skipped";
            let mut others = store
                .get_value(notes)
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default();
            let earlier = others.shift_remove(name).is_some();
            if earlier || !skipped.is_empty() {
                if !skipped.is_empty() {
                    others.insert(
                        name.to_string(),
                        serde_json::to_value(skipped).unwrap_or_default(),
                    );
                }
                store
                    .set_value(notes, Value::Object(others), now)
                    .map_err(failed)?;
            }
        }
        Ok(changed)
    }

    fn remove(&self, prefix: &str) -> Result<(), EngineError> {
        if self.current() {
            self.engine
                .inner
                .store
                .remove(prefix)
                .map_err(|e| EngineError::new(ErrorKind::Failed, e.to_string()))?;
        }
        Ok(())
    }

    fn feed(&self, feed: Feed) {
        if self.current() {
            self.engine.add_feed(self.source, feed);
        }
    }

    fn run_now(&self, matches: Box<dyn Fn(&str) -> bool + Send + Sync>) {
        // Started before the caller goes on, as TS's promise is; not waited for.
        let source = self.source;
        self.engine
            .inner
            .scheduler
            .run_soon(|name| source_of(name) == Some(source) && matches(name));
    }

    fn run_now_and_wait(&self, matches: Box<dyn Fn(&str) -> bool + Send + Sync>) {
        // Awaited, as TS's `await context.runNow(…)`: the caller reads what those feeds stored.
        let source = self.source;
        self.engine
            .inner
            .scheduler
            .run_now(|name| source_of(name) == Some(source) && matches(name));
    }

    fn pace(&self, site: &str) -> Line {
        self.engine.pace(site)
    }

    fn for_read(&self, read: Arc<dyn FeedRead>) -> Arc<dyn SourceContext> {
        Arc::new(EngineContext {
            engine: self.engine.clone(),
            source: self.source,
            session: self.session,
            read,
        })
    }
}
