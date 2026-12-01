//! The alert center (`alerts/center.ts`): runs the detectors whenever a dataset they watch changes, raises
//! time-based alerts on the engine's clock (re-planned when the data changes), and decides what reaches the
//! Student:
//! - never twice: every raised id goes into the seen-ledger, kept on disk;
//! - the first value after sign-in is silent: what's already there counts as seen;
//! - a burst is grouped into one notification per kind ("8 new Tasks"); urgent alerts go out at once, alone;
//! - a group turned off in Settings sends no notification but still lands in the history ("app.alerts");
//! - planned alerts still to come are handed on at every replan, for the phone to book ahead.
//!
//! Sans-IO: the engine hands every call the datasets, the settings and the time, and gets back [`Effects`]
//! (what to show, what to store, what to book); its timers are the center's [`AlertCenter::next_wake`],
//! after which the engine calls [`AlertCenter::tick`]. Only the seen-ledger's own file is written here.

use super::data::{DataSource, Datasets};
use super::ledger::SeenLedger;
use super::shared::time::{DAY, LocalZone, WIB};
use super::{
    AlertDraft, Change, Context, Detector, PlannedAlert, alert_group, group_name, text, var_text,
};
use crate::store::Storage;
use edunex_core::models::{
    Alert, AlertCheckIn, AlertHistory, AlertKind, AlertText, LogLevel, Route, Settings, SourceId,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Alerts that aren't urgent wait this long for others to group with.
pub const GROUP_WINDOW: f64 = 20_000.0;
/// How often the plan is checked again anyway (time passes, the computer slept).
pub const HEARTBEAT: f64 = 5.0 * 60_000.0;
/// A detector's plan is worked out again at least this often, and when the WIB day turns.
const PLAN_TTL: f64 = 60.0 * 60_000.0;
const HISTORY_LIMIT: usize = 200;

fn wib_day_index(ms: f64) -> f64 {
    ((ms + WIB) / DAY).floor()
}

/// What goes out as one OS notification: a single alert, or a burst of one kind (`count` > 1).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlertNotice {
    pub id: String,
    pub kind: AlertKind,
    pub source: SourceId,
    pub title: AlertText,
    pub body: Option<AlertText>,
    pub target: Route,
    #[serde(rename = "checkIn", skip_serializing_if = "Option::is_none")]
    pub check_in: Option<AlertCheckIn>,
    pub count: usize,
    /// The alerts it covers: its own id, or every one in the burst.
    pub ids: Vec<String>,
    /// Went out the moment it was raised, alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub urgent: Option<bool>,
}

/// What one call asks of the engine, in this order: forget the phone's bookings and remove the history (a
/// reset), store the history, show the notices, hand the plan to the phone.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Effects {
    /// Signing out of everything, or another Student: what the phone booked ahead goes too.
    pub forget_phone: bool,
    /// Remove "app.alerts" (before storing `history`, if both).
    pub remove_history: bool,
    /// The new "app.alerts".
    pub history: Option<AlertHistory>,
    /// What to show, in order (the phone's copy too).
    pub notices: Vec<AlertNotice>,
    /// The planned alerts still to come, for the phone to book (the last replan's).
    pub upcoming: Option<Vec<PlannedAlert>>,
    /// For the app's own log.
    pub log: Vec<(LogLevel, String)>,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        *self == Effects::default()
    }

    fn history_mut(&mut self, data: &Datasets<'_>) -> &mut AlertHistory {
        if self.history.is_none() {
            let base = if self.remove_history {
                None
            } else {
                data.alerts().cloned()
            };
            self.history = Some(base.unwrap_or(AlertHistory {
                items: Vec::new(),
                read_at: 0.0,
            }));
        }
        self.history.as_mut().expect("just set")
    }

    /// Another call's effects after these.
    pub fn then(&mut self, next: Effects) {
        self.forget_phone |= next.forget_phone;
        if next.remove_history {
            self.remove_history = true;
            self.history = None;
        }
        if next.history.is_some() {
            self.history = next.history;
        }
        self.notices.extend(next.notices);
        if next.upcoming.is_some() {
            self.upcoming = next.upcoming;
        }
        self.log.extend(next.log);
    }
}

