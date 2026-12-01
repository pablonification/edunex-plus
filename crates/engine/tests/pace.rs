//! One line per website (`src/engine/http/pace.rs`), as `test/engine/pace.test.ts` checks it, and the
//! human pace on SIX under any interleaving: no two requests to six.itb.ac.id start less than 2 s apart,
//! the catalog keeps 3.5 s, one request at a time per site (two on Edunex's API), and nothing is sent
//! while a 429 pause holds.
//!
//! The rules are played through a small event simulation on a pretend timeline, as the clients use them:
//! a SIX page asks for its gap and goes; a catalog page asks for its gap and counts the next from its end
//! (`touch`); a 429 pauses the site.

use edunex_engine::http::pace::{
    CATALOG_GAP_MS, Line, PaceState, Place, RATE_LIMIT_PAUSE_MS, SIX_PAGE_GAP_MS, Ticket, site_gap,
    site_limit,
};
use edunex_engine::{Clock, EngineError, ErrorKind, FakeClock, Millis};
use proptest::prelude::*;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A SIX page: its gap since the last start, then the request.
    SixPage,
    /// A public catalog page: its 3.5 s gap, and the next gap counts from its end.
    Catalog,
    /// An Edunex API call: no gap.
    Edunex,
}

#[derive(Debug, Clone)]
struct Job {
    name: String,
    kind: Kind,
    place: Place,
    asked_at: Millis,
    duration: Millis,
    /// The site answers 429.
    too_many: bool,
}

