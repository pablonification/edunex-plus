//! The feeds' timetable (`src/engine/sync/scheduler.ts`): each feed runs on its own cadence with jitter,
//! backs off on its own after failures (30 s, 1, 2, 4, 8, then every 15 min), and a failing or slow feed
//! never delays another. Threads (ADR 0019): one thread keeps the timetable on the [`Clock`]; each run goes
//! on a thread of its own, so a feed waiting on its site holds up nothing else.

use crate::clock::{Clock, Millis};
use crate::errors::EngineError;
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

pub const FIRST_RETRY_MS: Millis = 30_000;
pub const MAX_BACKOFF_MS: Millis = 15 * 60_000;

/// A feed's turn when many run at once: `Now` (today and what's due), `Soon` (the rest), `Later` (records
/// that change by the day).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Priority {
    Now,
    #[default]
    Soon,
    Later,
}

type Run = Arc<dyn Fn() -> Result<(), EngineError> + Send + Sync>;
type OnError = Box<dyn Fn(&str, &EngineError) + Send + Sync>;
type IsUnreachable = Box<dyn Fn(&EngineError) -> bool + Send + Sync>;

#[derive(Clone)]
pub struct FeedSpec {
    /// "<source>.<what>": the part before the first dot is its source.
    pub name: String,
    pub priority: Priority,
    /// Normal time between runs (ms).
    pub every: Millis,
    /// Up to this much is added or removed at random each time (ms).
    pub jitter: Millis,
    pub run: Run,
}

impl FeedSpec {
    pub fn new(
        name: &str,
        every: Millis,
        jitter: Millis,
        run: impl Fn() -> Result<(), EngineError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            priority: Priority::Soon,
            every,
            jitter,
            run: Arc::new(run),
        }
    }

    pub fn priority(mut self, priority: Priority) -> Self {
        self.priority = priority;
        self
    }

    fn source(&self) -> &str {
        self.name.split('.').next().unwrap_or(&self.name)
    }
}

/// How long until a feed runs again (`delayAfter`): its cadence with up to its jitter either way (never
/// under a second); after failures, 30 s doubling to 15 min, plus a quarter of the wobble.
pub fn delay_after(every: Millis, jitter: Millis, failures: u32, random: f64) -> Millis {
    let wobble = (random * 2.0 - 1.0) * jitter as f64;
    if failures == 0 {
        return (every as f64 + wobble).max(1_000.0) as Millis;
    }
    let backoff = FIRST_RETRY_MS
        .saturating_mul(1 << (failures - 1).min(20))
        .min(MAX_BACKOFF_MS);
    backoff + (wobble.abs() / 4.0) as Millis
}

struct Feed {
    spec: FeedSpec,
    /// When its next run is planned.
    due: Option<Millis>,
    failures: u32,
    running: bool,
    /// What its last run failed with.
    last_error: Option<EngineError>,
    /// Waiting for its turn in a start's or a refresh's turns.
    queued: bool,
    /// Counts runs, so a turn knows when the run it waits on is over.
    runs: u64,
}

struct State {
    feeds: BTreeMap<String, Feed>,
    started: bool,
    stopped_for_good: bool,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    clock: Arc<dyn Clock>,
    random: Box<dyn Fn() -> f64 + Send + Sync>,
    on_error: OnError,
    /// Whether a failure says the site can't be reached at all: when every feed of a turn failed so, the rest wait.
    unreachable: IsUnreachable,
}

pub struct Scheduler {
    shared: Arc<Shared>,
    timetable: Option<JoinHandle<()>>,
}