/// A detector's plan as last worked out, and what it was worked out from.
struct CachedPlan {
    items: Vec<PlannedAlert>,
    at: f64,
    settings: Settings,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Timer {
    Flush,
    Replan,
}

/// What each call is given: the datasets as they are now, the Student's settings, the time.
pub struct Now<'a> {
    pub data: &'a dyn DataSource,
    pub settings: &'a Settings,
    pub now: f64,
}

pub struct AlertCenter {
    detectors: Vec<&'static Detector>,
    watched: HashSet<&'static str>,
    storage: Arc<dyn Storage>,
    zone: LocalZone,
    ledger: SeenLedger,
    /// Plans change only with their data, the settings or the day: the 5-minute check reuses them.
    plans: HashMap<usize, CachedPlan>,
    /// The last value of every watched dataset, to diff the next one against.
    last: HashMap<String, Value>,
    last_nim: Option<String>,
    pending: Vec<Alert>,
    /// Timers on the engine's clock: (when, order made, what).
    timers: Vec<(f64, u64, Timer)>,
    made: u64,
    running: bool,
    /// Detectors whose datasets had their first read while stopped: the first replan keeps them silent.
    baseline_while_stopped: HashSet<usize>,
}

impl AlertCenter {
    pub fn new(
        detectors: Vec<&'static Detector>,
        storage: Arc<dyn Storage>,
        zone: LocalZone,
    ) -> Self {
        let watched = detectors
            .iter()
            .flat_map(|d| d.watches.iter().copied())
            .collect();
        Self {
            detectors,
            watched,
            storage,
            zone,
            ledger: SeenLedger::default(),
            plans: HashMap::new(),
            last: HashMap::new(),
            last_nim: None,
            pending: Vec::new(),
            timers: Vec::new(),
            made: 0,
            running: false,
            baseline_while_stopped: HashSet::new(),
        }
    }

    /// Reads the ledger, and takes what's stored now as the baseline (call once the datasets are loaded).
    pub fn load(&mut self, data: &dyn DataSource) {
        self.ledger = SeenLedger::load(self.storage.as_ref());
        for name in &self.watched {
            if let Some(value) = data.value(name) {
                self.last.insert(name.to_string(), value);
            }
        }
        self.last_nim = data
            .value("edunex.account")
            .and_then(|a| a.get("nim").and_then(Value::as_str).map(str::to_string));
    }

    pub fn start(&mut self, at: &Now<'_>) -> Effects {
        self.running = true;
        let silent = std::mem::take(&mut self.baseline_while_stopped);
        let mut effects = Effects::default();
        self.replan(at, Some(&silent), &mut effects);
        effects
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.timers.clear();
    }

    /// When the engine should call [`AlertCenter::tick`] next.
    pub fn next_wake(&self) -> Option<f64> {
        self.timers.iter().map(|t| t.0).reduce(f64::min)
    }

