//! The feeds' timetable (`src/engine/sync/scheduler.ts`): each feed runs on its own cadence with jitter,
//! backs off on its own after failures (30 s, 1, 2, 4, 8, then every 15 min), and a failing or slow feed
//! never delays another. When many run at once (a start, a refresh), each source reads in turns: what
//! Beranda shows for today first, the rest once that's in ([`Priority`]).
//!
//! Threads (ADR 0019): every planned run is a timer on the engine's clock ([`Timers`]), as in TS; each run
//! goes on a thread of its own, so a feed waiting on its site holds up nothing else. Runs started together
//! start in TS's order, each given its moment to go as far as it can first ([`Timers::settle`]), so that on
//! the step clock they reach a site's line in the same order as the TS engine's.

use super::timers::{TimerId, Timers};
use crate::clock::Millis;
use crate::errors::EngineError;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// When set (the sync bench), the CPU time of every feed run is added up in [`RUN_CPU_NS`].
pub static MEASURE_RUNS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The CPU time feed runs took on their own threads (ns), while [`MEASURE_RUNS`] is set.
pub static RUN_CPU_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    /// Set on a run's thread when it ends by a failure handed down to it in TS's order ([`ends_in_turn`]).
    static ENDS_IN_TURN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Says this run (on this thread) is failing because a read it waited on failed, handed to it in its turn
/// among the others waiting: its next run is then planned by when it ended, not by when it started. TS's
/// runs failing together end in the order the failure reaches each (fewer async functions in between
/// first), and that's the order their retries go in.
pub fn ends_in_turn() {
    ENDS_IN_TURN.with(|e| e.set(true));
}

/// A thread named for its part (a profile tells a feed's run from a turn's starting by it).
fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .expect("a thread");
}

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

const TURNS: [Priority; 3] = [Priority::Now, Priority::Soon, Priority::Later];

type Run = Arc<dyn Fn() -> Result<(), EngineError> + Send + Sync>;
type OnError = Box<dyn Fn(&str, &EngineError) + Send + Sync>;
type IsUnreachable = Box<dyn Fn(&EngineError) -> bool + Send + Sync>;
type Random = Box<dyn Fn() -> f64 + Send + Sync>;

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

/// One run under way: whoever waits for it (a turn, a refresh) is told when it's over.
#[derive(Default)]
struct Running {
    over: Mutex<bool>,
    done: Condvar,
}