impl Scheduler {
    pub fn new(
        clock: Arc<dyn Clock>,
        on_error: impl Fn(&str, &EngineError) + Send + Sync + 'static,
        random: impl Fn() -> f64 + Send + Sync + 'static,
        unreachable: impl Fn(&EngineError) -> bool + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                feeds: BTreeMap::new(),
                started: false,
                stopped_for_good: false,
            }),
            changed: Condvar::new(),
            clock,
            random: Box::new(random),
            on_error: Box::new(on_error),
            unreachable: Box::new(unreachable),
        });
        let timetable = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("scheduler".into())
                .spawn(move || Self::keep_time(&shared))
                .expect("a thread")
        };
        Self {
            shared,
            timetable: Some(timetable),
        }
    }

    fn state(shared: &Shared) -> MutexGuard<'_, State> {
        shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs each feed whose moment came, each on its own thread.
    fn keep_time(shared: &Arc<Shared>) {
        let mut state = Self::state(shared);
        loop {
            if state.stopped_for_good {
                return;
            }
            let now = shared.clock.now();
            let due: Vec<String> = state
                .feeds
                .iter()
                .filter(|(_, f)| f.due.is_some_and(|at| at <= now) && !f.running)
                .map(|(n, _)| n.clone())
                .collect();
            for name in due {
                Self::begin(shared, &mut state, &name);
            }
            let next = state.feeds.values().filter_map(|f| f.due).min();
            state = match next {
                Some(at) => {
                    shared
                        .changed
                        .wait_timeout(state, shared.clock.real_wait(at))
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    /// Starts `name`'s run on a thread of its own (unless it's running already).
    fn begin(shared: &Arc<Shared>, state: &mut State, name: &str) {
        let Some(feed) = state.feeds.get_mut(name) else {
            return;
        };
        feed.queued = false;
        if feed.running {
            return;
        }
        feed.running = true;
        feed.due = None;
        let run = feed.spec.run.clone();
        let (shared, name) = (shared.clone(), name.to_string());
        std::thread::spawn(move || {
            let result = run();
            let mut state = Self::state(&shared);
            let started = state.started;
            if let Some(feed) = state.feeds.get_mut(&name) {
                feed.running = false;
                feed.runs += 1;
                match result {
                    Ok(()) => {
                        feed.failures = 0;
                        feed.last_error = None;
                    }
                    Err(error) => {
                        feed.failures += 1;
                        (shared.on_error)(&name, &error);
                        feed.last_error = Some(error);
                    }
                }
                if started {
                    let delay = delay_after(
                        feed.spec.every,
                        feed.spec.jitter,
                        feed.failures,
                        (shared.random)(),
                    );
                    feed.due = Some(shared.clock.now() + delay);
                }
            }
            shared.changed.notify_all();
        });
    }

    pub fn add(&self, spec: FeedSpec) {
        let mut state = Self::state(&self.shared);
        let due = state.started.then(|| self.shared.clock.now() + spec.every);
        let feed = Feed {
            spec,
            due,
            failures: 0,
            running: false,
            last_error: None,
            queued: false,
            runs: 0,
        };
        state.feeds.insert(feed.spec.name.clone(), feed);
        self.shared.changed.notify_all();
    }

    pub fn remove(&self, name: &str) {
        Self::state(&self.shared).feeds.remove(name);
        self.shared.changed.notify_all();
    }

    /// Starts every feed now, in turns. `wait` says how long a feed may still wait (its data is fresh):
    /// those run when they're due instead. Doesn't wait for the runs.
    pub fn start(&self, wait: impl Fn(&FeedSpec) -> Millis) {
        let due: Vec<String> = {
            let mut state = Self::state(&self.shared);
            state.started = true;
            let now = self.shared.clock.now();
            let mut due = Vec::new();
            for (name, feed) in state.feeds.iter_mut() {
                let fresh = wait(&feed.spec);
                if fresh > 0 {
                    feed.due = Some(now + fresh);
                } else {
                    feed.queued = true;
                    due.push(name.clone());
                }
            }
            due
        };
        self.shared.changed.notify_all();
        let shared = self.shared.clone();
        std::thread::spawn(move || Self::in_turns(&shared, due));
    }

    pub fn stop(&self) {
        let mut state = Self::state(&self.shared);
        state.started = false;
        for feed in state.feeds.values_mut() {
            feed.due = None;
            feed.queued = false;
        }
    }

    /// Runs the matching feeds right away, in turns, and returns once they're done (a manual refresh).
    pub fn run_now(&self, matches: impl Fn(&str) -> bool) {
        let names: Vec<String> = {
            let mut state = Self::state(&self.shared);
            let names: Vec<String> = state.feeds.keys().filter(|n| matches(n)).cloned().collect();
            for name in &names {
                state.feeds.get_mut(name).expect("listed").queued = true;
            }
            names
        };
        Self::in_turns(&self.shared, names);
    }

    /// Whether a feed has a run planned.
    pub fn is_planned(&self, name: &str) -> bool {
        Self::state(&self.shared)
            .feeds
            .get(name)
            .is_some_and(|f| f.due.is_some() || f.queued)
    }

    /// Source by source, each in turns: its `Now` feeds together, then `Soon` once those are done, then
    /// `Later`; within a turn the most frequent first. Sources don't wait for each other. When every feed of a
    /// turn got no answer at all, the source's later turns are left to their own schedule (30 s from now).
    fn in_turns(shared: &Arc<Shared>, names: Vec<String>) {
        let mut by_source: BTreeMap<String, Vec<String>> = BTreeMap::new();
        {
            let state = Self::state(shared);
            for name in names {
                if let Some(feed) = state.feeds.get(&name) {
                    by_source
                        .entry(feed.spec.source().to_string())
                        .or_default()
                        .push(name);
                }
            }
        }
        let sources: Vec<JoinHandle<()>> = by_source
            .into_values()
            .map(|feeds| {
                let shared = shared.clone();
                std::thread::spawn(move || Self::source_in_turns(&shared, &feeds))
            })
            .collect();
        for source in sources {
            let _ = source.join();
        }
    }

    fn source_in_turns(shared: &Arc<Shared>, feeds: &[String]) {
        for turn in [Priority::Now, Priority::Soon, Priority::Later] {
            let mut state = Self::state(shared);
            let mut this_turn: Vec<(Millis, String)> = feeds
                .iter()
                .filter_map(|n| {
                    state
                        .feeds
                        .get(n)
                        .filter(|f| f.spec.priority == turn)
                        .map(|f| (f.spec.every, n.clone()))
                })
                .collect();
            this_turn.sort();
            // Each feed's run count before the turn, so the turn waits for the run it started (or the one going).
            let mut waiting: Vec<(String, u64)> = Vec::new();
            for (_, name) in &this_turn {
                let Some(feed) = state.feeds.get(name) else {
                    continue;
                };
                let before = feed.runs;
                if feed.queued || feed.running {
                    if feed.queued {
                        Self::begin(shared, &mut state, name);
                    }
                    waiting.push((name.clone(), before));
                }
            }
            while waiting
                .iter()
                .any(|(n, before)| state.feeds.get(n).is_some_and(|f| f.runs == *before))
            {
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|e| e.into_inner());
            }
            let all_unreachable = !this_turn.is_empty()
                && this_turn.iter().all(|(_, n)| {
                    state.feeds.get(n).is_some_and(|f| {
                        f.failures > 0
                            && f.last_error
                                .as_ref()
                                .is_some_and(|e| (shared.unreachable)(e))
                    })
                });
            if all_unreachable {
                let now = shared.clock.now();
                let started = state.started;
                for name in feeds {
                    if let Some(feed) = state.feeds.get_mut(name)
                        && feed.queued
                    {
                        feed.queued = false;
                        if started && feed.due.is_none() && !feed.running {
                            feed.due = Some(now + FIRST_RETRY_MS);
                        }
                    }
                }
                shared.changed.notify_all();
                break;
            }
        }
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        Self::state(&self.shared).stopped_for_good = true;
        self.shared.changed.notify_all();
        if let Some(timetable) = self.timetable.take() {
            let _ = timetable.join();
        }
    }
}
