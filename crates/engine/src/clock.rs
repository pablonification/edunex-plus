//! All timed work in the engine runs on a [`Clock`] (`src/engine/clock.ts`), so tests can play out a
//! whole day in milliseconds. Threads, not timers (ADR 0019): a thread that waits for a moment asks the
//! clock to sleep it, and a thread that waits on a [`Condvar`] for a moment or a change asks the clock
//! how long to wait in real time.

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Milliseconds since the Unix epoch, as `Date.now()`.
pub type Millis = i64;

pub trait Clock: Send + Sync {
    fn now(&self) -> Millis;

    /// Blocks the calling thread until the clock reads `at` or later.
    fn sleep_until(&self, at: Millis);

    /// How long (real time) a thread waiting on a condition until `at` should wait before looking again.
    /// The system clock: until then. A fake clock: a moment, since only its owner moves it.
    fn real_wait(&self, at: Millis) -> Duration;

    fn sleep(&self, ms: Millis) {
        let at = self.now() + ms;
        self.sleep_until(at);
    }

    /// Lets the work started so far go as far as it can before the caller goes on: on the step clock (tests,
    /// the differential harness), so that what TS starts in order is started in that order here too. Nothing
    /// on the computer's clock, where order within a moment isn't promised by anything anyway. From the first
    /// settle until [`Clock::settled`], answers wait: TS handles an answer only once what runs at once has
    /// started.
    fn settle(&self) {}
    /// About to start things in order ([`Clock::settle`] after each): answers and held results wait from
    /// now, not only from the first settle, so a run quick to reach its first wait can't slip ahead.
    fn starting(&self) {}
    /// Done starting things in order: answers held meanwhile go on.
    fn settled(&self) {}
    /// Where TS awaits something already done (an async helper that returned at once, a failure that needed
    /// no request): on the step clock, while runs are being started in order ([`Clock::settle`]), the caller
    /// waits until they all have, then goes on in its turn among those held so, as TS's microtasks resume
    /// after the code that started them. Nothing on the computer's clock.
    fn hold_result(&self) {}
}

/// The computer's clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Millis {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as Millis)
    }

    fn sleep_until(&self, at: Millis) {
        let wait = at - self.now();
        if wait > 0 {
            std::thread::sleep(Duration::from_millis(wait as u64));
        }
    }

    fn real_wait(&self, at: Millis) -> Duration {
        Duration::from_millis((at - self.now()).max(1) as u64)
    }
}

/// A clock that moves only when told ([`FakeClock::advance`]); threads sleeping on it wake as it passes
/// their moment.
#[derive(Debug, Clone)]
pub struct FakeClock {
    inner: Arc<(Mutex<Millis>, Condvar)>,
}

impl FakeClock {
    pub fn new(now: Millis) -> Self {
        Self {
            inner: Arc::new((Mutex::new(now), Condvar::new())),
        }
    }

    /// Moves the clock on by `ms` and wakes every thread whose moment came.
    pub fn advance(&self, ms: Millis) {
        let (now, moved) = &*self.inner;
        *now.lock().expect("clock") += ms;
        moved.notify_all();
    }

    pub fn set(&self, at: Millis) {
        let (now, moved) = &*self.inner;
        *now.lock().expect("clock") = at;
        moved.notify_all();
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Millis {
        *self.inner.0.lock().expect("clock")
    }

    fn sleep_until(&self, at: Millis) {
        let (now, moved) = &*self.inner;
        let mut current = now.lock().expect("clock");
        while *current < at {
            current = moved.wait(current).expect("clock");
        }
    }

    fn real_wait(&self, _at: Millis) -> Duration {
        Duration::from_millis(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sleeper_wakes_when_the_fake_clock_passes_its_moment() {
        let clock = FakeClock::new(1_000);
        let sleeper = {
            let clock = clock.clone();
            std::thread::spawn(move || {
                clock.sleep(500);
                clock.now()
            })
        };
        std::thread::sleep(Duration::from_millis(20));
        clock.advance(499);
        std::thread::sleep(Duration::from_millis(20));
        assert!(!sleeper.is_finished());
        clock.advance(1);
        assert_eq!(sleeper.join().unwrap(), 1_500);
    }

    #[test]
    fn the_system_clock_reads_the_epoch() {
        assert!(SystemClock.now() > 1_700_000_000_000);
    }
}