fn job(name: &str, kind: Kind, place: Place, asked_at: Millis, duration: Millis) -> Job {
    Job {
        name: name.into(),
        kind,
        place,
        asked_at,
        duration,
        too_many: false,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Sent {
    name: String,
    kind: Kind,
    start: Millis,
    end: Millis,
    too_many: bool,
}

#[derive(Debug, Default)]
struct Outcome {
    sent: Vec<Sent>,
    /// Refused without a request: the site was paused when its turn came.
    refused: Vec<String>,
    /// Dropped by give_up.
    dropped: Vec<String>,
    most_at_once: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Arrive(usize),
    GapOver(usize),
    End(usize),
    HoldOver,
    GiveUp,
}

/// Plays `jobs` through one site's line on a pretend timeline.
fn simulate(limit: usize, hold: Millis, jobs: &[Job], give_up_at: Option<Millis>) -> Outcome {
    let mut state = PaceState::new(limit, hold);
    let mut queue: BinaryHeap<Reverse<(Millis, u64, Step)>> = BinaryHeap::new();
    let mut seq = 0;
    let mut push = |queue: &mut BinaryHeap<_>, at: Millis, step: Step| {
        seq += 1;
        queue.push(Reverse((at, seq, step)));
    };
    for (i, job) in jobs.iter().enumerate() {
        push(&mut queue, job.asked_at, Step::Arrive(i));
    }
    if let Some(at) = give_up_at {
        push(&mut queue, at, Step::GiveUp);
    }
    let mut out = Outcome::default();
    let mut starts: BTreeMap<usize, Millis> = BTreeMap::new();
    let mut running = 0usize;
    let mut hold_booked: Option<Millis> = None;

    while let Some(Reverse((now, _, step))) = queue.pop() {
        let decision = match step {
            Step::Arrive(i) => state.join(i as Ticket, jobs[i].place, now),
            Step::HoldOver => {
                hold_booked = None;
                state.hold_over(now)
            }
            Step::GapOver(i) => {
                state.touch(now); // gap() marks the start
                starts.insert(i, now);
                running += 1;
                out.most_at_once = out.most_at_once.max(running);
                push(&mut queue, now + jobs[i].duration, Step::End(i));
                continue;
            }
            Step::End(i) => {
                running -= 1;
                let job = &jobs[i];
                out.sent.push(Sent {
                    name: job.name.clone(),
                    kind: job.kind,
                    start: starts[&i],
                    end: now,
                    too_many: job.too_many,
                });
                if job.kind == Kind::Catalog {
                    state.touch(now);
                }
                if job.too_many {
                    state.pause(now + RATE_LIMIT_PAUSE_MS);
                }
                state.finish(now)
            }
            Step::GiveUp => {
                for ticket in state.give_up() {
                    out.dropped.push(jobs[ticket as usize].name.clone());
                }
                continue;
            }
        };
        let mut decisions = vec![decision];
        while let Some(decision) = decisions.pop() {
            if let Some(until) = decision.hold_until
                && hold_booked != Some(until)
            {
                hold_booked = Some(until);
                push(&mut queue, until, Step::HoldOver);
            }
            for ticket in decision.admitted {
                let i = ticket as usize;
                // The client's first look: a paused site is refused without a request, and the line moves on.
                if state.paused(now) {
                    out.refused.push(jobs[i].name.clone());
                    decisions.push(state.finish(now));
                    continue;
                }
                let gap = match jobs[i].kind {
                    Kind::SixPage => SIX_PAGE_GAP_MS,
                    Kind::Catalog => CATALOG_GAP_MS,
                    Kind::Edunex => 0,
                };
                push(&mut queue, now + state.gap_wait(gap, now), Step::GapOver(i));
            }
        }
    }
    out
}

fn names(sent: &[Sent]) -> Vec<String> {
    let mut by_start = sent.to_vec();
    by_start.sort_by_key(|s| s.start);
    by_start.into_iter().map(|s| s.name).collect()
}

// test/engine/pace.test.ts, "a site's line"

#[test]
fn runs_one_request_at_a_time_in_the_order_asked() {
    let jobs = [
        job("a", Kind::Edunex, Place::Normal, 0, 1),
        job("b", Kind::Edunex, Place::Normal, 0, 1),
        job("c", Kind::Edunex, Place::Normal, 0, 1),
    ];
    let out = simulate(1, 0, &jobs, None);
    assert_eq!(names(&out.sent), ["a", "b", "c"]);
    assert_eq!(out.most_at_once, 1);
}

#[test]
fn lets_the_students_pages_go_before_the_background_ones_queued_earlier() {
    let jobs = [
        job("catalog 1", Kind::Edunex, Place::Background, 0, 1),
        job("catalog 2", Kind::Edunex, Place::Background, 0, 1),
        job("catalog 3", Kind::Edunex, Place::Background, 0, 1),
        job("status", Kind::Edunex, Place::Normal, 0, 1),
        job("timetable", Kind::Edunex, Place::Normal, 0, 1),
    ];
    // The first catalog page was already going; then the Student's two, then the rest of the catalog.
    assert_eq!(
        names(&simulate(1, 0, &jobs, None).sent),
        ["catalog 1", "status", "timetable", "catalog 2", "catalog 3"]
    );
}

#[test]
fn lets_two_through_at_once_on_edunex_never_three_the_students_own_first() {
    let limit = site_limit("api-edunex.cognisia.id");
    let jobs = [
        job("a", Kind::Edunex, Place::Normal, 0, 100),
        job("b", Kind::Edunex, Place::Normal, 0, 100),
        job("c", Kind::Edunex, Place::Normal, 0, 100),
        job("d", Kind::Edunex, Place::Normal, 0, 100),
        job("hand-in", Kind::Edunex, Place::First, 0, 100),
    ];
    let out = simulate(limit, 0, &jobs, None);
    assert_eq!(out.most_at_once, 2);
    assert_eq!(names(&out.sent), ["a", "b", "hand-in", "c", "d"]);
}

#[test]
fn chooses_who_goes_next_on_six_once_its_gap_is_over() {
    let jobs = [
        job("status", Kind::SixPage, Place::Normal, 0, 0),
        job("catalog", Kind::SixPage, Place::Behind, 0, 0),
        // The status page said whose it is: today's timetable is asked for while the catalog waits.
        job("timetable", Kind::SixPage, Place::Normal, 500, 0),
    ];
    let out = simulate(1, site_gap("six.itb.ac.id"), &jobs, None);
    let starts: Vec<String> = out
        .sent
        .iter()
        .map(|s| format!("{}@{}", s.name, s.start))
        .collect();
    assert_eq!(starts, ["status@0", "timetable@2000", "catalog@4000"]);
}

// "giving up on a site that didn't answer"

#[test]
fn giving_up_fails_the_feeds_waiting_requests_but_still_sends_the_students_own() {
    let jobs = [
        job("going", Kind::Edunex, Place::Normal, 0, 1_000),
        job("feed", Kind::Edunex, Place::Behind, 0, 1),
        job("hand-in", Kind::Edunex, Place::First, 0, 1),
    ];
    let out = simulate(1, 0, &jobs, Some(10));
    assert_eq!(out.dropped, ["feed"]);
    assert_eq!(names(&out.sent), ["going", "hand-in"]);
}

#[test]
fn a_429_keeps_the_site_alone_for_its_pause() {
    let mut first = job("status", Kind::SixPage, Place::Normal, 0, 300);
    first.too_many = true;
    let jobs = [
        first,
        job("timetable", Kind::SixPage, Place::Normal, 0, 300),
        job(
            "later",
            Kind::SixPage,
            Place::Normal,
            RATE_LIMIT_PAUSE_MS + 400,
            300,
        ),
    ];
    let out = simulate(1, SIX_PAGE_GAP_MS, &jobs, None);
    assert_eq!(out.refused, ["timetable"]);
    assert_eq!(names(&out.sent), ["status", "later"]);
}

// The pace under any interleaving.

fn six_host_job() -> impl Strategy<Value = (u8, Millis, Millis, bool, u8)> {
    (
        0u8..2,
        0..120_000i64,
        0..6_000i64,
        prop::bool::weighted(0.05),
        0u8..4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn six_keeps_its_pace_whatever_the_feeds_ask(raw in prop::collection::vec(six_host_job(), 1..40)) {
        let places = [Place::First, Place::Normal, Place::Behind, Place::Background];
        let jobs: Vec<Job> = raw
            .iter()
            .enumerate()
            .map(|(i, &(kind, asked_at, duration, too_many, place))| Job {
                name: format!("{i}"),
                kind: if kind == 0 { Kind::SixPage } else { Kind::Catalog },
                // The catalog never asks to go first.
                place: if kind == 0 { places[place as usize] } else { places[2 + (place as usize % 2)] },
                asked_at,
                duration,
                too_many,
            })
            .collect();
        let out = simulate(site_limit("six.itb.ac.id"), site_gap("six.itb.ac.id"), &jobs, None);
        prop_assert_eq!(out.sent.len() + out.refused.len(), jobs.len());
        prop_assert!(out.most_at_once <= 1);

        let mut sent = out.sent.clone();
        sent.sort_by_key(|s| s.start);
        for pair in sent.windows(2) {
            let (before, after) = (&pair[0], &pair[1]);
            // One at a time, and never sooner than 2 s after the last start.
            prop_assert!(after.start >= before.end, "{before:?} overlaps {after:?}");
            prop_assert!(after.start - before.start >= SIX_PAGE_GAP_MS, "{before:?} then {after:?}");
            if after.kind == Kind::Catalog {
                prop_assert!(after.start - before.start >= CATALOG_GAP_MS, "catalog too soon: {before:?} then {after:?}");
            }
            if before.kind == Kind::Catalog {
                prop_assert!(after.start - before.end >= SIX_PAGE_GAP_MS, "the gap counts from a catalog page's end: {before:?} then {after:?}");
            }
        }
        let catalog: Vec<&Sent> = sent.iter().filter(|s| s.kind == Kind::Catalog).collect();
        for pair in catalog.windows(2) {
            prop_assert!(pair[1].start - pair[0].end >= CATALOG_GAP_MS, "catalog pages too close: {:?}", pair);
        }
        // Nothing is sent while a 429's pause holds.
        for refusal in sent.iter().filter(|s| s.too_many) {
            // Every other request: a refused one that took no time "starts" at its own pause's first instant.
            for other in sent.iter().filter(|o| o.name != refusal.name) {
                prop_assert!(
                    !(other.start >= refusal.end && other.start < refusal.end + RATE_LIMIT_PAUSE_MS),
                    "{other:?} went during the pause after {refusal:?}"
                );
            }
        }
    }

    #[test]
    fn edunex_never_has_more_than_two_going(raw in prop::collection::vec((0..30_000i64, 0..5_000i64, 0u8..4), 1..40)) {
        let places = [Place::First, Place::Normal, Place::Behind, Place::Background];
        let jobs: Vec<Job> = raw
            .iter()
            .enumerate()
            .map(|(i, &(asked_at, duration, place))| job(&i.to_string(), Kind::Edunex, places[place as usize], asked_at, duration))
            .collect();
        let out = simulate(site_limit("api-edunex.cognisia.id"), site_gap("api-edunex.cognisia.id"), &jobs, None);
        prop_assert_eq!(out.sent.len(), jobs.len());
        prop_assert!(out.most_at_once <= 2);
        // And a request waits only while two are going: it starts at its asking or at someone's end.
        for s in &out.sent {
            let asked = jobs[s.name.parse::<usize>().unwrap()].asked_at;
            prop_assert!(s.start == asked || out.sent.iter().any(|o| o.end == s.start), "{s:?} waited for nothing");
        }
    }
}

// The same rules for real threads, on the fake clock.

#[test]
fn threads_take_turns_and_keep_six_gap_on_the_fake_clock() {
    let clock = FakeClock::new(0);
    let line = Line::for_site(Arc::new(clock.clone()), "six.itb.ac.id");
    let log = Arc::new(Mutex::new(Vec::<(String, Millis, Millis)>::new()));
    let going = Arc::new(Mutex::new(0usize));
    let threads: Vec<_> = (0..4)
        .map(|i| {
            let (line, clock, log, going) =
                (line.clone(), clock.clone(), log.clone(), going.clone());
            std::thread::spawn(move || {
                let place = if i == 3 { Place::First } else { Place::Normal };
                line.turn(place, || {
                    line.gap(SIX_PAGE_GAP_MS);
                    let start = clock.now();
                    *going.lock().unwrap() += 1;
                    assert_eq!(*going.lock().unwrap(), 1, "two requests at once");
                    clock.sleep(700);
                    *going.lock().unwrap() -= 1;
                    log.lock()
                        .unwrap()
                        .push((format!("page {i}"), start, clock.now()));
                    Ok::<_, EngineError>(())
                })
            })
        })
        .collect();
    // Time runs on in small steps until every page went.
    while log.lock().unwrap().len() < 4 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        clock.advance(50);
    }
    for thread in threads {
        thread.join().unwrap().unwrap();
    }
    let mut log = log.lock().unwrap().clone();
    log.sort_by_key(|(_, start, _)| *start);
    for pair in log.windows(2) {
        assert!(pair[1].1 - pair[0].1 >= SIX_PAGE_GAP_MS, "{pair:?}");
        assert!(pair[1].1 >= pair[0].2, "{pair:?}");
    }
}

#[test]
fn a_thread_given_up_on_fails_without_running_its_work() {
    let clock = FakeClock::new(0);
    let line = Line::new(Arc::new(clock.clone()), 1, 0);
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let first = {
        let line = line.clone();
        std::thread::spawn(move || {
            line.turn(Place::Normal, || {
                wait.recv().unwrap();
                Ok::<_, EngineError>(())
            })
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(30));
    let ran = Arc::new(Mutex::new(false));
    let feed = {
        let (line, ran) = (line.clone(), ran.clone());
        std::thread::spawn(move || {
            line.turn(Place::Behind, || {
                *ran.lock().unwrap() = true;
                Ok::<_, EngineError>(())
            })
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(30));
    line.give_up(EngineError::unreachable("Edunex didn't answer in time"));
    release.send(()).unwrap();
    first.join().unwrap().unwrap();
    let error = feed.join().unwrap().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Offline);
    assert!(!*ran.lock().unwrap());
}
