//! The engine's alerts, the Student's phone and the problem report, wired as `engine.ts` wires them, through
//! [`EngineHooks`]: the [`AlertCenter`] hears every dataset, the [`PhoneChannel`] gets what it delivers and
//! plans, [`KeptPages`] notes each signed-in read, and the [`Outbox`] hears what's kept and forgotten.
//!
//! The pieces are sans-IO state machines; this is their IO. Everything they do runs in order on one thread
//! of its own ("alerts"), fed by a queue: the engine calls its hooks from feed threads, the store calls them
//! again while a piece is storing ("app.alerts", "app.reports"), and the timers call in from the clock. A
//! queue keeps that from re-entering a piece, keeps the feeds from waiting on ntfy or the relay, and keeps
//! the order TS's single thread gives. The timers: one at [`AlertCenter::next_wake`], one at
//! [`Outbox::next_wake`], each kept current after every step.
//!
//! The notes of one read go to [`KeptPages`] on the feed's own thread (they're its run's), and what that
//! keeps or forgets reaches the outbox through the queue.

use super::{Engine, EngineHooks, Event, WeakEngine};
use crate::alerts::center::{AlertCenter, AlertNotice, Effects, Now};
use crate::alerts::phone::{
    Ntfy, PhoneChannel, PhoneDeps, PhoneLink, PhoneNow, PhoneVault, TransportNtfy,
};
use crate::alerts::{DETECTORS, Detector, LocalZone, SIX_CLASS_START};
use crate::errors::EngineError;
use crate::report::build::{ReportInput, build_report};
use crate::report::kept::{FeedHistory, FeedNotes, Kept, KeptEvent, KeptPages};
use crate::report::outbox::{Outbox, OutboxDeps};
use crate::report::relay::{Relay, relay_base};
use crate::sources::source::FeedRead;
use crate::sync::timers::TimerId;
use edunex_core::Wording;
use edunex_core::models::{
    Course, LogLevel, ProblemReport, ReportAbout, ReportSending, ReportsState, Settings, SourceId,
    SourceState,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, Weak};

/// Shows an alert to the Student as an OS notification. Its text is catalog keys, in no language yet.
pub type Notify = Arc<dyn Fn(&AlertNotice) + Send + Sync>;

/// What the app gives the wiring.
pub struct WiringDeps {
    /// This computer's clock, for times in alert text.
    pub zone: LocalZone,
    pub wording: Wording,
    /// A reminder at the start of every class SIX counts (the phone app; off on the desktop).
    pub check_in_reminders: bool,
    /// The OS notification for each notice.
    pub notify: Notify,
    /// Alerts on the Student's phone through ntfy, by the engine's transport. Off: no phone can be linked.
    pub phone: bool,
    /// The computer's system, as a report that sends itself names it ("Linux 6.8 (x86_64)").
    pub os: Arc<dyn Fn() -> String + Send + Sync>,
}

impl WiringDeps {
    /// The desktop's: Bahasa or English words for the desktop, no class-start reminders, no phone, nothing
    /// shown (the caller sets `notify`).
    pub fn new(zone: LocalZone) -> Self {
        Self {
            zone,
            wording: Wording::Desktop,
            check_in_reminders: false,
            notify: Arc::new(|_| {}),
            phone: false,
            os: Arc::new(String::new),
        }
    }
}

/// One step for the alerts' thread, in the order things happened.
enum Work {
    Loaded,
    Start,
    Stop,
    Dataset(String, Value),
    Removed(String),
    Touched(String),
    Status(SourceId, SourceState),
    Settings(Settings),
    Kept(Vec<KeptEvent>),
    EdunexChecked(Option<f64>),
    SignedOutOfEverything,
    AlertsDue,
    OutboxDue,
    PhoneRound,
    MarkRead,
}

#[derive(Default)]
struct Queue {
    work: VecDeque<Work>,
    /// A step taken off the queue and not done yet.
    busy: bool,
    closed: bool,
}

/// The pieces, touched only by the alerts' thread (and briefly by the app's questions about them).
struct Parts {
    center: AlertCenter,
    phone: PhoneChannel,
    outbox: Outbox,
    statuses: HashMap<SourceId, SourceState>,
    /// What the Student said about reports that send themselves, as last heard.
    sending: (ReportSending, Option<bool>),
    center_timer: Option<(f64, TimerId)>,
    outbox_timer: Option<(f64, TimerId)>,
    round_queued: bool,
}

