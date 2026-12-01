//! Alerts on the Student's phone, through ntfy (`alerts/phone.ts`): the laptop posts to a topic only the
//! Student's phone listens to. Every alert the center delivers goes there too, and planned ones are booked
//! ahead with ntfy's scheduled delivery, so they arrive with the laptop closed. Rules, as TS:
//! - only what changed is posted (ntfy.sh takes 250 messages a day per address);
//! - a booking's sequence id comes from its alert's id: posting again replaces it, DELETE cancels it;
//! - a booked alert the laptop raises itself isn't sent twice;
//! - a booking for something the Student does ends with a phone-only line ("Abaikan kalau sudah …");
//! - one more booking warns when the laptop hasn't read Edunex for a day;
//! - in quiet hours, what can wait is held until they end; Presence and urgent alerts come at their time;
//! - what fails waits (longer each time) and goes on a later round.
//!
//! Blocking and single-threaded: the engine calls [`PhoneChannel::round`] (on a thread of its own) whenever
//! a call says one is due. Requests go out through [`TransportNtfy`], the engine's transport, so the write
//! wall stands between them and the real ntfy.sh.

use super::center::AlertNotice;
use super::shared::records::edunex_task_url;
use super::shared::time::{DAY, HOUR, LocalZone, MINUTE, ZoneWall, clock_time, date_vars, fields};
use super::{PlannedAlert, alert_group, translate_text_with};
use crate::http::transport::{Method, Request, Transport};
use edunex_core::digest::sha256_base64url;
use edunex_core::json::{number_to_string, stringify};
use edunex_core::models::{
    AlertCheckIn, AlertGroup, AlertKind, AlertText, Course, LogLevel, QuietHours, Route,
};
use edunex_core::{Lang, Var, Wording, translate_with};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;

/// ntfy's public server.
pub const NTFY_HOST: &str = "ntfy.sh";

/// One message as ntfy's JSON publishing takes it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NtfyMessage {
    pub topic: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// 3 is ntfy's default, 4 high.
    pub priority: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub click: Option<String>,
    pub sequence_id: String,
    /// Delivered then (a unix time, in seconds), not now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delay: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NtfyRequest {
    Post(NtfyMessage),
    Delete { topic: String, sequence_id: String },
}

/// No answer at all (offline, refused by the write wall, timed out).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoAnswer;

/// Sends one request to ntfy and says its HTTP status.
pub trait Ntfy: Send + Sync {
    fn send(&self, request: &NtfyRequest) -> Result<u16, NoAnswer>;
}

/// ntfy through the engine's transport (`src/desktop/ntfy.ts`): POST `https://ntfy.sh/` with the message as
/// JSON, DELETE `https://ntfy.sh/<topic>/<sequence id>`. `base` is `https://ntfy.sh` in the app.
pub struct TransportNtfy {
    pub transport: Arc<dyn Transport>,
    pub base: String,
}

const NTFY_TIMEOUT_MS: u64 = 15_000;

impl TransportNtfy {
    pub fn new(transport: Arc<dyn Transport>) -> Self {
        Self {
            transport,
            base: format!("https://{NTFY_HOST}"),
        }
    }

    pub fn request_of(&self, request: &NtfyRequest) -> Request {
        let mut out = match request {
            NtfyRequest::Post(message) => Request::new(Method::Post, format!("{}/", self.base))
                .header("content-type", "application/json")
                .body(
                    edunex_core::json::to_string(message)
                        .unwrap_or_default()
                        .into_bytes(),
                ),
            NtfyRequest::Delete { topic, sequence_id } => Request::new(
                Method::Delete,
                format!(
                    "{}/{}/{}",
                    self.base,
                    encode_component(topic),
                    encode_component(sequence_id)
                ),
            ),
        };
        out.timeout_ms = Some(NTFY_TIMEOUT_MS);
        out
    }
}

impl Ntfy for TransportNtfy {
    fn send(&self, request: &NtfyRequest) -> Result<u16, NoAnswer> {
        // What fails is reported without its details: the address carries the topic.
        self.transport
            .request(&self.request_of(request))
            .map(|r| r.status)
            .map_err(|_| NoAnswer)
    }
}

