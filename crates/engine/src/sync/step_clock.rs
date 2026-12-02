//! A test clock that moves only when told, like `test/differential/step-clock.ts`: [`StepClock::advance`]
//! fires every timer and wakes every sleeper that comes due on the way, one at a time in the order they were
//! asked for (by moment, then by who asked first), and before each lets the work already started go as far
//! as it can ("settles"). That's what makes a run of the threaded Rust engine land on the same milliseconds,
//! in the same order, as the TS engine's run of the same scenario.
//!
//! Settling: TS waits for its microtasks and for every request in flight. Threads have no microtask queue,
//! so the step clock waits until no thread of this process is runnable (Linux: `/proc/self/task/*/stat`,
//! state R or D) and nothing counted as in flight ([`StepClock::busy`]: a request on a socket, which sleeps
//! in the kernel while the other end works). A thread waiting on a lock, a condition or this clock isn't
//! runnable; a thread just woken is, at once. Elsewhere than Linux it falls back to a short real pause,
//! which is good enough for tests that don't compare milliseconds.

use super::timers::{TimerId, TimerRun, Timers};
use crate::clock::{Clock, Millis};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub struct StepClock {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<State>,
    busy: AtomicUsize,
    /// Threads waiting in [`Timers::settle`]: they wait on the others, so they don't hold each other up.
    settling: Mutex<HashSet<u32>>,
    /// Told when a settle ends: answers held for it go on ([`StepClock::hold_answer`]).
    settled: Condvar,
    /// CPU time (ns) the clock's own settling spent on threads other than the driver's, so a bench can
    /// leave it out of the engine's.
    settle_ns: AtomicU64,
    /// Results held while runs were being started ([`Clock::hold_result`]), let go one at a time in the
    /// order they were held, before any answer: TS's microtasks run before its next I/O callback.
    held: Mutex<Answers>,
    /// Answers handled one at a time, in the order their requests went out ([`StepClock::answer_ticket`]).
    answers: Mutex<Answers>,
    /// Told when an answer's turn comes.
    answer_turn: Condvar,
}

#[derive(Default)]
struct Answers {
    /// Tickets handed out so far (the first is 1).
    sent: u64,
    /// The ticket whose answer is handled next.
    next: u64,
    /// Tickets given up without an answer handled (their turn is skipped).
    dropped: std::collections::BTreeSet<u64>,
}

impl Answers {
    fn waiting(&self) -> bool {
        self.next <= self.sent
    }
}

impl Answers {
    fn pass(&mut self) {
        self.next += 1;
        while self.dropped.remove(&self.next) {
            self.next += 1;
        }
    }
}

/// A request's place among the answers ([`StepClock::answer_ticket`]); one dropped unused gives up its turn.
pub struct AnswerTicket {
    inner: Arc<Inner>,
    ticket: u64,
    used: bool,
}

impl Drop for AnswerTicket {
    fn drop(&mut self) {
        if self.used {
            return;
        }
        let mut answers = self.inner.answers.lock().unwrap_or_else(|e| e.into_inner());
        if answers.next == self.ticket {
            answers.pass();
        } else {
            answers.dropped.insert(self.ticket);
        }
        self.inner.answer_turn.notify_all();
    }
}

/// (due, asked for at, order, seq): entries due at once go in the order they were asked for, as TS's timers
/// do; asked for at the same moment, by `order` (the seq of when the run asking for it started, for a
/// scheduler's next run: [`Timers::set_timeout_ordered`]), which is what TS's order is then.
type Key = (Millis, Millis, u64, u64);

#[derive(Default)]
struct State {
    now: Millis,
    seq: u64,
    /// By when it's due, when it was asked for, then by who asked first (`Key`).
    queue: BTreeMap<Key, Entry>,
    timers: BTreeMap<TimerId, Key>,
}

enum Entry {
    Timer(TimerRun),
    Sleeper(Arc<Gate>),
}

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    opened: Condvar,
}

