//! The feeds' timetable (`src/engine/sync/scheduler.rs`), on the fake clock: per-feed cadence with
//! jitter, per-feed back-off, and a failing or slow feed never delays another.

use edunex_engine::sync::scheduler::{
    FIRST_RETRY_MS, FeedSpec, MAX_BACKOFF_MS, Priority, Scheduler, delay_after,
};
use edunex_engine::{Clock, EngineError, ErrorKind, FakeClock, Millis};
use proptest::prelude::*;
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Log = Arc<Mutex<Vec<(String, Millis)>>>;

fn feed(
    name: &str,
    every: Millis,
    clock: &FakeClock,
    log: &Log,
    outcome: impl Fn() -> Result<(), EngineError> + Send + Sync + 'static,
) -> FeedSpec {
    let (clock, log, label) = (clock.clone(), log.clone(), name.to_string());
    FeedSpec::new(name, every, 0, move || {
        log.lock().unwrap().push((label.clone(), clock.now()));
        outcome()
    })
}

fn runs_of(log: &Log, name: &str) -> Vec<Millis> {
    log.lock()
        .unwrap()
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, at)| *at)
        .collect()
}

/// Lets the fake clock run `ms` in steps, giving the threads a moment at each.
fn play(clock: &FakeClock, ms: Millis, step: Millis) {
    for _ in 0..ms / step {
        clock.advance(step);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn settle() {
    std::thread::sleep(Duration::from_millis(30));
}

#[test]
fn each_feed_keeps_its_own_cadence() {
    let clock = FakeClock::new(0);
    let log: Log = Arc::default();
    let scheduler = Scheduler::new(Arc::new(clock.clone()), |_, _| {}, || 0.5, |_| false);
    scheduler.add(feed("six.schedule", 60_000, &clock, &log, || Ok(())));
    scheduler.add(feed("edunex.tasks", 300_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    settle();
    play(&clock, 600_000, 1_000);
    settle();
    let six = runs_of(&log, "six.schedule");
    let tasks = runs_of(&log, "edunex.tasks");
    assert_eq!(tasks.len(), 3, "{tasks:?}");
    assert!((10..=11).contains(&six.len()), "{six:?}");
    for pair in six.windows(2) {
        assert!((60_000..=61_000).contains(&(pair[1] - pair[0])), "{six:?}");
    }
}

#[test]
fn a_failing_feed_backs_off_alone_and_never_delays_another() {
    let clock = FakeClock::new(0);
    let log: Log = Arc::default();
    let errors = Arc::new(Mutex::new(0));
    let counted = errors.clone();
    let scheduler = Scheduler::new(
        Arc::new(clock.clone()),
        move |_, _| *counted.lock().unwrap() += 1,
        || 0.5,
        |_| false,
    );
    scheduler.add(feed("six.bills", 60_000, &clock, &log, || {
        Err(EngineError::new(ErrorKind::Failed, "SIX answered 500"))
    }));
    scheduler.add(feed("six.schedule", 60_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    settle();
    play(&clock, 20 * 60_000, 1_000);
    settle();
    let failing = runs_of(&log, "six.bills");
    let gaps: Vec<Millis> = failing.windows(2).map(|p| p[1] - p[0]).collect();
    // 30 s, 1, 2, 4, 8 min, then 15 min at most.
    let expected = [30_000, 60_000, 120_000, 240_000, 480_000];
    for (gap, want) in gaps.iter().zip(expected) {
        assert!((want..=want + 1_000).contains(gap), "{gaps:?}");
    }
    assert!(gaps.iter().all(|g| *g <= MAX_BACKOFF_MS + 1_000));
    assert_eq!(*errors.lock().unwrap(), failing.len());
    // The other feed on the same source kept its minute.
    assert!(runs_of(&log, "six.schedule").len() >= 19);
}

#[test]
fn a_slow_feed_holds_up_no_other() {
    let clock = FakeClock::new(0);
    let log: Log = Arc::default();
    let scheduler = Scheduler::new(Arc::new(clock.clone()), |_, _| {}, || 0.5, |_| false);
    let slow_clock = clock.clone();
    scheduler.add(feed("itb.catalog", 3_600_000, &clock, &log, move || {
        slow_clock.sleep(10 * 60_000);
        Ok(())
    }));
    scheduler.add(feed("edunex.tasks", 60_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    settle();
    play(&clock, 5 * 60_000, 1_000);
    settle();
    assert!(runs_of(&log, "edunex.tasks").len() >= 5);
}

#[test]
fn a_feed_whose_data_is_fresh_waits_until_its_due() {
    let clock = FakeClock::new(0);
    let log: Log = Arc::default();
    let scheduler = Scheduler::new(Arc::new(clock.clone()), |_, _| {}, || 0.5, |_| false);
    scheduler.add(feed("six.grades", 3_600_000, &clock, &log, || Ok(())));
    scheduler.start(|spec| {
        if spec.name == "six.grades" {
            120_000
        } else {
            0
        }
    });
    settle();
    assert!(scheduler.is_planned("six.grades"));
    play(&clock, 119_000, 1_000);
    settle();
    assert!(runs_of(&log, "six.grades").is_empty());
    play(&clock, 2_000, 1_000);
    settle();
    assert_eq!(runs_of(&log, "six.grades"), [120_000]);
}

#[test]
fn a_refresh_runs_in_turns_and_waits_for_them() {
    let clock = FakeClock::new(0);
    let log: Log = Arc::default();
    let scheduler = Scheduler::new(Arc::new(clock.clone()), |_, _| {}, || 0.5, |_| false);
    scheduler
        .add(feed("six.records", 86_400_000, &clock, &log, || Ok(())).priority(Priority::Later));
    scheduler.add(feed("six.status", 3_600_000, &clock, &log, || Ok(())).priority(Priority::Now));
    scheduler.add(feed("six.schedule", 60_000, &clock, &log, || Ok(())).priority(Priority::Now));
    scheduler.add(feed("six.bills", 600_000, &clock, &log, || Ok(())));
    scheduler.run_now(|name| name.starts_with("six."));
    let order: Vec<String> = log.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
    // The "now" turn together (most frequent first), then "soon", then "later".
    assert_eq!(&order[2..], ["six.bills", "six.records"]);
    assert!(
        order[..2].contains(&"six.schedule".to_string())
            && order[..2].contains(&"six.status".to_string())
    );
}

#[test]
fn when_a_whole_turn_cant_reach_the_site_the_rest_waits_its_own_schedule() {
    let clock = FakeClock::new(0);
    let log: Log = Arc::default();
    let scheduler = Scheduler::new(
        Arc::new(clock.clone()),
        |_, _| {},
        || 0.5,
        |e| e.unreachable,
    );
    scheduler.add(
        feed("edunex.me", 60_000, &clock, &log, || {
            Err(EngineError::unreachable("Edunex is unreachable"))
        })
        .priority(Priority::Now),
    );
    scheduler.add(feed("edunex.tasks", 300_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    settle();
    assert!(runs_of(&log, "edunex.tasks").is_empty());
    assert!(scheduler.is_planned("edunex.tasks"));
    play(&clock, FIRST_RETRY_MS, 1_000);
    settle();
    assert_eq!(runs_of(&log, "edunex.tasks").len(), 1);
}

proptest! {
    #[test]
    fn delays_keep_to_cadence_and_back_off(every in 1_000i64..86_400_000, jitter in 0i64..600_000, failures in 0u32..40, random in 0.0f64..1.0) {
        let delay = delay_after(every, jitter, failures, random);
        if failures == 0 {
            prop_assert!(delay >= 1_000);
            prop_assert!((delay - every).abs() <= jitter + 1 || delay == 1_000);
        } else {
            let backoff = (FIRST_RETRY_MS << (failures - 1).min(20)).min(MAX_BACKOFF_MS);
            prop_assert!(delay >= backoff && delay <= backoff + jitter / 4 + 1);
            prop_assert!(delay <= MAX_BACKOFF_MS + jitter / 4 + 1);
        }
    }
}