/// `encodeURIComponent`.
pub fn encode_component(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Where the phone's topic is kept: beside the sign-in sessions, in the OS keychain (the engine's vault).
pub trait PhoneVault: Send + Sync {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&self, key: &str, value: &str);
    fn delete(&self, key: &str);
}

/// Why the last message didn't get to ntfy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PhoneProblem {
    Offline,
    Busy,
}

/// `PhoneLink`: what Settings shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum PhoneLink {
    Linked {
        connected: bool,
        topic: String,
        link: String,
        problem: Option<PhoneProblem>,
    },
    Unlinked {
        connected: bool,
    },
}

const HORIZON: f64 = 3.0 * DAY - 2.0 * HOUR;
const LEAD: f64 = 2.0 * MINUTE;
const WATCHDOG_AFTER: f64 = DAY;
const WATCHDOG_EVERY: f64 = HOUR;
pub const WATCHDOG: &str = "ep-watchdog";
const ROUND: usize = 40;
const BOOKED_LIMIT: usize = 300;
const OUTBOX_TTL: f64 = 3.0 * HOUR;
const OUTBOX_LIMIT: usize = 20;
const MESSAGE_BYTES: usize = 3_500;
const TITLE_BYTES: usize = 250;
const VAULT_KEY: &str = "phone.ntfy";

fn backoff(problem: PhoneProblem) -> (f64, f64) {
    match problem {
        PhoneProblem::Offline => (MINUTE, 30.0 * MINUTE),
        PhoneProblem::Busy => (15.0 * MINUTE, 4.0 * HOUR),
    }
}