/// Counts one piece of work in flight while it lives ([`StepClock::busy`]).
pub struct Busy(Arc<Inner>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

thread_local! {
    /// The clock's own work done on this thread so far (ns): a bench leaves it out of a run's CPU.
    static CLOCK_NS_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// CPU time (ns) the step clock's own waiting has taken on this thread so far.
pub fn clock_ns_here() -> u64 {
    CLOCK_NS_HERE.with(|c| c.get())
}

impl Inner {
    fn settled_for(&self, spent: u64) {
        self.settle_ns.fetch_add(spent, Ordering::Relaxed);
        CLOCK_NS_HERE.with(|c| c.set(c.get() + spent));
    }
}

impl StepClock {
    pub fn new(now: Millis) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State {
                    now,
                    ..State::default()
                }),
                busy: AtomicUsize::new(0),
                settling: Mutex::default(),
                settled: Condvar::new(),
                settle_ns: AtomicU64::new(0),
                held: Mutex::new(Answers {
                    next: 1,
                    ..Answers::default()
                }),
                answers: Mutex::new(Answers {
                    next: 1,
                    ..Answers::default()
                }),
                answer_turn: Condvar::new(),
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Work the clock can't see a thread doing (a request on a socket) while the guard lives.
    pub fn busy(&self) -> Busy {
        self.inner.busy.fetch_add(1, Ordering::SeqCst);
        Busy(self.inner.clone())
    }

    /// CPU time (ns) spent settling on threads other than the one driving the clock.
    pub fn settle_cpu_ns(&self) -> u64 {
        self.inner.settle_ns.load(Ordering::Relaxed)
    }

    /// Moves time forward by `ms`, firing every timer and waking every sleeper that comes due on the way,
    /// each after the work before it has settled. Only one thread drives the clock.
    pub fn advance(&self, ms: Millis) {
        let target = self.now() + ms;
        self.wait_quiet(false);
        loop {
            let entry = {
                let mut state = self.state();
                let first = state.queue.keys().next().copied();
                match first {
                    Some(key @ (at, _, _, seq)) if at <= target => {
                        let entry = state.queue.remove(&key).expect("listed");
                        if let Entry::Timer(_) = entry {
                            state.timers.remove(&seq);
                        }
                        state.now = state.now.max(at);
                        entry
                    }
                    _ => break,
                }
            };
            match entry {
                Entry::Timer(run) => run(),
                Entry::Sleeper(gate) => {
                    *gate.open.lock().expect("gate") = true;
                    gate.opened.notify_all();
                }
            }
            self.wait_quiet(false);
        }
        self.state().now = target;
        self.wait_quiet(false);
    }

    /// Moves the clock to `at` (never back), as [`StepClock::advance`] does.
    pub fn advance_to(&self, at: Millis) {
        let now = self.now();
        if at > now {
            self.advance(at - now);
        }
    }

    /// When the next timer or sleeper is due, if any.
    pub fn next_due(&self) -> Option<Millis> {
        self.state().queue.keys().next().map(|key| key.0)
    }

    /// Holds an answer that came back while work is still being started in order ([`Timers::settle`]), as
    /// TS handles an answer only once what runs at once has started.
    pub fn hold_answer(&self) {
        let mut settling = self.inner.settling.lock().expect("settling");
        while !settling.is_empty() {
            settling = self.inner.settled.wait(settling).expect("settling");
        }
    }

    /// A request's place among the answers, taken as it goes out: the pretend world answers one request at
    /// a time in the order they came, and TS handles answers one at a time in the order they arrive, each
    /// going as far as it can before the next ([`StepClock::answer_in_turn`]).
    pub fn answer_ticket(&self) -> AnswerTicket {
        let mut answers = self.inner.answers.lock().expect("answers");
        answers.sent += 1;
        AnswerTicket {
            inner: self.inner.clone(),
            ticket: answers.sent,
            used: false,
        }
    }

    /// Holds an answer until it's handled as TS would: once what runs at once has started
    /// ([`StepClock::hold_answer`]), after the answers to requests that went out before it, each of those
    /// gone as far as it can first.
    pub fn answer_in_turn(&self, mut ticket: AnswerTicket) {
        self.hold_answer();
        // Results held for the runs being started go first, as TS's microtasks do.
        {
            let mut held = self.inner.held.lock().expect("held");
            while held.waiting() {
                held = self.inner.answer_turn.wait(held).expect("held");
            }
        }
        {
            let mut answers = self.inner.answers.lock().expect("answers");
            while answers.next != ticket.ticket {
                answers = self.inner.answer_turn.wait(answers).expect("answers");
            }
        }
        // The answer before this one has gone as far as it can (the clock's own work: not the engine's).
        let before = thread_cpu_ns();
        self.wait_quiet(true);
        let spent = thread_cpu_ns().saturating_sub(before);
        self.inner.settled_for(spent);
        ticket.used = true;
        let mut answers = self.inner.answers.lock().expect("answers");
        answers.pass();
        self.inner.answer_turn.notify_all();
    }

    /// Waits until nothing runs: no thread runnable but the caller, and for the driver nothing in flight and
    /// nobody starting things in order either. A settler doesn't wait for answers: a run that has
    /// sent its request has gone as far as it can at once (its answer is held until the settle ends).
    fn wait_quiet(&self, as_settler: bool) {
        let me = current_tid();
        let mut quiet_in_a_row = 0;
        let mut spins = 0u32;
        loop {
            let ignore: HashSet<u32> = me.into_iter().collect();
            let quiet = (as_settler || self.inner.busy.load(Ordering::SeqCst) == 0)
                && !anyone_runnable(&ignore)
                && (as_settler || self.inner.settling.lock().expect("settling").is_empty());
            if quiet {
                quiet_in_a_row += 1;
                // Twice in a row, a moment apart: a thread between two locks is caught the second time.
                if quiet_in_a_row >= 2 {
                    return;
                }
                std::thread::yield_now();
                continue;
            }
            quiet_in_a_row = 0;
            spins += 1;
            if spins < 50 {
                std::thread::yield_now();
            } else {
                std::thread::sleep(Duration::from_micros(50));
            }
        }
    }
}

impl Clock for StepClock {
    fn now(&self) -> Millis {
        self.state().now
    }

    fn sleep_until(&self, at: Millis) {
        let gate = {
            let mut state = self.state();
            if state.now >= at {
                return;
            }
            state.seq += 1;
            let seq = state.seq;
            let gate = Arc::new(Gate::default());
            let key = (at, state.now, seq, seq);
            state.queue.insert(key, Entry::Sleeper(gate.clone()));
            gate
        };
        let mut open = gate.open.lock().expect("gate");
        while !*open {
            open = gate.opened.wait(open).expect("gate");
        }
    }

    /// Sleeps on the clock until `at`, then says to look again at once: a thread that waits on its own
    /// condition until a moment is woken by the clock, never by polling. The caller holds its own lock
    /// meanwhile, so a thread that wants that lock waits for the moment too: where order matters, sleep on
    /// the clock with the lock released instead (as a site's line does during its gap).
    fn real_wait(&self, at: Millis) -> Duration {
        self.sleep_until(at);
        Duration::ZERO
    }

    fn settle(&self) {
        let before = thread_cpu_ns();
        if let Some(me) = current_tid() {
            self.inner.settling.lock().expect("settling").insert(me);
        }
        self.wait_quiet(true);
        let spent = thread_cpu_ns().saturating_sub(before);
        self.inner.settled_for(spent);
    }

    fn starting(&self) {
        if let Some(me) = current_tid() {
            self.inner.settling.lock().expect("settling").insert(me);
        }
    }

    fn hold_result(&self) {
        // Work in flight while held: the clock doesn't move on meanwhile (its own wait below sleeps a moment
        // at a time, and must not read as everything being done).
        let _busy = self.busy();
        let ticket = {
            let settling = self.inner.settling.lock().expect("settling");
            if settling.is_empty() {
                // Nothing being started: nothing could go before it.
                return;
            }
            let mut held = self.inner.held.lock().expect("held");
            held.sent += 1;
            held.sent
        };
        self.hold_answer();
        {
            let mut held = self.inner.held.lock().expect("held");
            while held.next != ticket {
                held = self.inner.answer_turn.wait(held).expect("held");
            }
        }
        // The one held before this has gone as far as it can (the clock's own work: not the engine's).
        let before = thread_cpu_ns();
        self.wait_quiet(true);
        let spent = thread_cpu_ns().saturating_sub(before);
        self.inner.settled_for(spent);
        let mut held = self.inner.held.lock().expect("held");
        held.pass();
        self.inner.answer_turn.notify_all();
    }

    fn settled(&self) {
        if let Some(me) = current_tid() {
            self.inner.settling.lock().expect("settling").remove(&me);
            self.inner.settled.notify_all();
        }
    }
}

impl Timers for StepClock {
    fn set_timeout(&self, ms: Millis, run: TimerRun) -> TimerId {
        self.set_timeout_ordered(ms, u64::MAX, run)
    }

    fn set_timeout_ordered(&self, ms: Millis, order: u64, run: TimerRun) -> TimerId {
        let mut state = self.state();
        state.seq += 1;
        let seq = state.seq;
        let key = (state.now + ms.max(0), state.now, order.min(seq), seq);
        state.queue.insert(key, Entry::Timer(run));
        state.timers.insert(seq, key);
        seq
    }

    fn mark(&self) -> u64 {
        let mut state = self.state();
        state.seq += 1;
        state.seq
    }

    fn clear_timeout(&self, id: TimerId) {
        let mut state = self.state();
        if let Some(key) = state.timers.remove(&id) {
            state.queue.remove(&key);
        }
    }
}

thread_local! {
    static TID: Option<u32> = read_tid();
}

#[cfg(target_os = "linux")]
fn read_tid() -> Option<u32> {
    // SAFETY: gettid takes nothing and can't fail.
    Some(unsafe { libc::gettid() } as u32)
}

#[cfg(not(target_os = "linux"))]
fn read_tid() -> Option<u32> {
    None
}

/// This thread's id as the kernel knows it (Linux), for telling it apart in `/proc`.
pub fn current_tid() -> Option<u32> {
    TID.with(|tid| *tid)
}

/// CPU time this thread has used, in ns (0 where there's no thread CPU clock).
#[cfg(unix)]
pub fn thread_cpu_ns() -> u64 {
    // SAFETY: clock_gettime only writes the struct it's given.
    let time = unsafe {
        let mut time: libc::timespec = std::mem::zeroed();
        if libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) != 0 {
            return 0;
        }
        time
    };
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

#[cfg(not(unix))]
pub fn thread_cpu_ns() -> u64 {
    0
}

/// Whether any thread of this process but `ignore` can run (or waits on the disk).
#[cfg(target_os = "linux")]
fn anyone_runnable(ignore: &HashSet<u32>) -> bool {
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return false;
    };
    for task in tasks.flatten() {
        let Some(tid) = task
            .file_name()
            .to_str()
            .and_then(|t| t.parse::<u32>().ok())
        else {
            continue;
        };
        if ignore.contains(&tid) {
            continue;
        }
        // The first few fields are enough, read into the stack ("/proc/self/task/<tid>/stat").
        let mut path = [0u8; 48];
        let mut at = 0;
        for part in [
            b"/proc/self/task/".as_slice(),
            task.file_name().as_encoded_bytes(),
            b"/stat",
        ] {
            path[at..at + part.len()].copy_from_slice(part);
            at += part.len();
        }
        let Ok(path) = std::str::from_utf8(&path[..at]) else {
            continue;
        };
        let mut buf = [0u8; 160];
        let Ok(read) = std::fs::File::open(path).and_then(|mut f| {
            use std::io::Read;
            f.read(&mut buf)
        }) else {
            continue;
        };
        let stat = &buf[..read];
        // "tid (name) S ...": the name may hold spaces and parentheses, so the state follows the last ')'
        // (a thread's name is at most 15 bytes, so it's within what was read).
        let state = stat
            .iter()
            .rposition(|&b| b == b')')
            .and_then(|at| stat[at + 1..].iter().find(|b| !b.is_ascii_whitespace()));
        if matches!(state, Some(b'R' | b'D')) {
            return true;
        }
    }
    false
}

