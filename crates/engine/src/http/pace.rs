//! One line per website (`src/engine/http/pace.ts`). Everything the app reads from a site (SIX's signed-in
//! pages and its public course catalog both live on six.itb.ac.id) waits its turn in the same line, keeps
//! its gap since the last request to that site started, and stops while the site has asked to be left
//! alone (429). A line lets one request through at a time, or a few for a site built for it (Edunex's
//! API: 2, as [`site_limit`] says).
//!
//! The rules live in [`PaceState`], plain data with no threads or clock, so a test can play any
//! interleaving through them; [`Line`] runs them for real threads on a [`Clock`].

use crate::clock::{Clock, Millis};
use crate::errors::EngineError;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};

/// SIX's gap between its pages (`PAGE_GAP_MS` in `six/client.ts`).
pub const SIX_PAGE_GAP_MS: Millis = 2_000;
/// The public catalog's gap (`CATALOG_GAP_MS` in `itb/catalog.ts`).
pub const CATALOG_GAP_MS: Millis = 3_500;
/// How long a site that answered 429 is left alone, at least.
pub const RATE_LIMIT_PAUSE_MS: Millis = 15 * 60_000;
/// The longest a 429's Retry-After keeps SIX alone.
pub const MAX_PAUSE_MS: Millis = 6 * 3_600_000;

/// How many requests a site gets at once (`SITE_LIMITS`): 1 for any but Edunex's API. Never more than 2:
/// the app is one Student's.
pub fn site_limit(host: &str) -> usize {
    if host == "api-edunex.cognisia.id" {
        2
    } else {
        1
    }
}

/// The shortest gap a site keeps between requests (`SITE_GAPS`): the line chooses who goes next only
/// once it's over, so a page asked for meanwhile can still go first.
pub fn site_gap(host: &str) -> Millis {
    if host == "six.itb.ac.id" {
        SIX_PAGE_GAP_MS
    } else {
        0
    }
}

/// How long SIX is left alone after a 429 (`pauseFor` in `six/client.ts`): what Retry-After asks, at
/// least 15 minutes and at most 6 hours.
pub fn pause_for(retry_after: Option<&str>) -> Millis {
    let asked = retry_after
        .and_then(|value| value.trim().parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map_or(0, |seconds| (seconds * 1000.0) as Millis);
    asked.clamp(RATE_LIMIT_PAUSE_MS, MAX_PAUSE_MS)
}

/// Where a request waits: `First`, before everything (what the Student just did, and waits on); `Normal`,
/// in the order asked; `Behind`, after every normal one (SIX's records, and the catalog pages that name the
/// Student's courses); `Background`, after all the others (the rest of the catalog, read for the planner).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    First,
    Normal,
    Behind,
    Background,
}

/// A request in a line.
pub type Ticket = u64;

/// What the line decided: requests that may go now, and when to decide again if a gap holds it.
#[derive(Debug, Default, PartialEq)]
pub struct Decision {
    pub admitted: Vec<Ticket>,
    /// The line holds until then (`holding`'s timer); call [`PaceState::hold_over`] at that moment.
    pub hold_until: Option<Millis>,
}

/// The line's rules, as `Pace` in TS, driven by its caller.
#[derive(Debug)]
pub struct PaceState {
    waiting: Vec<(Ticket, Place)>,
    running: usize,
    last_start: Option<Millis>,
    holding: Option<Millis>,
    /// Until when the site asked to be left alone (ms).
    pub paused_until: Millis,
    limit: usize,
    hold_ms: Millis,
}

impl PaceState {
    pub fn new(limit: usize, hold_ms: Millis) -> Self {
        Self {
            waiting: Vec::new(),
            running: 0,
            last_start: None,
            holding: None,
            paused_until: 0,
            limit,
            hold_ms,
        }
    }

    /// A request joins the line (`turn`); what may go now.
    pub fn join(&mut self, ticket: Ticket, place: Place, now: Millis) -> Decision {
        self.waiting.push((ticket, place));
        self.next(now)
    }

    /// A request that went is done, however it ended.
    pub fn finish(&mut self, now: Millis) -> Decision {
        self.running -= 1;
        self.next(now)
    }

    /// The hold's moment came.
    pub fn hold_over(&mut self, now: Millis) -> Decision {
        self.holding = None;
        self.next(now)
    }

    /// When the hold ends, if the line is holding.
    pub fn holding(&self) -> Option<Millis> {
        self.holding
    }

    fn next(&mut self, now: Millis) -> Decision {
        let mut decision = Decision::default();
        while self.running < self.limit && !self.waiting.is_empty() && self.holding.is_none() {
            let hold = self
                .last_start
                .map_or(Millis::MIN, |last| last + self.hold_ms - now);
            if hold > 0 {
                self.holding = Some(now + hold);
                decision.hold_until = self.holding;
                break;
            }
            let rank = self
                .waiting
                .iter()
                .map(|(_, place)| *place)
                .min()
                .expect("someone waits");
            let at = self
                .waiting
                .iter()
                .position(|(_, place)| *place == rank)
                .expect("that one waits");
            let (ticket, _) = self.waiting.remove(at);
            self.running += 1;
            decision.admitted.push(ticket);
        }
        decision
    }

    /// The site didn't answer at all: every feed's request still waiting is dropped (and fails without
    /// being sent); the Student's own ("first") stay in line.
    pub fn give_up(&mut self) -> Vec<Ticket> {
        let (kept, dropped): (Vec<_>, Vec<_>) = self
            .waiting
            .drain(..)
            .partition(|(_, place)| *place == Place::First);
        self.waiting = kept;
        dropped.into_iter().map(|(ticket, _)| ticket).collect()
    }