    /// The time moved on: every timer due by `at.now` runs, in order.
    pub fn tick(&mut self, at: &Now<'_>) -> Effects {
        let mut effects = Effects::default();
        loop {
            let due = self
                .timers
                .iter()
                .enumerate()
                .filter(|(_, t)| t.0 <= at.now)
                .min_by(|(_, a), (_, b)| {
                    a.0.partial_cmp(&b.0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                        .then(a.1.cmp(&b.1))
                })
                .map(|(i, t)| (i, t.2));
            let Some((i, timer)) = due else { break };
            self.timers.remove(i);
            match timer {
                Timer::Flush => self.flush(at.now, &mut effects),
                Timer::Replan => self.replan(at, None, &mut effects),
            }
        }
        effects
    }

    /// Works the plans out again now rather than at the next check; nothing while stopped.
    pub fn plan_now(&mut self, at: &Now<'_>) -> Effects {
        let mut effects = Effects::default();
        self.replan(at, None, &mut effects);
        effects
    }

    /// Sends the alerts waiting to be grouped now (a phone's sync with the app closed is about to stop).
    pub fn flush_now(&mut self, now: f64) -> Effects {
        let mut effects = Effects::default();
        self.flush(now, &mut effects);
        effects
    }

    /// A dataset was stored with a new value.
    pub fn observe(&mut self, name: &str, next: &Value, at: &Now<'_>) -> Effects {
        let mut effects = Effects::default();
        if name == "edunex.account" {
            // Another Student signed in on this computer: the last one's alerts go.
            let nim = next.get("nim").and_then(Value::as_str).map(str::to_string);
            if self.last_nim.is_some() && nim != self.last_nim {
                self.reset_into(&mut effects);
            }
            self.last_nim = nim;
        }
        if !self.watched.contains(name) {
            return effects;
        }
        self.touched(name);
        let previous = self.last.insert(name.to_string(), next.clone());
        let baseline = previous.is_none();
        let data = Datasets::new(at.data);
        let ctx = Context {
            now: at.now,
            data: &data,
            settings: at.settings,
            zone: &self.zone,
        };
        let change = Change {
            name,
            previous: previous.as_ref(),
            next,
        };
        let watching: Vec<usize> = (0..self.detectors.len())
            .filter(|&i| self.detectors[i].watches.contains(&name))
            .collect();
        let mut proposed = Vec::new();
        for &i in &watching {
            proposed.push(
                self.detectors[i]
                    .changed
                    .map(|f| f(&change, &ctx))
                    .unwrap_or_default(),
            );
        }
        for drafts in proposed {
            self.accept(drafts, baseline, at, &data, &mut effects);
        }
        if baseline && !self.running {
            self.baseline_while_stopped.extend(watching.iter().copied());
        }
        let silent: HashSet<usize> = watching.into_iter().collect();
        self.replan(at, baseline.then_some(&silent), &mut effects);
        effects
    }

    /// A dataset was removed (signed out of its source).
    pub fn observe_removed(&mut self, name: &str) {
        self.last.remove(name);
        self.touched(name);
    }

    /// A dataset was read from its source, changed or not: plans built on it are worked out again.
    pub fn touched(&mut self, name: &str) {
        let detectors = &self.detectors;
        self.plans
            .retain(|&i, _| !detectors[i].watches.contains(&name));
    }

    pub fn mark_read(&mut self, at: &Now<'_>) -> Effects {
        let mut effects = Effects::default();
        let data = Datasets::new(at.data);
        effects.history_mut(&data).read_at = at.now;
        effects
    }

    /// Signing out of everything, or another Student: forget every alert and what was seen.
    pub fn reset(&mut self) -> Effects {
        let mut effects = Effects::default();
        self.reset_into(&mut effects);
        effects
    }

    fn reset_into(&mut self, effects: &mut Effects) {
        self.pending.clear();
        self.baseline_while_stopped.clear();
        self.plans.clear();
        self.last_nim = None;
        if let Err(error) = self.ledger.clear(self.storage.as_ref()) {
            effects
                .log
                .push((LogLevel::Error, format!("saving failed: {error}")));
        }
        effects.remove_history = true;
        effects.history = None;
        effects.forget_phone = true;
    }

    fn set_timer(&mut self, at: f64, timer: Timer) {
        self.made += 1;
        self.timers.push((at, self.made, timer));
    }

    fn muted(&self, kind: AlertKind, settings: &Settings) -> bool {
        let group = group_name(alert_group(kind));
        settings.muted_alerts.contains(&group)
    }

    /// Takes in what detectors proposed. `silent`: a first sync, so it only counts as seen. An id already
    /// waiting to go out is replaced by the newer version.
    fn accept(
        &mut self,
        drafts: Vec<AlertDraft>,
        silent: bool,
        at: &Now<'_>,
        data: &Datasets<'_>,
        effects: &mut Effects,
    ) {
        let now = at.now;
        let mut raised: Vec<Alert> = Vec::new();
        let any = !drafts.is_empty();
        for draft in drafts {
            let urgent = draft.is_urgent();
            let alert = Alert {
                id: draft.id,
                kind: draft.kind,
                source: draft.source,
                at: now,
                title: draft.title,
                body: draft.body,
                target: draft.target,
                check_in: draft.check_in,
            };
            if self.ledger.has(&alert.id) {
                let waiting = self.pending.iter().position(|p| p.id == alert.id);
                let Some(waiting) = waiting.filter(|_| !silent) else {
                    continue;
                };
                raised.push(alert.clone());
                if urgent {
                    self.pending.remove(waiting);
                    self.deliver(&[alert], true, now, effects);
                } else {
                    self.pending[waiting] = alert;
                }
                continue;
            }
            self.ledger.add(&alert.id, now);
            if silent {
                continue;
            }
            raised.push(alert.clone());
            if self.muted(alert.kind, at.settings) {
                continue;
            }
            if urgent {
                self.deliver(&[alert], true, now, effects);
            } else {
                self.pending.push(alert);
            }
        }
        if !self.pending.is_empty() && !self.timers.iter().any(|t| t.2 == Timer::Flush) {
            self.set_timer(now + GROUP_WINDOW, Timer::Flush);
        }
        if any && let Err(error) = self.ledger.save(self.storage.as_ref()) {
            effects
                .log
                .push((LogLevel::Error, format!("saving failed: {error}")));
        }
        if !raised.is_empty() {
            let ids: HashSet<String> = raised.iter().map(|a| a.id.clone()).collect();
            let history = effects.history_mut(data);
            raised.reverse();
            raised.extend(
                history
                    .items
                    .drain(..)
                    .filter(|item| !ids.contains(&item.id)),
            );
            raised.truncate(HISTORY_LIMIT);
            history.items = raised;
        }
    }

    /// Sends what waited, one notification per kind.
    fn flush(&mut self, now: f64, effects: &mut Effects) {
        self.timers.retain(|t| t.2 != Timer::Flush);
        let waiting = std::mem::take(&mut self.pending);
        let mut kinds: Vec<AlertKind> = Vec::new();
        for alert in &waiting {
            if !kinds.contains(&alert.kind) {
                kinds.push(alert.kind);
            }
        }
        // A burst's id carries the time it went out.
        for kind in kinds {
            let group: Vec<Alert> = waiting.iter().filter(|a| a.kind == kind).cloned().collect();
            self.deliver(&group, false, now, effects);
        }
    }

    fn deliver(&self, alerts: &[Alert], urgent: bool, now: f64, effects: &mut Effects) {
        let Some(first) = alerts.first() else { return };
        let mut notice = if alerts.len() == 1 {
            AlertNotice {
                id: first.id.clone(),
                kind: first.kind,
                source: first.source,
                title: first.title.clone(),
                body: first.body.clone(),
                target: first.target.clone(),
                check_in: first.check_in.clone(),
                count: 1,
                ids: vec![first.id.clone()],
                urgent: None,
            }
        } else {
            grouped(alerts, now)
        };
        if urgent {
            notice.urgent = Some(true);
        }
        effects.notices.push(notice);
    }

    /// Raises the time-based alerts that are due and sets timers for the ones coming soon.
    fn replan(&mut self, at: &Now<'_>, silent_for: Option<&HashSet<usize>>, effects: &mut Effects) {
        self.timers.retain(|t| t.2 != Timer::Replan);
        if !self.running {
            return;
        }
        let now = at.now;
        let data = Datasets::new(at.data);
        let mut upcoming: Vec<PlannedAlert> = Vec::new();
        for i in 0..self.detectors.len() {
            let detector = self.detectors[i];
            let Some(plan) = detector.plan else { continue };
            let cached = self.plans.get(&i).filter(|c| {
                c.settings == *at.settings
                    && now - c.at < PLAN_TTL
                    && wib_day_index(c.at) == wib_day_index(now)
            });
            let items = match cached {
                Some(c) => c.items.clone(),
                None => {
                    let ctx = Context {
                        now,
                        data: &data,
                        settings: at.settings,
                        zone: &self.zone,
                    };
                    let items = plan(&ctx);
                    self.plans.insert(
                        i,
                        CachedPlan {
                            items: items.clone(),
                            at: now,
                            settings: at.settings.clone(),
                        },
                    );
                    items
                }
            };
            let mut due: Vec<AlertDraft> = Vec::new();
            for planned in items {
                if self.ledger.has(&planned.draft.id) || now >= planned.until {
                    continue;
                }
                if planned.at <= now {
                    due.push(planned.draft);
                    continue;
                }
                if planned.at - now <= HEARTBEAT {
                    self.set_timer(planned.at, Timer::Replan);
                }
                if !self.muted(planned.draft.kind, at.settings) {
                    upcoming.push(planned);
                }
            }
            // A watched dataset already stored but not yet announced is a first sync too.
            let unseen = detector
                .watches
                .iter()
                .any(|name| !self.last.contains_key(*name) && at.data.value(name).is_some());
            if !due.is_empty() {
                let silent = unseen || silent_for.is_some_and(|s| s.contains(&i));
                self.accept(due, silent, at, &data, effects);
            }
        }
        self.set_timer(now + HEARTBEAT, Timer::Replan);
        effects.upcoming = Some(upcoming);
    }
}

/// `GROUP_TITLE`.
fn group_title(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::NewTask => "alert.group.newTask",
        AlertKind::NewMaterial => "alert.group.newMaterial",
        AlertKind::Deadline => "alert.group.deadline",
        AlertKind::Grade => "alert.group.grade",
        _ => "alert.group.other",
    }
}