#[cfg(not(target_os = "linux"))]
fn anyone_runnable(_ignore: &HashSet<u32>) -> bool {
    std::thread::sleep(Duration::from_millis(2));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_and_sleepers_take_their_turns_in_order() {
        let clock = StepClock::new(0);
        let log = Arc::new(Mutex::new(Vec::new()));
        let sleeper = {
            let (clock, log) = (clock.clone(), log.clone());
            std::thread::spawn(move || {
                clock.sleep(1_000);
                log.lock().unwrap().push(format!("slept {}", clock.now()));
                clock.sleep(1_000);
                log.lock().unwrap().push(format!("slept {}", clock.now()));
            })
        };
        clock.advance(0);
        for at in [500, 1_000, 2_500] {
            let (log, c) = (log.clone(), clock.clone());
            clock.set_timeout(
                at,
                Box::new(move || log.lock().unwrap().push(format!("timer {}", c.now()))),
            );
        }
        let gone = clock.set_timeout(700, Box::new(|| panic!("cleared")));
        clock.clear_timeout(gone);
        clock.advance(3_000);
        sleeper.join().unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            [
                "timer 500",
                "slept 1000",
                "timer 1000",
                "slept 2000",
                "timer 2500"
            ]
        );
        assert_eq!(clock.now(), 3_000);
    }

    #[test]
    fn work_started_by_a_timer_finishes_before_the_next_one_fires() {
        let clock = StepClock::new(0);
        let log = Arc::new(Mutex::new(Vec::new()));
        for at in [10, 20] {
            let (log, c) = (log.clone(), clock.clone());
            clock.set_timeout(
                at,
                Box::new(move || {
                    std::thread::spawn(move || {
                        // Work on a thread of its own (never a real sleep: a sleeping thread looks done).
                        let mut x = 0u64;
                        for i in 0..20_000_000u64 {
                            x = std::hint::black_box(x.wrapping_add(i));
                        }
                        log.lock().unwrap().push((c.now(), x > 0));
                    });
                }),
            );
        }
        clock.advance(30);
        assert_eq!(*log.lock().unwrap(), [(10, true), (20, true)]);
    }
}
