//! The feeds' timetable (`src/engine/sync/scheduler.rs`, ported from `scheduler.ts`), on the step clock:
//! per-feed cadence with jitter, per-feed back-off, turns by priority, and a failing or slow feed never
//! delays another. The step clock lands every run on its exact millisecond, as the TS engine's would.

use edunex_engine::sync::StepClock;
use edunex_engine::sync::scheduler::{
    FIRST_RETRY_MS, FeedSpec, MAX_BACKOFF_MS, Priority, Scheduler, delay_after,
};
use edunex_engine::{Clock, EngineError, ErrorKind, Millis};
use proptest::prelude::*;
use std::sync::{Arc, Mutex};

type Log = Arc<Mutex<Vec<(String, Millis)>>>;

fn feed(
    name: &str,
    every: Millis,
    clock: &StepClock,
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

fn scheduler(clock: &StepClock) -> Scheduler {
    Scheduler::new(Arc::new(clock.clone()), |_, _| {}, || 0.5, |_| false)
}

#[test]
fn starting_runs_every_feed_on_the_clock_not_before() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    scheduler.add(feed("six.schedule", 60_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    assert!(runs_of(&log, "six.schedule").is_empty());
    clock.advance(0);
    assert_eq!(runs_of(&log, "six.schedule"), [0]);
}

#[test]
fn each_feed_keeps_its_own_cadence() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    scheduler.add(feed("six.schedule", 60_000, &clock, &log, || Ok(())));
    scheduler.add(feed("edunex.tasks", 300_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    clock.advance(600_000);
    let minutes: Vec<Millis> = (0..=10).map(|m| m * 60_000).collect();
    assert_eq!(runs_of(&log, "six.schedule"), minutes);
    assert_eq!(runs_of(&log, "edunex.tasks"), [0, 300_000, 600_000]);
}

#[test]
fn a_failing_feed_backs_off_alone_and_never_delays_another() {
    let clock = StepClock::new(0);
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
    clock.advance(40 * 60_000);
    let failing = runs_of(&log, "six.bills");
    let gaps: Vec<Millis> = failing.windows(2).map(|p| p[1] - p[0]).collect();
    // 30 s, 1, 2, 4, 8 min, then 15 min at most.
    assert_eq!(
        gaps,
        [30_000, 60_000, 120_000, 240_000, 480_000, MAX_BACKOFF_MS]
    );
    assert_eq!(*errors.lock().unwrap(), failing.len());
    // The other feed on the same source kept its minute.
    assert_eq!(runs_of(&log, "six.schedule").len(), 41);
}

#[test]
fn a_slow_feed_holds_up_no_other() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    let slow_clock = clock.clone();
    scheduler.add(feed("itb.catalog", 3_600_000, &clock, &log, move || {
        slow_clock.sleep(10 * 60_000);
        Ok(())
    }));
    scheduler.add(feed("edunex.tasks", 60_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    clock.advance(5 * 60_000);
    assert_eq!(runs_of(&log, "edunex.tasks").len(), 6);
}

#[test]
fn a_feed_whose_data_is_fresh_waits_until_its_due() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    scheduler.add(feed("six.grades", 3_600_000, &clock, &log, || Ok(())));
    scheduler.start(|spec| {
        if spec.name == "six.grades" {
            120_000
        } else {
            0
        }
    });
    assert!(scheduler.is_planned("six.grades"));
    clock.advance(119_000);
    assert!(runs_of(&log, "six.grades").is_empty());
    clock.advance(2_000);
    assert_eq!(runs_of(&log, "six.grades"), [120_000]);
}

#[test]
fn a_refresh_runs_in_turns_most_frequent_first_and_waits_for_them() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    scheduler
        .add(feed("six.records", 86_400_000, &clock, &log, || Ok(())).priority(Priority::Later));
    scheduler.add(feed("six.status", 3_600_000, &clock, &log, || Ok(())).priority(Priority::Now));
    scheduler.add(feed("six.schedule", 60_000, &clock, &log, || Ok(())).priority(Priority::Now));
    scheduler.add(feed("six.bills", 600_000, &clock, &log, || Ok(())));
    scheduler.add(feed("edunex.tasks", 300_000, &clock, &log, || Ok(())));
    scheduler.run_now(|name| name.starts_with("six."));
    let order: Vec<String> = log.lock().unwrap().iter().map(|(n, _)| n.clone()).collect();
    assert_eq!(
        order,
        ["six.schedule", "six.status", "six.bills", "six.records"]
    );
}

#[test]
fn a_refresh_waits_for_a_run_already_going_instead_of_starting_another() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = Arc::new(scheduler(&clock));
    let slow = clock.clone();
    scheduler.add(feed("six.status", 3_600_000, &clock, &log, move || {
        slow.sleep(5_000);
        Ok(())
    }));
    scheduler.start(|_| 0);
    clock.advance(1_000);
    let refresh = {
        let scheduler = scheduler.clone();
        std::thread::spawn(move || scheduler.run_now(|_| true))
    };
    clock.advance(1_000);
    assert!(!refresh.is_finished());
    clock.advance(4_000);
    refresh.join().unwrap();
    assert_eq!(runs_of(&log, "six.status"), [0]);
}

#[test]
fn a_feed_added_while_running_waits_its_cadence_and_replaces_the_old_one() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    scheduler.start(|_| 0);
    clock.advance(1_000);
    scheduler.add(feed("six.status", 10_000, &clock, &log, || Ok(())));
    scheduler.add(feed("six.status", 20_000, &clock, &log, || Ok(())));
    clock.advance(30_000);
    assert_eq!(runs_of(&log, "six.status"), [21_000]);
}

#[test]
fn a_feed_removed_while_it_runs_isnt_planned_again() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    let slow = clock.clone();
    scheduler.add(feed("six.status", 10_000, &clock, &log, move || {
        slow.sleep(1_000);
        Ok(())
    }));
    scheduler.start(|_| 0);
    clock.advance(500);
    scheduler.remove("six.status");
    clock.advance(60_000);
    assert_eq!(runs_of(&log, "six.status"), [0]);
    assert!(!scheduler.is_planned("six.status"));
}

#[test]
fn stopping_plans_nothing_more() {
    let clock = StepClock::new(0);
    let log: Log = Arc::default();
    let scheduler = scheduler(&clock);
    scheduler.add(feed("six.status", 10_000, &clock, &log, || Ok(())));
    scheduler.start(|_| 0);
    clock.advance(15_000);
    scheduler.stop();
    clock.advance(60_000);
    assert_eq!(runs_of(&log, "six.status"), [0, 10_000]);
}

#[test]
fn when_a_whole_turn_cant_reach_the_site_the_rest_waits_its_own_schedule() {
    let clock = StepClock::new(0);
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
    clock.advance(0);
    assert!(runs_of(&log, "edunex.tasks").is_empty());
    assert!(scheduler.is_planned("edunex.tasks"));
    clock.advance(FIRST_RETRY_MS);
    assert_eq!(runs_of(&log, "edunex.tasks"), [FIRST_RETRY_MS]);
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