/// ntfy's topics and sequence ids: letters, digits, "-" and "_", up to 64.
fn is_name(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Booking {
    pub seq: String,
    pub at: f64,
    pub until: f64,
    pub hash: String,
    #[serde(rename = "raisedAt", skip_serializing_if = "Option::is_none")]
    pub raised_at: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watchdog {
    pub at: f64,
    #[serde(rename = "bookedAt")]
    pub booked_at: f64,
}

/// What's kept in the vault: the topic, what's booked (by alert id, in booking order), the warning.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub topic: String,
    pub booked: Vec<(String, Booking)>,
    pub watchdog: Option<Watchdog>,
}

impl Saved {
    fn booked(&self, id: &str) -> Option<&Booking> {
        self.booked.iter().find(|(k, _)| k == id).map(|(_, b)| b)
    }
    fn set_booked(&mut self, id: &str, booking: Booking) {
        match self.booked.iter_mut().find(|(k, _)| k == id) {
            Some(slot) => slot.1 = booking,
            None => self.booked.push((id.to_string(), booking)),
        }
    }
    fn unbook(&mut self, id: &str) {
        self.booked.retain(|(k, _)| k != id);
    }

    /// The vault's text (`JSON.stringify(saved)`).
    pub fn to_text(&self) -> String {
        let booked: Map<String, Value> = self
            .booked
            .iter()
            .map(|(id, b)| (id.clone(), serde_json::to_value(b).unwrap_or(Value::Null)))
            .collect();
        stringify(&json!({
            "format": 1,
            "topic": self.topic,
            "booked": booked,
            "watchdog": self.watchdog,
        }))
    }

    /// The vault's text read back, checked as TS's schema checks it; None for anything else.
    pub fn from_text(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        if value.get("format")?.as_f64()? != 1.0 {
            return None;
        }
        let topic = value.get("topic")?.as_str()?.to_string();
        if !is_name(&topic) {
            return None;
        }
        let booked_in = value.get("booked")?.as_object()?;
        if booked_in.len() > BOOKED_LIMIT {
            return None;
        }
        let mut booked = Vec::new();
        for (id, b) in booked_in {
            let booking: Booking = serde_json::from_value(b.clone()).ok()?;
            if id.chars().count() > 500
                || !is_name(&booking.seq)
                || booking.hash.chars().count() > 64
            {
                return None;
            }
            booked.push((id.clone(), booking));
        }
        let watchdog = match value.get("watchdog")? {
            Value::Null => None,
            w => Some(serde_json::from_value(w.clone()).ok()?),
        };
        Some(Self {
            topic,
            booked,
            watchdog,
        })
    }
}

/// When the quiet hours `at` falls in end, on this computer's clock; None when it isn't in them or
/// they're off. From 22 to 6 they cross midnight.
pub fn quiet_until(zone: &LocalZone, at: f64, quiet: Option<&QuietHours>) -> Option<f64> {
    let quiet = quiet.filter(|q| q.start != q.end)?;
    let wall = zone.wall(at);
    let hour = fields(wall).3;
    let inside = if quiet.start < quiet.end {
        hour >= quiet.start && hour < quiet.end
    } else {
        hour >= quiet.start || hour < quiet.end
    };
    if !inside {
        return None;
    }
    let midnight = (wall / DAY).floor() * DAY;
    let mut end = zone.moment(midnight + quiet.end as f64 * HOUR);
    // In the evening part of hours across midnight: they end tomorrow.
    if end <= at {
        end = zone.moment(midnight + DAY + quiet.end as f64 * HOUR);
    }
    Some(end)
}

/// Presence opening or closing and a class about to start never wait for quiet hours to end.
fn on_time(kind: AlertKind) -> bool {
    matches!(
        kind,
        AlertKind::PresenceOpen | AlertKind::PresenceClosing | AlertKind::ClassSoon
    )
}

fn can_wait(kind: AlertKind, urgent: bool) -> bool {
    !urgent && !on_time(kind)
}

/// When a planned alert reaches the phone: when quiet hours end if it can wait and still matters then.
pub fn phone_time(zone: &LocalZone, planned: &PlannedAlert, quiet: Option<&QuietHours>) -> f64 {
    let end = if can_wait(planned.draft.kind, planned.draft.is_urgent()) {
        quiet_until(zone, planned.at, quiet)
    } else {
        None
    };
    match end {
        Some(end) if end < planned.until => end,
        _ => planned.at,
    }
}

const TOPIC_LETTERS: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";

/// A new topic, short enough to type on an iPhone: "ep-" and three groups of four from `random` bytes.
pub fn new_topic(random: &mut dyn FnMut(&mut [u8])) -> String {
    loop {
        let mut bytes = [0u8; 24];
        random(&mut bytes);
        // 248 is a multiple of 31: every letter as likely.
        let chars: Vec<u8> = bytes
            .iter()
            .copied()
            .filter(|b| *b < 248)
            .take(12)
            .collect();
        if chars.len() < 12 {
            continue;
        }
        let code: String = chars
            .iter()
            .map(|b| TOPIC_LETTERS[(*b as usize) % TOPIC_LETTERS.len()] as char)
            .collect();
        return format!("ep-{}-{}-{}", &code[..4], &code[4..8], &code[8..]);
    }
}

/// The link the Android app subscribes from.
pub fn subscribe_link(topic: &str) -> String {
    format!(
        "ntfy://{NTFY_HOST}/{topic}?display={}",
        encode_component("Edunex Plus")
    )
}

fn short_digest(text: &str) -> String {
    sha256_base64url(text)[..22].to_string()
}

/// A stable sequence id for an alert id, in the characters ntfy takes.
pub fn sequence_id(id: &str) -> String {
    format!("ep-{}", short_digest(id))
}

/// At most `bytes` of UTF-8, cut between characters.
fn clip(text: &str, bytes: usize) -> String {
    if text.len() <= bytes {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        used += c.len_utf8();
        if used > bytes - 3 {
            break;
        }
        out.push(c);
    }
    format!("{out}…")
}

/// The Edunex page a tap opens: a Task's, or a course's.
pub fn click_url(target: &Route, courses: &[Course]) -> Option<String> {
    match target {
        Route::Task { task_id } => Some(edunex_task_url(*task_id)),
        Route::Course { code, .. } => courses
            .iter()
            .find(|c| c.code == *code)
            .map(|c| edunex_core::links::edunex_course_url(c.edunex.course_id)),
        _ => None,
    }
}

/// What a phone message is made from: a notice, or a planned alert.
pub struct PhoneAlert<'a> {
    pub id: &'a str,
    pub kind: AlertKind,
    pub title: &'a AlertText,
    pub body: Option<&'a AlertText>,
    pub target: &'a Route,
    pub check_in: Option<&'a AlertCheckIn>,
    pub urgent: bool,
}

