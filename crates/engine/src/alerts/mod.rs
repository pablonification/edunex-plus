//! Alerts (`src/engine/alerts`): small detectors that look at the datasets they watch and say what the
//! Student should be told, right away when something changed (a new Task) or at a moment (24 hours before a
//! deadline, the minute a Presence window opens); the [`center::AlertCenter`] does the rest (never twice, a
//! silent first sync, grouping, Settings, the history); and the phone, through ntfy ([`phone`]).
//!
//! Everything here is sans-IO: a detector is a pure function of a [`Context`] (the datasets, the settings,
//! the clock's reading), the center is a state machine the engine feeds events and the time, and says what
//! to deliver, store and book. The same JSON as TS, the same ids, the same words keys.

pub mod center;
pub mod data;
pub mod detectors;
pub mod ledger;
pub mod phone;
pub mod shared;

mod academic;
mod attendance;
mod changes;
mod check_in;
mod edunex_feed;
mod feedback;
mod grades;
mod presence;
mod schedule;
mod tasks;

pub use center::{AlertCenter, AlertNotice, Effects};
pub use data::{DataSource, Datasets, MemoryData};
pub use detectors::{DETECTORS, SIX_CLASS_START};
pub use shared::time::{LocalZone, ZoneWall};
pub use tasks::new_task_alert;

use edunex_core::models::{
    AlertCheckIn, AlertKind, AlertText, AlertTextVarsValue, Route, Settings, SourceId,
};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// An alert a detector proposes (`AlertDraft`). Its id is stable: the same event, the same id, every time.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AlertDraft {
    pub id: String,
    pub kind: AlertKind,
    pub source: SourceId,
    pub title: AlertText,
    pub body: Option<AlertText>,
    pub target: Route,
    #[serde(rename = "checkIn", skip_serializing_if = "Option::is_none")]
    pub check_in: Option<AlertCheckIn>,
    /// Delivered the moment it's raised and never grouped (Presence opening, short-window Tasks).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub urgent: Option<bool>,
}

/// An alert tied to a moment: raised at `at`, and not at all once `until` has passed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlannedAlert {
    #[serde(flatten)]
    pub draft: AlertDraft,
    pub at: f64,
    pub until: f64,
}

impl AlertDraft {
    pub fn is_urgent(&self) -> bool {
        self.urgent == Some(true)
    }
}

/// One dataset changed. `previous` is None for its first value after sign-in (the silent baseline).
#[derive(Debug, Clone)]
pub struct Change<'a> {
    pub name: &'a str,
    pub previous: Option<&'a Value>,
    pub next: &'a Value,
}

/// What a detector can read: the current datasets, the Student's settings and the engine's clock.
pub struct Context<'a> {
    pub now: f64,
    pub data: &'a Datasets<'a>,
    pub settings: &'a Settings,
    /// This computer's clock, for times in text ("23:59").
    pub zone: &'a LocalZone,
}

/// A detector: the datasets it watches, and what it says when one changes or what its data plans.
pub struct Detector {
    pub name: &'static str,
    /// It runs, and its plan is redone, whenever one of these changes.
    pub watches: &'static [&'static str],
    pub changed: Option<fn(&Change<'_>, &Context<'_>) -> Vec<AlertDraft>>,
    /// Every alert tied to a moment that the current data implies, past or future.
    pub plan: Option<fn(&Context<'_>) -> Vec<PlannedAlert>>,
}

impl std::fmt::Debug for Detector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Detector")
            .field("name", &self.name)
            .finish()
    }
}

// ------------------------------------------------------------------------ building alert text

/// A placeholder's value (`string | number`).
#[doc(hidden)]
pub enum V {
    S(String),
    N(f64),
}

impl From<&str> for V {
    fn from(s: &str) -> Self {
        V::S(s.to_string())
    }
}
impl From<String> for V {
    fn from(s: String) -> Self {
        V::S(s)
    }
}
impl From<&String> for V {
    fn from(s: &String) -> Self {
        V::S(s.clone())
    }
}
impl From<f64> for V {
    fn from(n: f64) -> Self {
        V::N(n)
    }
}
impl From<usize> for V {
    fn from(n: usize) -> Self {
        V::N(n as f64)
    }
}

/// `{ key, vars }`.
pub(crate) fn text(key: &str, vars: Vec<(&str, V)>) -> AlertText {
    let vars: BTreeMap<String, AlertTextVarsValue> = vars
        .into_iter()
        .map(|(name, value)| {
            let value = match value {
                V::S(s) => AlertTextVarsValue::Str(s),
                V::N(n) => AlertTextVarsValue::Num(n),
            };
            (name.to_string(), value)
        })
        .collect();
    AlertText {
        key: key.to_string(),
        vars: Some(vars),
    }
}

/// `{ key }`, with no placeholders.
pub(crate) fn bare(key: &str) -> AlertText {
    AlertText {
        key: key.to_string(),
        vars: None,
    }
}

/// A placeholder's text as `translate` would write it (`String(value)`).
pub(crate) fn var_text(value: &AlertTextVarsValue) -> String {
    match value {
        AlertTextVarsValue::Str(s) => s.clone(),
        AlertTextVarsValue::Num(n) => edunex_core::json::number_to_string(*n),
    }
}

/// `translate(lang, text.key, text.vars)`.
pub fn translate_text(lang: edunex_core::Lang, text: &AlertText) -> String {
    translate_text_with(edunex_core::Wording::Desktop, lang, text)
}

pub fn translate_text_with(
    wording: edunex_core::Wording,
    lang: edunex_core::Lang,
    text: &AlertText,
) -> String {
    let vars: Vec<(&str, edunex_core::Var)> = text
        .vars
        .iter()
        .flatten()
        .map(|(name, value)| {
            let value = match value {
                AlertTextVarsValue::Str(s) => edunex_core::Var::Str(s.clone()),
                AlertTextVarsValue::Num(n) => edunex_core::Var::Num(*n),
            };
            (name.as_str(), value)
        })
        .collect();
    edunex_core::translate_with(wording, lang, &text.key, &vars)
}

/// `ALERT_GROUP[kind]`: the Settings switch an alert kind falls under.
pub fn alert_group(kind: AlertKind) -> edunex_core::models::AlertGroup {
    use edunex_core::models::AlertGroup as G;
    match kind {
        AlertKind::NewTask => G::NewTask,
        AlertKind::NewMaterial => G::NewMaterial,
        AlertKind::Deadline => G::Deadline,
        AlertKind::PresenceOpen | AlertKind::PresenceClosing => G::Presence,
        AlertKind::TaskEdited | AlertKind::ScheduleChanged | AlertKind::Meeting => G::Changes,
        AlertKind::TaskHandedBack | AlertKind::TaskComment => G::Feedback,
        AlertKind::AttendanceRisk => G::AttendanceRisk,
        AlertKind::Exam => G::Exams,
        AlertKind::Grade => G::Grade,
        AlertKind::Krs => G::Krs,
        AlertKind::Bill => G::Bill,
        AlertKind::Academic => G::Academic,
        AlertKind::ClassSoon => G::ClassSoon,
    }
}

/// A group's name as Settings saves it in `mutedAlerts`.
pub fn group_name(group: edunex_core::models::AlertGroup) -> String {
    match serde_json::to_value(group) {
        Ok(Value::String(s)) => s,
        _ => String::new(),
    }
}