impl Running {
    fn wait(&self) {
        let mut over = self.over.lock().unwrap_or_else(|e| e.into_inner());
        while !*over {
            over = self.done.wait(over).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn finish(&self) {
        *self.over.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.done.notify_all();
    }
}

struct Feed {
    /// This feed as added: one added again under the same name is another (TS compares the objects).
    id: u64,
    spec: FeedSpec,
    timer: Option<TimerId>,
    failures: u32,
    running: Option<Arc<Running>>,
    /// What its last run failed with.
    last_error: Option<EngineError>,
    /// Waiting for its turn in a start's or a refresh's turns.
    queued: bool,
}

#[derive(Default)]
struct State {
    /// In the order they were added, as TS's Map keeps them (turns go in that order within a cadence).
    feeds: Vec<Feed>,
    next_id: u64,
    started: bool,
}

impl State {
    fn by_id(&mut self, id: u64) -> Option<&mut Feed> {
        self.feeds.iter_mut().find(|f| f.id == id)
    }

    fn by_name(&self, name: &str) -> Option<&Feed> {
        self.feeds.iter().find(|f| f.spec.name == name)
    }
}

struct Shared {
    state: Mutex<State>,
    clock: Arc<dyn Timers>,
    random: Random,
    on_error: OnError,
    /// Whether a failure says the site can't be reached at all: when every feed of a turn failed so, the rest wait.
    unreachable: IsUnreachable,
}

#[derive(Clone)]
pub struct Scheduler {
    shared: Arc<Shared>,
}

impl Scheduler {
    pub fn new(
        clock: Arc<dyn Timers>,
        on_error: impl Fn(&str, &EngineError) + Send + Sync + 'static,
        random: impl Fn() -> f64 + Send + Sync + 'static,
        unreachable: impl Fn(&EngineError) -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                state: Mutex::default(),
                clock,
                random: Box::new(random),
                on_error: Box::new(on_error),
                unreachable: Box::new(unreachable),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn add(&self, spec: FeedSpec) {
        let mut state = self.state();
        self.remove_in(&mut state, &spec.name);
        state.next_id += 1;
        let id = state.next_id;
        let every = spec.every;
        state.feeds.push(Feed {
            id,
            spec,
            timer: None,
            failures: 0,
            running: None,
            last_error: None,
            queued: false,
        });
        // Added while running: a sign-in, which runs its source's feeds in turns at once (run_now). Its next
        // run otherwise.
        if state.started {
            self.plan(&mut state, id, every);
        }
    }

    pub fn remove(&self, name: &str) {
        let mut state = self.state();
        self.remove_in(&mut state, name);
    }

    fn remove_in(&self, state: &mut State, name: &str) {
        if let Some(at) = state.feeds.iter().position(|f| f.spec.name == name) {
            let feed = state.feeds.remove(at);
            if let Some(timer) = feed.timer {
                self.shared.clock.clear_timeout(timer);
            }
        }
    }

    /// Starts every feed now, in turns, on the clock. `wait` says how long a feed may still wait (its data
    /// is fresh): those run when they're due instead. Doesn't wait for the runs.
    pub fn start(&self, wait: impl Fn(&FeedSpec) -> Millis) {
        let due: Vec<u64> = {
            let mut state = self.state();
            state.started = true;
            let mut due = Vec::new();
            let plans: Vec<(u64, Millis)> =
                state.feeds.iter().map(|f| (f.id, wait(&f.spec))).collect();
            for (id, fresh) in plans {
                if fresh > 0 {
                    self.plan(&mut state, id, fresh);
                } else {
                    due.push(id);
                }
            }
            for id in &due {
                if let Some(feed) = state.by_id(*id) {
                    feed.queued = true;
                }
            }
            due
        };
        // On the clock, as every run is: started, nothing has gone out yet.
        let me = self.clone();
        self.shared.clock.set_timeout(
            0,
            Box::new(move || {
                spawn("turns", move || me.in_turns(due, None));
            }),
        );
    }

    pub fn stop(&self) {
        let mut state = self.state();
        state.started = false;
        let timers: Vec<TimerId> = state
            .feeds
            .iter_mut()
            .filter_map(|f| {
                f.queued = false;
                f.timer.take()
            })
            .collect();
        for timer in timers {
            self.shared.clock.clear_timeout(timer);
        }
    }

    /// Runs the matching feeds right away, in turns, and returns once they're done (a manual refresh, or a
    /// new session).
    pub fn run_now(&self, matches: impl Fn(&str) -> bool) {
        let ids = self.queue(matches);
        self.in_turns(ids, None);
    }

    /// Starts the matching feeds in turns, as [`Scheduler::run_now`] does, and returns once each source's
    /// first turn has started, not waiting for the runs (what a source asks for in the middle of a run).
    pub fn run_soon(&self, matches: impl Fn(&str) -> bool) {
        let ids = self.queue(matches);
        let (started, first) = std::sync::mpsc::channel();
        let me = self.clone();
        spawn("turns", move || me.in_turns(ids, Some(started)));
        let _ = first.recv();
    }

    fn queue(&self, matches: impl Fn(&str) -> bool) -> Vec<u64> {
        let mut state = self.state();
        state
            .feeds
            .iter_mut()
            .filter(|f| matches(&f.spec.name))
            .map(|f| {
                f.queued = true;
                f.id
            })
            .collect()
    }

    /// Whether a feed has a run planned.
    pub fn is_planned(&self, name: &str) -> bool {
        self.state()
            .by_name(name)
            .is_some_and(|f| f.timer.is_some() || f.queued)
    }

    /// The feeds it holds, by name, in the order they were added.
    pub fn names(&self) -> Vec<String> {
        self.state()
            .feeds
            .iter()
            .map(|f| f.spec.name.clone())
            .collect()
    }

    /// Source by source, each in turns: its `Now` feeds together, then `Soon` once those are done, then
    /// `Later`; within a turn the most frequent first. Sources don't wait for each other (they're different
    /// sites). A feed that ran meanwhile isn't run again. When every feed of a turn got no answer at all,
    /// the source's later turns are left to their own schedule. `started` is told once every source's first
    /// turn has started.
    fn in_turns(&self, ids: Vec<u64>, started: Option<std::sync::mpsc::Sender<()>>) {
        let mut by_source: Vec<(String, Vec<u64>)> = Vec::new();
        {
            let mut state = self.state();
            for id in ids {
                let Some(feed) = state.by_id(id) else {
                    continue;
                };
                let source = feed.spec.source().to_string();
                match by_source.iter_mut().find(|(s, _)| *s == source) {
                    Some((_, feeds)) => feeds.push(id),
                    None => by_source.push((source, vec![id])),
                }
            }
        }
        std::thread::scope(|scope| {
            for (_, feeds) in by_source {
                // TS starts each source's first turn in order before any of them waits.
                let (first, begun) = std::sync::mpsc::channel();
                std::thread::Builder::new()
                    .name("turns".into())
                    .spawn_scoped(scope, move || self.source_in_turns(&feeds, first))
                    .expect("a thread");
                let _ = begun.recv();
            }
            if let Some(started) = started {
                let _ = started.send(());
            }
        });
    }

    /// `first` is told once the first turn's runs have started.
    fn source_in_turns(&self, feeds: &[u64], first: std::sync::mpsc::Sender<()>) {
        let mut first = Some(first);
        for turn in TURNS {
            let mut waits: Vec<Arc<Running>> = Vec::new();
            let this_turn: Vec<u64> = {
                let mut state = self.state();
                let mut this_turn: Vec<(Millis, u64)> = feeds
                    .iter()
                    .filter_map(|id| {
                        state
                            .by_id(*id)
                            .filter(|f| f.spec.priority == turn)
                            .map(|f| (f.spec.every, *id))
                    })
                    .collect();
                // Stable: within a cadence, the order they were added.
                this_turn.sort_by_key(|(every, _)| *every);
                this_turn.into_iter().map(|(_, id)| id).collect()
            };
            if !this_turn.is_empty() {
                self.shared.clock.starting();
            }
            for id in &this_turn {
                let run = {
                    let mut state = self.state();
                    let Some(feed) = state.by_id(*id) else {
                        continue;
                    };
                    if feed.queued {
                        Some(self.run(&mut state, *id))
                    } else {
                        feed.running.clone()
                    }
                };
                if let Some(run) = run {
                    waits.push(run);
                    // Each run goes as far as it can before the next starts, as TS's do.
                    self.shared.clock.settle();
                }
            }
            self.shared.clock.settled();
            if let Some(first) = first.take() {
                let _ = first.send(());
            }
            for run in waits {
                run.wait();
            }
            let mut state = self.state();
            let all_unreachable = !this_turn.is_empty()
                && this_turn.iter().all(|id| {
                    state.by_id(*id).is_some_and(|f| {
                        f.failures > 0
                            && f.last_error
                                .as_ref()
                                .is_some_and(|e| (self.shared.unreachable)(e))
                    })
                });
            if all_unreachable {
                // Every feed of the turn got no answer at all: the rest would wait for none too. They run on
                // their own schedule; one started with nothing else planned tries again as a failed feed would.
                let started = state.started;
                for id in feeds {
                    let plan = match state.by_id(*id) {
                        Some(feed) if feed.queued => {
                            feed.queued = false;
                            started && feed.timer.is_none()
                        }
                        _ => false,
                    };
                    if plan {
                        self.plan(&mut state, *id, FIRST_RETRY_MS);
                    }
                }
                return;
            }
        }
    }

    fn plan(&self, state: &mut State, id: u64, delay: Millis) {
        self.plan_ordered(state, id, delay, u64::MAX);
    }

    /// `order`: the clock's mark of when the run asking for it started.
    fn plan_ordered(&self, state: &mut State, id: u64, delay: Millis, order: u64) {
        let Some(feed) = state.by_id(id) else { return };
        if let Some(timer) = feed.timer.take() {
            self.shared.clock.clear_timeout(timer);
        }
        let me = self.clone();
        let timer = self.shared.clock.set_timeout_ordered(
            delay,
            order,
            Box::new(move || {
                let mut state = me.state();
                if let Some(feed) = state.by_id(id) {
                    feed.timer = None;
                    me.run(&mut state, id);
                }
            }),
        );
        if let Some(feed) = state.by_id(id) {
            feed.timer = Some(timer);
        }
    }

    /// Starts a run on a thread of its own, or hands back the one going.
    fn run(&self, state: &mut State, id: u64) -> Arc<Running> {
        let feed = state.by_id(id).expect("a feed");
        feed.queued = false;
        if let Some(running) = &feed.running {
            return running.clone();
        }
        if let Some(timer) = feed.timer.take() {
            self.shared.clock.clear_timeout(timer);
        }
        let running = Arc::new(Running::default());
        feed.running = Some(running.clone());
        let run = feed.spec.run.clone();
        let begun = self.shared.clock.mark();
        let (me, done) = (self.clone(), running.clone());
        spawn("feed", move || {
            use std::sync::atomic::Ordering;
            let measure = MEASURE_RUNS.load(Ordering::Relaxed);
            // Less the step clock's own waiting on this thread (a bench's clock, not the engine's work).
            let here = || {
                super::step_clock::thread_cpu_ns()
                    .saturating_sub(super::step_clock::clock_ns_here())
            };
            let before = if measure { here() } else { 0 };
            ENDS_IN_TURN.with(|e| e.set(false));
            let result = run();
            let in_turn = ENDS_IN_TURN.with(|e| e.replace(false)) && result.is_err();
            if measure {
                let spent = here().saturating_sub(before);
                RUN_CPU_NS.fetch_add(spent, Ordering::Relaxed);
            }
            let mut state = me.state();
            let started = state.started;
            let mut failed = None;
            let next = state.by_id(id).map(|feed| {
                feed.running = None;
                match result {
                    Ok(()) => {
                        feed.failures = 0;
                        feed.last_error = None;
                    }
                    Err(error) => {
                        feed.failures += 1;
                        failed = Some((feed.spec.name.clone(), error.clone()));
                        feed.last_error = Some(error);
                    }
                }
                (feed.spec.every, feed.spec.jitter, feed.failures)
            });
            if let Some((name, error)) = &failed {
                (me.shared.on_error)(name, error);
            }
            if let Some((every, jitter, failures)) = next
                && started
            {
                let delay = delay_after(every, jitter, failures, (me.shared.random)());
                let order = if in_turn {
                    me.shared.clock.mark()
                } else {
                    begun
                };
                me.plan_ordered(&mut state, id, delay, order);
            }
            drop(state);
            done.finish();
        });
        running
    }
}