pub struct Wiring {
    deps: WiringDeps,
    me: Weak<Wiring>,
    engine: OnceLock<WeakEngine>,
    parts: OnceLock<Mutex<Parts>>,
    kept: Arc<KeptPages>,
    /// Each run's notes as handed out, by the address of what the run was given.
    notes: Mutex<HashMap<usize, Arc<FeedNotes>>>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn address(read: &Arc<dyn FeedRead>) -> usize {
    Arc::as_ptr(read) as *const () as usize
}

fn core_lang(settings: &Settings) -> edunex_core::Lang {
    match settings.lang {
        edunex_core::models::Lang::Id => edunex_core::Lang::Id,
        edunex_core::models::Lang::En => edunex_core::Lang::En,
    }
}

fn sending_of(settings: &Settings) -> (ReportSending, Option<bool>) {
    (
        settings.report_sending.unwrap_or(ReportSending::Ask),
        settings.report_asked,
    )
}

/// The engine as the outbox needs it.
struct OutboxSide {
    engine: WeakEngine,
    kept: Arc<KeptPages>,
    os: Arc<dyn Fn() -> String + Send + Sync>,
}

impl OutboxDeps for OutboxSide {
    fn now(&self) -> f64 {
        self.engine.upgrade().map_or(0.0, |e| e.now() as f64)
    }
    fn settings(&self) -> Settings {
        self.engine
            .upgrade()
            .map(|e| e.settings())
            .unwrap_or_else(super::settings::defaults)
    }
    fn os(&self) -> String {
        (self.os)()
    }
    fn kept_for(&self, feed: &str) -> Option<Kept> {
        self.kept.get(feed)
    }
    fn build(&self, feed: &str) -> ProblemReport {
        let chosen: Vec<_> = self
            .kept
            .list(None)
            .into_iter()
            .filter(|k| k.feed == feed)
            .collect();
        // Only asked from the alerts' thread, while the engine is there.
        let engine = self.engine.upgrade().expect("the engine");
        let about = ReportAbout {
            source: None,
            datasets: None,
        };
        report_of(&engine, &about, &chosen)
    }
    fn get(&self) -> Option<ReportsState> {
        let value = self.engine.upgrade()?.store().get_value("app.reports")?;
        serde_json::from_value(value).ok()
    }
    fn set(&self, state: ReportsState) {
        if let Some(engine) = self.engine.upgrade() {
            let now = engine.now() as f64;
            let _ = engine.store().set_value(
                "app.reports",
                serde_json::to_value(state).unwrap_or_default(),
                now,
            );
        }
    }
    fn online(&self) -> bool {
        // Nothing goes while every source the Student is signed in to gets no answer.
        self.engine.upgrade().is_some_and(|e| {
            e.statuses().iter().any(|s| {
                s.source != SourceId::Itb
                    && matches!(
                        s.state,
                        SourceState::Connecting
                            | SourceState::Live
                            | SourceState::Changed
                            | SourceState::ActionNeeded
                    )
            })
        })
    }
    fn log(&self, level: LogLevel, message: &str) {
        if let Some(engine) = self.engine.upgrade() {
            engine.log().add(level, "reports", message);
        }
    }
}

/// The phone's topic, in the engine's vault.
struct VaultSide(Arc<dyn crate::store::Vault>);

impl PhoneVault for VaultSide {
    fn get(&self, key: &str) -> Option<String> {
        self.0.get(key).ok().flatten()
    }
    fn set(&self, key: &str, value: &str) {
        let _ = self.0.set(key, value);
    }
    fn delete(&self, key: &str) {
        let _ = self.0.delete(key);
    }
}

/// Random bytes from the standard library's per-process hash keys: a phone topic needs no more.
fn random_bytes(out: &mut [u8]) {
    use std::hash::{BuildHasher, Hasher};
    for (i, chunk) in out.chunks_mut(8).enumerate() {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_usize(i);
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        let bytes = hasher.finish().to_le_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
}

/// "Laporkan masalah": the report about `about` from what's `kept`, scrubbed.
fn report_of(
    engine: &Engine,
    about: &ReportAbout,
    kept: &[Kept],
) -> ProblemReport {
    let statuses = engine.statuses();
    let log = engine.log().entries();
    let deps = engine.deps();
    build_report(&ReportInput {
        kept,
        about,
        data: engine.store(),
        statuses: &statuses,
        log: &log,
        version: &deps.version,
        now: engine.now() as f64,
        seed: ((deps.random)() * 4_294_967_296.0).floor(),
    })
}

impl Wiring {
    /// The wiring for an engine that's about to be made: hand it to [`super::EngineDeps::hooks`], then
    /// [`Wiring::attach`] it to the engine. [`Wiring::engine`] does both.
    pub fn new(deps: WiringDeps) -> Arc<Self> {
        let queue: Arc<(Mutex<Queue>, Condvar)> = Arc::default();
        let wiring = Arc::new_cyclic(|me| Wiring {
            deps,
            me: me.clone(),
            engine: OnceLock::new(),
            parts: OnceLock::new(),
            kept: Arc::new(KeptPages::new()),
            notes: Mutex::default(),
            queue: queue.clone(),
        });
        let me = Arc::downgrade(&wiring);
        std::thread::Builder::new()
            .name("alerts".into())
            .spawn(move || Self::work(&queue, &me))
            .expect("a thread");
        wiring
    }

    /// An engine with the wiring in it.
    pub fn engine(mut engine_deps: super::EngineDeps, deps: WiringDeps) -> (Engine, Arc<Wiring>) {
        let wiring = Self::new(deps);
        engine_deps.hooks = Some(wiring.clone());
        let engine = Engine::new(engine_deps);
        wiring.attach(&engine);
        (engine, wiring)
    }

    /// Builds the pieces on the engine's disk, keyring and network. Before [`Engine::load`].
    pub fn attach(&self, engine: &Engine) {
        let weak = engine.downgrade();
        if self.engine.set(weak.clone()).is_err() {
            return;
        }
        let deps = engine.deps();
        let mut detectors: Vec<&'static Detector> = DETECTORS.iter().collect();
        if self.deps.check_in_reminders {
            detectors.push(&SIX_CLASS_START);
        }
        let center = AlertCenter::new(detectors, deps.storage.clone(), self.deps.zone.clone());
        let log_to = weak.clone();
        let phone = PhoneChannel::new(PhoneDeps {
            ntfy: self
                .deps
                .phone
                .then(|| Arc::new(TransportNtfy::new(deps.transport.clone())) as Arc<dyn Ntfy>),
            vault: Arc::new(VaultSide(deps.vault.clone())),
            new_topic: Arc::new(|| crate::alerts::phone::new_topic(&mut random_bytes)),
            zone: self.deps.zone.clone(),
            wording: self.deps.wording,
            log: Arc::new(move |level, message| {
                if let Some(engine) = log_to.upgrade() {
                    engine.log().add(level, "phone", message);
                }
            }),
        });
        let relay = relay_base(&deps.relay).map(|base| Relay {
            base,
            transport: deps.transport.clone(),
            user_agent: engine.user_agent(),
        });
        let outbox = Outbox::new(
            Arc::new(OutboxSide {
                engine: weak,
                kept: self.kept.clone(),
                os: self.deps.os.clone(),
            }),
            deps.storage.clone(),
            relay,
        );
        let settings = engine.settings();
        let _ = self.parts.set(Mutex::new(Parts {
            center,
            phone,
            outbox,
            statuses: engine
                .statuses()
                .into_iter()
                .map(|s| (s.source, s.state))
                .collect(),
            sending: sending_of(&settings),
            center_timer: None,
            outbox_timer: None,
            round_queued: false,
        }));
    }

    /// What's kept for a report (`KeptPages`), for "Laporkan masalah".
    pub fn kept(&self) -> &Arc<KeptPages> {
        &self.kept
    }

    /// "Laporkan masalah": what the app couldn't read about `about`, scrubbed of everything personal.
    pub fn report(&self, about: &ReportAbout) -> Option<ProblemReport> {
        let engine = self.engine.get()?.upgrade()?;
        let kept = self.kept.list(None);
        Some(report_of(&engine, about, &kept))
    }

    /// The Student opened the alert history.
    pub fn mark_alerts_read(&self) {
        self.push(Work::MarkRead);
    }

    /// The phone, as Settings shows it.
    pub fn phone_link(&self) -> Option<PhoneLink> {
        Some(lock(self.parts.get()?).phone.link())
    }

    /// Waits until everything asked of the alerts' thread so far is done (tests, and quitting).
    pub fn idle(&self) {
        let (queue, changed) = &*self.queue;
        let mut queue = lock(queue);
        while !queue.work.is_empty() || queue.busy {
            queue = changed.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn push(&self, work: Work) {
        let (queue, changed) = &*self.queue;
        lock(queue).work.push_back(work);
        changed.notify_all();
    }

    fn work(queue: &Arc<(Mutex<Queue>, Condvar)>, me: &Weak<Wiring>) {
        let (list, changed) = &**queue;
        loop {
            let mut guard = lock(list);
            while guard.work.is_empty() && !guard.closed {
                guard = changed.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
            if guard.closed {
                return;
            }
            let Some(wiring) = me.upgrade() else { return };
            let Some(work) = guard.work.pop_front() else {
                continue;
            };
            guard.busy = true;
            drop(guard);
            if let Some(parts) = wiring.parts.get() {
                wiring.step(&mut lock(parts), work);
            }
            lock(list).busy = false;
            changed.notify_all();
        }
    }

    fn step(&self, parts: &mut Parts, work: Work) {
        let Some(engine) = self.engine.get().and_then(WeakEngine::upgrade) else {
            return;
        };
        let settings = engine.settings();
        let now = engine.now() as f64;
        let store = engine.store();
        let at = Now {
            data: store,
            settings: &settings,
            now,
        };
        let mut effects = Effects::default();
        match work {
            Work::Loaded => {
                parts.center.load(store);
                parts.phone.load();
                parts.outbox.load();
                parts.statuses = engine
                    .statuses()
                    .into_iter()
                    .map(|s| (s.source, s.state))
                    .collect();
                parts.sending = sending_of(&settings);
            }
            Work::Start => effects = parts.center.start(&at),
            Work::Stop => {
                parts.center.stop();
                parts.outbox.stop();
            }
            Work::Dataset(name, value) => effects = parts.center.observe(&name, &value, &at),
            Work::Removed(name) => parts.center.observe_removed(&name),
            Work::Touched(name) => parts.center.touched(&name),
            Work::Status(source, state) => {
                let before = parts.statuses.insert(source, state);
                // Answering again: a report that waited for a connection goes now.
                if state == SourceState::Live && before != Some(SourceState::Live) {
                    parts.outbox.wake();
                }
            }
            Work::Settings(next) => {
                let sending = sending_of(&next);
                if sending != parts.sending {
                    parts.sending = sending;
                    parts.outbox.chose(sending.0);
                }
            }
            Work::Kept(events) => {
                for event in events {
                    match event {
                        KeptEvent::Kept(kept) => parts.outbox.on_kept(&kept),
                        KeptEvent::Forgotten(kept, read_well) => {
                            parts.outbox.on_forgotten(&kept, read_well)
                        }
                    }
                }
            }
            Work::EdunexChecked(at) => parts.phone.checked(at),
            Work::SignedOutOfEverything => {
                effects = parts.center.reset();
                parts.outbox.reset();
            }
            Work::AlertsDue => {
                parts.center_timer = None;
                effects = parts.center.tick(&at);
            }
            Work::OutboxDue => {
                parts.outbox_timer = None;
                parts.outbox.tick();
            }
            Work::PhoneRound => {
                parts.round_queued = false;
                let courses = self.courses(&engine);
                parts.phone.run(&PhoneNow {
                    now,
                    lang: core_lang(&settings),
                    quiet: settings.phone_quiet_hours.as_ref(),
                    courses: &courses,
                });
            }
            Work::MarkRead => effects = parts.center.mark_read(&at),
        }
        self.apply(&engine, parts, effects, &settings, now);
        self.keep_timers(&engine, parts);
        if parts.phone.round_due() && !parts.round_queued {
            parts.round_queued = true;
            self.push(Work::PhoneRound);
        }
    }

    fn courses(&self, engine: &Engine) -> Vec<Course> {
        engine
            .store()
            .get_value("edunex.courses")
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    /// In the order [`Effects`] says.
    fn apply(
        &self,
        engine: &Engine,
        parts: &mut Parts,
        effects: Effects,
        settings: &Settings,
        now: f64,
    ) {
        if effects.is_empty() {
            return;
        }
        if effects.forget_phone {
            parts.phone.disconnect(now);
        }
        let store = engine.store();
        if effects.remove_history {
            let _ = store.remove("app.alerts");
        }
        if let Some(history) = &effects.history {
            let _ = store.set_value(
                "app.alerts",
                serde_json::to_value(history).unwrap_or_default(),
                now,
            );
        }
        if !effects.notices.is_empty() {
            let courses = self.courses(engine);
            let at = PhoneNow {
                now,
                lang: core_lang(settings),
                quiet: settings.phone_quiet_hours.as_ref(),
                courses: &courses,
            };
            for notice in &effects.notices {
                // The OS notification first; the phone's copy goes even if that one fails.
                let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    (self.deps.notify)(notice)
                }));
                if shown.is_err() {
                    engine
                        .log()
                        .add(LogLevel::Error, "alerts", "showing a notification failed");
                }
                parts.phone.deliver(notice, &at);
            }
        }
        if let Some(upcoming) = effects.upcoming {
            parts.phone.set_upcoming(upcoming);
        }
        for (level, message) in &effects.log {
            engine.log().add(*level, "alerts", message);
        }
    }

    /// One timer at each piece's next wake, on the engine's clock.
    fn keep_timers(&self, engine: &Engine, parts: &mut Parts) {
        let clock = engine.deps().clock.clone();
        let now = engine.now() as f64;
        let keep = |slot: &mut Option<(f64, TimerId)>, wake: Option<f64>, due: fn() -> Work| {
            if slot.map(|(at, _)| at) == wake {
                return;
            }
            if let Some((_, id)) = slot.take() {
                clock.clear_timeout(id);
            }
            let Some(at) = wake else { return };
            let me = self.me.clone();
            // A timer's run must be quick: it only queues the step.
            let id = clock.set_timeout(
                (at - now).max(0.0).ceil() as i64,
                Box::new(move || {
                    if let Some(wiring) = me.upgrade() {
                        wiring.push(due());
                    }
                }),
            );
            *slot = Some((at, id));
        };
        keep(&mut parts.center_timer, parts.center.next_wake(), || {
            Work::AlertsDue
        });
        keep(&mut parts.outbox_timer, parts.outbox.next_wake(), || {
            Work::OutboxDue
        });
    }
}

impl Drop for Wiring {
    fn drop(&mut self) {
        let (queue, changed) = &*self.queue;
        lock(queue).closed = true;
        changed.notify_all();
    }
}

impl EngineHooks for Wiring {
    fn observe(&self, event: &Event) {
        match event {
            Event::Dataset { dataset } => {
                self.push(Work::Dataset(dataset.name.clone(), dataset.value.clone()))
            }
            Event::DatasetRemoved { name } => self.push(Work::Removed(name.clone())),
            Event::Status { status } => self.push(Work::Status(status.source, status.state)),
            Event::Settings { settings } => self.push(Work::Settings(settings.clone())),
        }
    }

    fn touched(&self, name: &str) {
        self.push(Work::Touched(name.to_string()));
    }

    fn read_for(&self, _feed: &str, _shows: Option<&'static [&'static str]>) -> Arc<dyn FeedRead> {
        let notes = self.kept.begin();
        let read: Arc<dyn FeedRead> = notes.clone();
        lock(&self.notes).insert(address(&read), notes);
        read
    }

    fn read_done(
        &self,
        feed: &str,
        shows: Option<&'static [&'static str]>,
        read: &Arc<dyn FeedRead>,
        outcome: Result<(), &EngineError>,
        current: bool,
    ) {
        let Some(notes) = lock(&self.notes).remove(&address(read)) else {
            return;
        };
        let Some(engine) = self.engine.get().and_then(WeakEngine::upgrade) else {
            return;
        };
        let events = self.kept.finish(
            feed,
            shows,
            &notes,
            outcome,
            engine.now() as f64,
            current,
        );
        if !events.is_empty() {
            self.push(Work::Kept(events));
        }
    }

    fn loaded(&self, feeds: &Value) {
        if let Ok(saved) = serde_json::from_value::<BTreeMap<String, FeedHistory>>(feeds.clone()) {
            self.kept.remember(saved);
        }
        self.push(Work::Loaded);
    }

    fn histories(&self) -> Option<Value> {
        serde_json::to_value(self.kept.histories()).ok()
    }

    fn forget_reads(&self, source: SourceId) {
        self.kept.forget_reads(source);
    }

    fn session_ended(&self, source: SourceId) {
        let events = self.kept.forget(source);
        if !events.is_empty() {
            self.push(Work::Kept(events));
        }
    }

    fn signed_out_of_everything(&self) {
        self.push(Work::SignedOutOfEverything);
    }

    fn edunex_checked(&self, at: Option<crate::clock::Millis>) {
        self.push(Work::EdunexChecked(at.map(|at| at as f64)));
    }

    fn start(&self) {
        self.push(Work::Start);
    }

    fn stop(&self) {
        self.push(Work::Stop);
    }
}