impl<'a> From<&'a AlertNotice> for PhoneAlert<'a> {
    fn from(n: &'a AlertNotice) -> Self {
        Self {
            id: &n.id,
            kind: n.kind,
            title: &n.title,
            body: n.body.as_ref(),
            target: &n.target,
            check_in: n.check_in.as_ref(),
            urgent: n.urgent == Some(true),
        }
    }
}

impl<'a> From<&'a PlannedAlert> for PhoneAlert<'a> {
    fn from(p: &'a PlannedAlert) -> Self {
        Self {
            id: &p.draft.id,
            kind: p.draft.kind,
            title: &p.draft.title,
            body: p.draft.body.as_ref(),
            target: &p.draft.target,
            check_in: p.draft.check_in.as_ref(),
            urgent: p.draft.is_urgent(),
        }
    }
}

/// A message without its topic (`Omit<NtfyMessage, "topic">`), its fields in the order TS writes them.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub sequence_id: String,
    pub title: Option<String>,
    pub message: String,
    pub priority: u8,
    pub click: Option<String>,
    pub delay: Option<String>,
}

impl Message {
    fn with_topic(&self, topic: &str, delay: Option<String>) -> NtfyMessage {
        NtfyMessage {
            topic: topic.to_string(),
            message: self.message.clone(),
            title: self.title.clone(),
            priority: self.priority,
            click: self.click.clone(),
            sequence_id: self.sequence_id.clone(),
            delay: delay.or_else(|| self.delay.clone()),
        }
    }

    /// `JSON.stringify(message)`, keys in TS's order.
    fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("sequence_id".into(), json!(self.sequence_id));
        if let Some(title) = &self.title {
            out.insert("title".into(), json!(title));
        }
        out.insert("message".into(), json!(self.message));
        out.insert("priority".into(), json!(self.priority));
        if let Some(click) = &self.click {
            out.insert("click".into(), json!(click));
        }
        if let Some(delay) = &self.delay {
            out.insert("delay".into(), json!(delay));
        }
        Value::Object(out)
    }
}

/// A booked alert's last line on the phone, by group: what the Student may have done since.
fn footnote(group: AlertGroup) -> Option<&'static str> {
    match group {
        AlertGroup::Deadline => Some("phone.footnote.deadline"),
        AlertGroup::Presence => Some("phone.footnote.presence"),
        _ => None,
    }
}

/// An alert as a phone message, in the Student's language. `ahead`: booked before its time.
pub fn phone_message(
    alert: &PhoneAlert<'_>,
    lang: Lang,
    wording: Wording,
    ahead: bool,
    courses: &[Course],
) -> Message {
    let words = |part: &AlertText| translate_text_with(wording, lang, part);
    let foot = if ahead {
        footnote(alert_group(alert.kind))
    } else {
        None
    };
    let lines: Vec<String> = alert
        .body
        .map(words)
        .into_iter()
        .chain(foot.map(|key| translate_with(wording, lang, key, &[])))
        .collect();
    let click = alert
        .check_in
        .map(|c| c.url.clone())
        .or_else(|| click_url(alert.target, courses));
    Message {
        sequence_id: sequence_id(alert.id),
        title: (!lines.is_empty()).then(|| clip(&words(alert.title), TITLE_BYTES)),
        message: clip(
            &if lines.is_empty() {
                words(alert.title)
            } else {
                lines.join("\n")
            },
            MESSAGE_BYTES,
        ),
        priority: if alert.urgent || alert.kind == AlertKind::PresenceOpen {
            4
        } else {
            3
        },
        click,
        delay: None,
    }
}

fn delay(at: f64) -> String {
    number_to_string((at / 1000.0).floor())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Ok,
    Refused,
    Later,
}

/// Where the phone channel's own log lines go.
pub type PhoneLog = Arc<dyn Fn(LogLevel, &str) + Send + Sync>;

/// What the phone channel needs from the engine.
pub struct PhoneDeps {
    /// The way out to ntfy. Without one, no phone can be linked.
    pub ntfy: Option<Arc<dyn Ntfy>>,
    pub vault: Arc<dyn PhoneVault>,
    /// A new topic.
    pub new_topic: Arc<dyn Fn() -> String + Send + Sync>,
    pub zone: LocalZone,
    pub wording: Wording,
    /// What didn't go through, for the app's own log: never the topic or the message.
    pub log: PhoneLog,
}