/// One notification for a burst of one kind: "8 new Tasks", naming the first few.
fn grouped(alerts: &[Alert], now: f64) -> AlertNotice {
    let first = &alerts[0];
    let kind = first.kind;
    let names: Vec<String> = alerts
        .iter()
        .filter_map(|a| {
            let title = a
                .body
                .as_ref()
                .and_then(|b| b.vars.as_ref())
                .and_then(|v| v.get("title"));
            title
                .or_else(|| a.title.vars.as_ref().and_then(|v| v.get("course")))
                .map(var_text)
        })
        .collect();
    let body = if names.len() > 3 {
        text(
            "alert.group.more",
            vec![
                ("list", names[..3].join(", ").into()),
                ("count", (names.len() - 3).into()),
            ],
        )
    } else {
        text("alert.plain", vec![("title", names.join(", ").into())])
    };
    let same_target = alerts.iter().all(|a| a.target == first.target);
    let target = if same_target {
        first.target.clone()
    } else if matches!(kind, AlertKind::NewTask | AlertKind::Deadline) {
        Route::Tasks { show: None }
    } else {
        Route::Home {}
    };
    AlertNotice {
        id: format!(
            "group:{}:{}",
            group_name_of(kind),
            edunex_core::json::number_to_string(now)
        ),
        kind,
        source: first.source,
        title: text(group_title(kind), vec![("count", alerts.len().into())]),
        body: Some(body),
        target,
        check_in: None,
        count: alerts.len(),
        ids: alerts.iter().map(|a| a.id.clone()).collect(),
        urgent: None,
    }
}

/// An alert kind as JSON names it ("newTask").
fn group_name_of(kind: AlertKind) -> String {
    match serde_json::to_value(kind) {
        Ok(Value::String(s)) => s,
        _ => String::new(),
    }
}
