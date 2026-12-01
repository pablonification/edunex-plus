//! Timers on the engine's clock (`setTimeout` in `src/engine/clock.ts`): what the scheduler, the update
//! check and usage data plan their next run with. A [`Timers`] is also a [`Clock`], so the same object
//! hands both to the engine.
//!
//! A timer's `run` must be quick and never block: it runs on the clock's own thread (the timer thread,
//! or the test's driving thread), so work that waits starts a thread of its own.

use crate::clock::{Clock, Millis, SystemClock};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub type TimerId = u64;
pub type TimerRun = Box<dyn FnOnce() + Send>;

pub trait Timers: Clock {
    /// Runs `run` once, `ms` from now (0 or less: at the next turn of the clock, not right here).
    fn set_timeout(&self, ms: Millis, run: TimerRun) -> TimerId;
    /// [`Timers::set_timeout`], placed by `order` (a [`Timers::mark`]) among the timers asked for at the same
    /// moment and due at the same moment: a scheduler's next run, by when the run that asks for it started,
    /// as TS's would be (runs that end together in a site's line end in the order they started).
    fn set_timeout_ordered(&self, ms: Millis, _order: u64, run: TimerRun) -> TimerId {
        self.set_timeout(ms, run)
    }
    /// A number that orders what's started now among what's asked of the clock (for set_timeout_ordered).
    fn mark(&self) -> u64 {
        0
    }
    /// Forgets a timer that hasn't run; nothing if it has.
    fn clear_timeout(&self, id: TimerId);
    /// Lets the work started so far go as far as it can before the caller goes on: on the step clock (tests,
    /// the differential harness), so that what TS starts in order is started in that order here too. Nothing
    /// on the computer's clock, where order within a moment isn't promised by anything anyway. From the first
    /// settle until [`Timers::settled`], answers wait: TS handles an answer only once what runs at once has
    /// started.
    fn settle(&self) {}
    /// Done starting things in order: answers held meanwhile go on.
    fn settled(&self) {}
}

/// The computer's clock with timers: one thread keeps them, in order of when they're due.
pub struct RealTimers {
    shared: Arc<RealShared>,
}

struct RealShared {
    state: Mutex<RealState>,
    changed: Condvar,
}

#[derive(Default)]
struct RealState {
    next: TimerId,
    due: BTreeMap<(Millis, TimerId), TimerRun>,
    at: BTreeMap<TimerId, Millis>,
    stopped: bool,
}

impl Default for RealTimers {
    fn default() -> Self {
        Self::new()
    }
}

impl RealTimers {
    pub fn new() -> Self {
        let shared = Arc::new(RealShared {
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let keeper = shared.clone();
        std::thread::Builder::new()
            .name("timers".into())
            .spawn(move || Self::keep(&keeper))
            .expect("a thread");
        Self { shared }
    }

    fn keep(shared: &RealShared) {
        let mut state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if state.stopped {
                return;
            }
            let now = SystemClock.now();
            let first = state.due.keys().next().copied();
            match first {
                Some((at, id)) if at <= now => {
                    let run = state.due.remove(&(at, id)).expect("listed");
                    state.at.remove(&id);
                    drop(state);
                    run();
                    state = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                }
                Some((at, _)) => {
                    let wait = Duration::from_millis((at - now).max(1) as u64);
                    state = shared
                        .changed
                        .wait_timeout(state, wait)
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
                None => {
                    state = shared
                        .changed
                        .wait(state)
                        .unwrap_or_else(|e| e.into_inner())
                }
            }
        }
    }
}

impl Drop for RealTimers {
    fn drop(&mut self) {
        self.shared
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stopped = true;
        self.shared.changed.notify_all();
    }
}

impl Clock for RealTimers {
    fn now(&self) -> Millis {
        SystemClock.now()
    }
    fn sleep_until(&self, at: Millis) {
        SystemClock.sleep_until(at);
    }
    fn real_wait(&self, at: Millis) -> Duration {
        SystemClock.real_wait(at)
    }
}

impl Timers for RealTimers {
    fn set_timeout(&self, ms: Millis, run: TimerRun) -> TimerId {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.next += 1;
        let id = state.next;
        let at = self.now() + ms.max(0);
        state.due.insert((at, id), run);
        state.at.insert(id, at);
        self.shared.changed.notify_all();
        id
    }

    fn clear_timeout(&self, id: TimerId) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = state.at.remove(&id) {
            state.due.remove(&(at, id));
        }
    }
}