    /// How long to wait for `gap_ms` since the last request to the site started (`gap()`'s sleep).
    pub fn gap_wait(&self, gap_ms: Millis, now: Millis) -> Millis {
        self.last_start
            .map_or(0, |last| (last + gap_ms - now).max(0))
    }

    /// Marks a request's start (after its gap), or counts the next gap from now (`touch`: for callers
    /// whose slow answers must never shorten it).
    pub fn touch(&mut self, now: Millis) {
        self.last_start = Some(now);
    }

    pub fn paused(&self, now: Millis) -> bool {
        now < self.paused_until
    }

    /// The site said "too many requests": nobody asks it anything before `until`.
    pub fn pause(&mut self, until: Millis) {
        self.paused_until = self.paused_until.max(until);
    }
}

struct Shared {
    state: PaceState,
    next_ticket: Ticket,
    admitted: HashSet<Ticket>,
    given_up: HashMap<Ticket, EngineError>,
}

/// A site's line for threads: each request blocks in [`Line::turn`] until it may go.
#[derive(Clone)]
pub struct Line {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    clock: Arc<dyn Clock>,
}

impl Line {
    pub fn new(clock: Arc<dyn Clock>, limit: usize, hold_ms: Millis) -> Self {
        let shared = Shared {
            state: PaceState::new(limit, hold_ms),
            next_ticket: 0,
            admitted: HashSet::new(),
            given_up: HashMap::new(),
        };
        Self {
            shared: Arc::new((Mutex::new(shared), Condvar::new())),
            clock,
        }
    }

    /// The line for `host`, with its limit and gap.
    pub fn for_site(clock: Arc<dyn Clock>, host: &str) -> Self {
        Self::new(clock, site_limit(host), site_gap(host))
    }

    fn apply(shared: &mut Shared, decision: Decision, wake: &Condvar) {
        shared.admitted.extend(decision.admitted);
        wake.notify_all();
    }

    /// Runs `work` once the requests before it on this site are done (one at a time, or the site's
    /// limit), in its `place`. Fails without running it if the line gives up on it meanwhile.
    pub fn turn<T>(
        &self,
        place: Place,
        work: impl FnOnce() -> Result<T, EngineError>,
    ) -> Result<T, EngineError> {
        let (lock, wake) = &*self.shared;
        let mut shared = lock.lock().expect("line");
        let ticket = shared.next_ticket;
        shared.next_ticket += 1;
        let decision = shared.state.join(ticket, place, self.clock.now());
        Self::apply(&mut shared, decision, wake);
        loop {
            if shared.admitted.remove(&ticket) {
                break;
            }
            if let Some(error) = shared.given_up.remove(&ticket) {
                return Err(error);
            }
            match shared.state.holding() {
                Some(until) if self.clock.now() >= until => {
                    let decision = shared.state.hold_over(self.clock.now());
                    Self::apply(&mut shared, decision, wake);
                }
                // The gap holds the line: nothing runs (a line holds only below its limit, and only a
                // one-at-a-time line has a gap), so nothing can be admitted before it ends. Sleep on the
                // clock with the line open, so a request that joins meanwhile is in line when it ends, as
                // in TS; on the step clock that's the same order every run.
                Some(until) => {
                    drop(shared);
                    self.clock.sleep_until(until);
                    shared = lock.lock().expect("line");
                }
                None => shared = wake.wait(shared).expect("line"),
            }
        }
        drop(shared);
        let result = work();
        let mut shared = lock.lock().expect("line");
        let decision = shared.state.finish(self.clock.now());
        Self::apply(&mut shared, decision, wake);
        result
    }

    /// Waits until `gap_ms` have passed since the last request to the site started, then marks this
    /// one's start. Called inside [`Line::turn`]'s work.
    pub fn gap(&self, gap_ms: Millis) {
        loop {
            let wait = self
                .shared
                .0
                .lock()
                .expect("line")
                .state
                .gap_wait(gap_ms, self.clock.now());
            if wait <= 0 {
                break;
            }
            self.clock.sleep(wait);
        }
        self.touch();
    }

    pub fn touch(&self) {
        self.shared
            .0
            .lock()
            .expect("line")
            .state
            .touch(self.clock.now());
    }

    pub fn paused(&self) -> bool {
        self.shared
            .0
            .lock()
            .expect("line")
            .state
            .paused(self.clock.now())
    }

    pub fn paused_until(&self) -> Millis {
        self.shared.0.lock().expect("line").state.paused_until
    }

    pub fn pause(&self, until: Millis) {
        self.shared.0.lock().expect("line").state.pause(until);
    }

    /// Fails every feed's waiting request with `error` without sending it; the Student's own stay.
    pub fn give_up(&self, error: EngineError) {
        let (lock, wake) = &*self.shared;
        let mut shared = lock.lock().expect("line");
        for ticket in shared.state.give_up() {
            shared.given_up.insert(ticket, error.clone());
        }
        wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_is_kept_within_a_quarter_hour_and_six_hours() {
        assert_eq!(pause_for(None), RATE_LIMIT_PAUSE_MS);
        assert_eq!(pause_for(Some("")), RATE_LIMIT_PAUSE_MS);
        assert_eq!(pause_for(Some("soon")), RATE_LIMIT_PAUSE_MS);
        assert_eq!(pause_for(Some(" 3600 ")), 3_600_000);
        assert_eq!(pause_for(Some("999999")), MAX_PAUSE_MS);
        assert_eq!(site_limit("api-edunex.cognisia.id"), 2);
        assert_eq!(site_limit("six.itb.ac.id"), 1);
        assert_eq!(site_gap("six.itb.ac.id"), 2_000);
    }
}