/// What each call is given: the time, the Student's language and quiet hours, this term's courses.
pub struct PhoneNow<'a> {
    pub now: f64,
    pub lang: Lang,
    pub quiet: Option<&'a QuietHours>,
    pub courses: &'a [Course],
}

struct Waiting {
    id: String,
    message: Message,
    until: f64,
    hold_until: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PhoneError {
    /// This app can't send to a phone, or no phone is linked (`Rejected`).
    Rejected(&'static str),
}

pub struct PhoneChannel {
    deps: PhoneDeps,
    saved: Option<Saved>,
    /// None until the first replan: what's booked stays as it is until there's a plan to compare it with.
    upcoming: Option<Vec<PlannedAlert>>,
    /// The last good read of Edunex. None: not known yet; Some(None): signed out of Edunex.
    last_check: Option<Option<f64>>,
    problem: Option<PhoneProblem>,
    failures: u32,
    retry_at: f64,
    outbox: Vec<Waiting>,
    /// Bookings ntfy turned down (not for being busy), by alert id: not asked again until they change.
    refused: HashMap<String, String>,
    /// A round is due.
    kicked: bool,
}

/// One round's budget: ntfy.sh takes a burst, then one every 5 seconds; the rest waits.
struct Round {
    turns: usize,
    over: bool,
}

impl PhoneChannel {
    pub fn new(deps: PhoneDeps) -> Self {
        Self {
            deps,
            saved: None,
            upcoming: None,
            last_check: None,
            problem: None,
            failures: 0,
            retry_at: 0.0,
            outbox: Vec::new(),
            refused: HashMap::new(),
            kicked: false,
        }
    }

    /// Reads the vault; unreadable is not linked.
    pub fn load(&mut self) {
        self.saved = self
            .deps
            .vault
            .get(VAULT_KEY)
            .and_then(|text| Saved::from_text(&text));
    }

    pub fn saved(&self) -> Option<&Saved> {
        self.saved.as_ref()
    }

    pub fn link(&self) -> PhoneLink {
        match &self.saved {
            Some(saved) => PhoneLink::Linked {
                connected: true,
                topic: saved.topic.clone(),
                link: subscribe_link(&saved.topic),
                problem: self.problem,
            },
            None => PhoneLink::Unlinked { connected: false },
        }
    }

    /// Whether a round is due (the engine runs [`PhoneChannel::round`] then).
    pub fn round_due(&self) -> bool {
        self.kicked && self.saved.is_some() && self.deps.ntfy.is_some()
    }

    fn kick(&mut self) {
        if self.saved.is_some() && self.deps.ntfy.is_some() {
            self.kicked = true;
        }
    }

    /// Makes a topic (or keeps the one there is) and books what's coming.
    pub fn connect(&mut self) -> Result<PhoneLink, PhoneError> {
        if self.deps.ntfy.is_none() {
            return Err(PhoneError::Rejected("This app can't send to a phone"));
        }
        if self.saved.is_none() {
            let topic = (self.deps.new_topic)();
            if !is_name(&topic) {
                return Err(PhoneError::Rejected("Not a topic"));
            }
            self.saved = Some(Saved {
                topic,
                booked: Vec::new(),
                watchdog: None,
            });
            self.clear_failures();
            self.save();
            self.kick();
        }
        Ok(self.link())
    }

    /// A sample message, now, whatever the wait after a failure: the Student asked for it.
    pub fn test(&mut self, at: &PhoneNow<'_>) -> Result<PhoneLink, PhoneError> {
        let Some(topic) = self.saved.as_ref().map(|s| s.topic.clone()) else {
            return Err(PhoneError::Rejected("No phone is linked"));
        };
        let wording = self.deps.wording;
        let message = NtfyMessage {
            topic,
            sequence_id: "ep-test".into(),
            title: Some(translate_with(wording, at.lang, "phone.message.test", &[])),
            message: translate_with(wording, at.lang, "phone.message.testBody", &[]),
            priority: 3,
            click: None,
            delay: None,
        };
        if self.request(&NtfyRequest::Post(message), at.now) == Outcome::Ok {
            self.kick();
        }
        Ok(self.link())
    }

    /// Cancels everything still booked, then forgets the topic. `false`: ntfy couldn't be reached.
    pub fn disconnect(&mut self, now: f64) -> bool {
        let Some(saved) = self.saved.take() else {
            return true;
        };
        self.outbox.clear();
        self.refused.clear();
        self.kicked = false;
        self.deps.vault.delete(VAULT_KEY);
        let mut waiting: Vec<String> = saved
            .booked
            .iter()
            .filter(|(_, b)| b.at > now)
            .map(|(_, b)| b.seq.clone())
            .collect();
        if saved.watchdog.as_ref().is_some_and(|w| w.at > now) {
            waiting.push(WATCHDOG.into());
        }
        let mut cancelled = true;
        for sequence_id in waiting {
            let request = NtfyRequest::Delete {
                topic: saved.topic.clone(),
                sequence_id,
            };
            if self.request(&request, now) == Outcome::Later {
                cancelled = false;
            }
        }
        self.clear_failures();
        cancelled
    }

    /// The center's planned alerts still to come, at every replan.
    pub fn set_upcoming(&mut self, planned: Vec<PlannedAlert>) {
        self.upcoming = Some(planned);
        self.kick();
    }

    /// Edunex was read (`Some(at)`), or signed out of (`None`).
    pub fn checked(&mut self, at: Option<f64>) {
        self.last_check = Some(at);
        self.kick();
    }

    /// An alert reached the Student on this computer: on the phone too, unless every alert in it was booked
    /// ahead. In quiet hours, what can wait is booked for when they end (not a deadline reminder).
    pub fn deliver(&mut self, notice: &AlertNotice, at: &PhoneNow<'_>) {
        let Some(saved) = &self.saved else { return };
        if !notice.ids.is_empty() && notice.ids.iter().all(|id| saved.booked(id).is_some()) {
            return;
        }
        let urgent = notice.urgent == Some(true);
        let hold_until = if can_wait(notice.kind, urgent) && notice.kind != AlertKind::Deadline {
            quiet_until(&self.deps.zone, at.now, at.quiet)
        } else {
            None
        };
        let message = phone_message(
            &PhoneAlert::from(notice),
            at.lang,
            self.deps.wording,
            false,
            at.courses,
        );
        self.outbox.push(Waiting {
            id: notice.id.clone(),
            message,
            until: at.now + OUTBOX_TTL,
            hold_until,
        });
        if self.outbox.len() > OUTBOX_LIMIT {
            self.outbox.drain(..self.outbox.len() - OUTBOX_LIMIT);
        }
        self.kick();
    }

    /// Runs rounds until none is due: sends what waited, books ahead, keeps the warning booked.
    pub fn run(&mut self, at: &PhoneNow<'_>) {
        while self.round_due() {
            self.kicked = false;
            self.round(at);
        }
    }

    /// One round. Saves what's booked once, at the end.
    pub fn round(&mut self, at: &PhoneNow<'_>) {
        let now = at.now;
        let Some(mut saved) = self.saved.take() else {
            return;
        };
        if now < self.retry_at {
            self.saved = Some(saved);
            return;
        }
        let mut round = Round {
            turns: ROUND,
            over: false,
        };
        let mut changed = false;
        self.outbox.retain(|w| w.until > now);
        let mut finished = true;
        while !self.outbox.is_empty() {
            let first = &self.outbox[0];
            // Held until quiet hours end, unless they ended while it waited to get through.
            let held = first.hold_until.filter(|h| h - now >= LEAD);
            let message = first.message.with_topic(&saved.topic, held.map(delay));
            let (id, seq) = (first.id.clone(), first.message.sequence_id.clone());
            let Some(outcome) = self.send(&mut round, &NtfyRequest::Post(message), now) else {
                finished = false;
                break;
            };
            self.outbox.remove(0);
            // Kept with the bookings, so unlinking cancels it too.
            if let Some(held) = held
                && outcome == Outcome::Ok
                && saved.booked.len() < BOOKED_LIMIT
            {
                saved.set_booked(
                    &id,
                    Booking {
                        seq,
                        at: held,
                        until: held,
                        hash: String::new(),
                        raised_at: Some(now),
                    },
                );
                changed = true;
            }
        }
        if finished {
            if let Some(plan) = self.upcoming.clone() {
                let (booked_changed, done) = self.book(&mut saved, &plan, at, &mut round);
                changed |= booked_changed;
                finished = done;
            }
            if finished && self.keep_watch(&mut saved, at, &mut round) {
                changed = true;
            }
        }
        self.saved = Some(saved);
        if changed {
            self.save();
        }
    }

    fn send(&mut self, round: &mut Round, request: &NtfyRequest, now: f64) -> Option<Outcome> {
        if round.over || round.turns == 0 {
            return None;
        }
        round.turns -= 1;
        let outcome = self.request(request, now);
        if outcome == Outcome::Later {
            round.over = true;
            return None;
        }
        Some(outcome)
    }

    /// Cancels what left the plan and books what's new or changed: (changed, the round went on to the end).
    fn book(
        &mut self,
        saved: &mut Saved,
        plan: &[PlannedAlert],
        at: &PhoneNow<'_>,
        round: &mut Round,
    ) -> (bool, bool) {
        let now = at.now;
        let wording = self.deps.wording;
        struct Wanted {
            id: String,
            until: f64,
            planned_at: f64,
            at: f64,
            message: Message,
            hash: String,
        }
        let mut wanted: Vec<Wanted> = Vec::new();
        for planned in plan {
            let when = phone_time(&self.deps.zone, planned, at.quiet);
            let mut message = phone_message(
                &PhoneAlert::from(planned),
                at.lang,
                wording,
                true,
                at.courses,
            );
            message.delay = Some(delay(when));
            let mut hashed = Map::new();
            hashed.insert(
                "lang".into(),
                serde_json::to_value(at.lang).unwrap_or(Value::Null),
            );
            hashed.insert("message".into(), message.json());
            let hash = short_digest(&stringify(&Value::Object(hashed)));
            let entry = Wanted {
                id: planned.draft.id.clone(),
                until: planned.until,
                planned_at: planned.at,
                at: when,
                message,
                hash,
            };
            // A Map by id: the last plan of an id wins, in its first place.
            match wanted.iter_mut().find(|w| w.id == entry.id) {
                Some(slot) => *slot = entry,
                None => wanted.push(entry),
            }
        }
        let bookable = |at: f64| at - now >= LEAD && at - now <= HORIZON;
        let mut changed = false;

        for (id, booking) in saved.booked.clone() {
            // Over: forgotten. Delivered already: kept until then, so the laptop doesn't send it again.
            if booking.until <= now {
                saved.unbook(&id);
                changed = true;
                continue;
            }
            if booking.at <= now || booking.raised_at.is_some_and(|r| r <= now) {
                continue;
            }
            if let Some(next) = wanted.iter().find(|w| w.id == id)
                && (next.hash == booking.hash || bookable(next.at))
            {
                continue;
            }
            // Gone from the plan, or changed too close to its time to book again.
            let request = NtfyRequest::Delete {
                topic: saved.topic.clone(),
                sequence_id: booking.seq.clone(),
            };
            if self.send(round, &request, now).is_none() {
                return (changed, false);
            }
            saved.unbook(&id);
            changed = true;
        }

        let mut due: Vec<&Wanted> = wanted.iter().filter(|w| bookable(w.at)).collect();
        due.sort_by(|a, b| a.at.partial_cmp(&b.at).unwrap_or(std::cmp::Ordering::Equal));
        for w in due {
            let booked = saved.booked(&w.id);
            if booked.is_some_and(|b| b.hash == w.hash) || self.refused.get(&w.id) == Some(&w.hash)
            {
                continue;
            }
            if booked.is_none() && saved.booked.len() >= BOOKED_LIMIT {
                break;
            }
            // Changed: posted again under the same sequence id, which replaces the one waiting.
            let request = NtfyRequest::Post(w.message.with_topic(&saved.topic, None));
            let Some(outcome) = self.send(round, &request, now) else {
                return (changed, false);
            };
            if outcome == Outcome::Refused {
                self.refused.insert(w.id.clone(), w.hash.clone());
            } else {
                saved.set_booked(
                    &w.id,
                    Booking {
                        seq: w.message.sequence_id.clone(),
                        at: w.at,
                        until: w.until,
                        hash: w.hash.clone(),
                        raised_at: (w.at != w.planned_at).then_some(w.planned_at),
                    },
                );
                changed = true;
            }
        }
        (changed, true)
    }

    /// Books the "laptop hasn't checked" warning a day after the last good read; cancels it once signed
    /// out of Edunex. True when it changed.
    fn keep_watch(&mut self, saved: &mut Saved, at: &PhoneNow<'_>, round: &mut Round) -> bool {
        let now = at.now;
        let Some(check) = self.last_check else {
            return false;
        };
        let Some(check) = check else {
            let Some(booked) = saved.watchdog.clone() else {
                return false;
            };
            if booked.at > now {
                let request = NtfyRequest::Delete {
                    topic: saved.topic.clone(),
                    sequence_id: WATCHDOG.into(),
                };
                if self.send(round, &request, now) != Some(Outcome::Ok) {
                    return false;
                }
            }
            saved.watchdog = None;
            return true;
        };
        let when = quiet_until(&self.deps.zone, check + WATCHDOG_AFTER, at.quiet)
            .unwrap_or(check + WATCHDOG_AFTER);
        let booked = saved.watchdog.clone();
        if when - now < LEAD || booked.as_ref().is_some_and(|b| b.at == when) {
            return false;
        }
        // Edunex is read every few minutes: the warning moves at most once an hour, unless it already went off.
        if booked
            .as_ref()
            .is_some_and(|b| b.at > now && now - b.booked_at < WATCHDOG_EVERY)
        {
            return false;
        }
        let wording = self.deps.wording;
        let (date_id, date_en) = date_vars(&self.deps.zone, check);
        let message = NtfyMessage {
            topic: saved.topic.clone(),
            sequence_id: WATCHDOG.into(),
            title: Some(translate_with(wording, at.lang, "phone.watchdog", &[])),
            message: translate_with(
                wording,
                at.lang,
                "phone.watchdogBody",
                &[
                    ("dateId", Var::Str(date_id)),
                    ("dateEn", Var::Str(date_en)),
                    ("time", Var::Str(clock_time(&self.deps.zone, check))),
                ],
            ),
            priority: 3,
            click: None,
            delay: Some(delay(when)),
        };
        if self.send(round, &NtfyRequest::Post(message), now) != Some(Outcome::Ok) {
            return false;
        }
        saved.watchdog = Some(Watchdog {
            at: when,
            booked_at: now,
        });
        true
    }

    /// One request. A failure says why and makes the next round wait, longer each time.
    fn request(&mut self, request: &NtfyRequest, now: f64) -> Outcome {
        let Some(ntfy) = self.deps.ntfy.clone() else {
            return self.failed(PhoneProblem::Offline, now);
        };
        let status = match ntfy.send(request) {
            Ok(status) => status,
            Err(NoAnswer) => return self.failed(PhoneProblem::Offline, now),
        };
        if status == 429 || status >= 500 {
            return self.failed(PhoneProblem::Busy, now);
        }
        // Already gone (delivered, or cancelled before) is as good as cancelled.
        let delete = matches!(request, NtfyRequest::Delete { .. });
        if status >= 400 && !(delete && status == 404) {
            let method = if delete { "DELETE" } else { "POST" };
            (self.deps.log)(
                LogLevel::Warn,
                &format!("ntfy refused a {method} ({status})"),
            );
            return Outcome::Refused;
        }
        self.clear_failures();
        Outcome::Ok
    }

    fn failed(&mut self, problem: PhoneProblem, now: f64) -> Outcome {
        (self.deps.log)(
            LogLevel::Warn,
            if problem == PhoneProblem::Offline {
                "ntfy didn't answer"
            } else {
                "ntfy is busy"
            },
        );
        self.problem = Some(problem);
        self.failures += 1;
        let (first, most) = backoff(problem);
        self.retry_at = now + most.min(first * 2f64.powi(self.failures as i32 - 1));
        Outcome::Later
    }

    fn clear_failures(&mut self) {
        self.problem = None;
        self.failures = 0;
        self.retry_at = 0.0;
    }

    fn save(&self) {
        if let Some(saved) = &self.saved {
            self.deps.vault.set(VAULT_KEY, &saved.to_text());
        }
    }
}
