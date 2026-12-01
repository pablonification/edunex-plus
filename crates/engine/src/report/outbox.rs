//! Problem reports on their way to the maintainer's relay (`report/outbox.ts`, ADR 0014): "Kirim langsung",
//! and those that go by themselves when the Student said so. Each problem goes once, known by its signature
//! (its feed, its kind, its checks with every number a "9"), and only that signature's hash and when it went
//! are kept on disk. It goes again only once it went away and came back, a week or more after it went.
//! Nothing goes while the app can't reach anything, and a relay that didn't answer is tried again later.
//!
//! It also keeps what the window shows ("app.reports"): what was sent, and the problem the app is asking about.
//!
//! Blocking, one call at a time (the engine holds it behind a lock and runs [`Outbox::tick`] at
//! [`Outbox::next_wake`], on a thread of its own: a post can take seconds).

use super::kept::{Kept, KeptKind};
use super::relay::{Envelope, NoteAnswer, Posted, Refusal, Relay, post_note, post_report};
use crate::alerts::shared::digest::sha256_hex;
use crate::errors::{EngineError, ErrorKind};
use crate::store::Storage;
use edunex_core::models::{
    LogLevel, ProblemReport, ReportAsking, ReportProblemKind, ReportSending, ReportsState,
    SentReport, SentReportHow, Settings,
};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const LEDGER: &str = "reports-sent.json";
const SEND_AGAIN_AFTER: f64 = 7.0 * 24.0 * 3_600_000.0;
const RETRY_AFTER: [f64; 3] = [5.0 * 60_000.0, 15.0 * 60_000.0, 60.0 * 60_000.0];
const MAX_LISTED: usize = 20;

/// A problem as it's known when deciding whether it went already.
pub fn signature_of(feed: &str, kind: KeptKind, check: &str, whys: &[&str]) -> String {
    let mut checks: Vec<String> = match kind {
        KeptKind::Changed => vec![check.to_string()],
        KeptKind::Skipped => {
            let mut unique: Vec<String> = Vec::new();
            for why in whys {
                if !unique.iter().any(|u| u == why) {
                    unique.push(why.to_string());
                }
            }
            unique.sort_by(|a, b| edunex_core::json::js_cmp(a, b));
            unique
        }
    };
    static DIGITS: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"[0-9]+").unwrap());
    for check in &mut checks {
        *check = DIGITS.replace_all(check, "9").into_owned();
    }
    let kind = if kind == KeptKind::Changed {
        "changed"
    } else {
        "skipped"
    };
    let text = [feed.to_string(), kind.to_string()]
        .into_iter()
        .chain(checks)
        .collect::<Vec<_>>()
        .join("\n");
    sha256_hex(&text)[..32].to_string()
}

pub fn signature(kept: &Kept) -> String {
    let whys: Vec<&str> = kept.rows.iter().map(|r| r.why.as_str()).collect();
    signature_of(&kept.feed, kept.kind, &kept.check, &whys)
}

/// What the outbox needs from the engine.
pub trait OutboxDeps: Send + Sync {
    fn now(&self) -> f64;
    fn settings(&self) -> Settings;
    /// The computer's system, as a report names it.
    fn os(&self) -> String;
    /// What's kept for a feed now.
    fn kept_for(&self, feed: &str) -> Option<Kept>;
    /// The report about one feed's problem, built and scrubbed as "Laporkan masalah" builds it.
    fn build(&self, feed: &str) -> ProblemReport;
    fn get(&self) -> Option<ReportsState>;
    fn set(&self, state: ReportsState);
    /// False while every source the Student is signed in to gets no answer.
    fn online(&self) -> bool;
    fn log(&self, level: LogLevel, message: &str);
}

#[derive(Debug, Default, Clone, PartialEq)]
struct Ledger {
    sent: BTreeMap<String, f64>,
    asked: BTreeMap<String, f64>,
    gone: BTreeMap<String, f64>,
}

/// What "Kirim langsung" got.
#[derive(Debug, Clone, PartialEq)]
pub enum Sent {
    Filed {
        id: String,
        issue: Option<edunex_core::models::ReportIssue>,
        duplicate: bool,
    },
    Stored,
    Busy,
    Failed,
    TooBig,
    Personal,
}

/// `reportSendingOf`: "ask" until the Student says otherwise.
fn sending(settings: &Settings) -> ReportSending {
    settings.report_sending.unwrap_or(ReportSending::Ask)
}

fn lang_word(settings: &Settings) -> edunex_core::models::Lang {
    settings.lang
}

pub struct Outbox {
    deps: Arc<dyn OutboxDeps>,
    storage: Arc<dyn Storage>,
    relay: Option<Relay>,
    ledger: Ledger,
    /// Feeds whose problem goes by itself next, in the order they came.
    due: Vec<String>,
    /// When the next send is due; None: nothing waits.
    timer: Option<f64>,
    failures: usize,
    /// The story token of each report sent this session, by its id at the relay.
    tokens: HashMap<String, String>,
}

impl Outbox {
    pub fn new(deps: Arc<dyn OutboxDeps>, storage: Arc<dyn Storage>, relay: Option<Relay>) -> Self {
        Self {
            deps,
            storage,
            relay,
            ledger: Ledger::default(),
            due: Vec::new(),
            timer: None,
            failures: 0,
            tokens: HashMap::new(),
        }
    }

    /// Whether reports can go to a relay at all.
    pub fn on(&self) -> bool {
        self.relay.is_some()
    }

    /// Reads the ledger; the question asked before the app last quit is gone with its pages.
    pub fn load(&mut self) {
        let times = |value: Option<&Value>| -> BTreeMap<String, f64> {
            value
                .and_then(Value::as_object)
                .map(|o| {
                    o.iter()
                        .filter(|(k, _)| {
                            k.len() == 32
                                && k.bytes()
                                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                        })
                        .filter_map(|(k, v)| {
                            v.as_f64()
                                .filter(|_| v.is_number())
                                .map(|at| (k.clone(), at))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        if let Ok(Some(text)) = self.storage.read(LEDGER)
            && let Ok(saved) = serde_json::from_str::<Value>(&text)
            && saved.get("format").and_then(Value::as_f64) == Some(1.0)
        {
            self.ledger = Ledger {
                sent: times(saved.get("sent")),
                asked: times(saved.get("asked")),
                gone: times(saved.get("gone")),
            };
        }
        if self.deps.get().is_some_and(|s| s.asking.is_some()) {
            self.update(|s| s.asking = None);
        }
    }

    pub fn stop(&mut self) {
        self.timer = None;
    }

    /// When the engine should call [`Outbox::tick`].
    pub fn next_wake(&self) -> Option<f64> {
        self.timer
    }

    /// A read kept a problem (again): send it, or ask about it, as the Student said.
    pub fn on_kept(&mut self, kept: &Kept) {
        if !self.on() {
            return;
        }
        let settings = self.deps.settings();
        let choice = sending(&settings);
        if choice == ReportSending::Never {
            return;
        }
        let signature = signature(kept);
        if self.held(Held::Sent, &signature) {
            return;
        }
        if choice == ReportSending::Auto {
            self.add_due(&kept.feed);
            self.soon(false);
            return;
        }
        let first = settings.report_asked != Some(true);
        if self.held(Held::Asked, &signature)
            || (first && self.deps.get().is_some_and(|s| s.asking.is_some()))
        {
            return;
        }
        let now = self.deps.now();
        self.ledger.asked.insert(signature, now);
        self.save_ledger();
        let asking = ReportAsking {
            feed: kept.feed.clone(),
            kind: if kept.kind == KeptKind::Changed {
                ReportProblemKind::Changed
            } else {
                ReportProblemKind::Skipped
            },
            rows_left_out: kept.rows.len() as i64,
            datasets: kept.datasets.clone(),
            first,
            at: now,
        };
        self.update(|s| s.asking = Some(asking));
    }

    /// A feed's problem is no more: its page read well (`read_well`), or its source signed out.
    pub fn on_forgotten(&mut self, kept: &Kept, read_well: bool) {
        self.due.retain(|f| *f != kept.feed);
        if read_well {
            self.ledger.gone.insert(signature(kept), self.deps.now());
            self.save_ledger();
        }
        if self
            .deps
            .get()
            .and_then(|s| s.asking)
            .is_some_and(|a| a.feed == kept.feed)
        {
            self.update(|s| s.asking = None);
        }
    }

    /// The Student's choice changed. Answering the question with "auto" sends the problem it was about.
    pub fn chose(&mut self, choice: ReportSending) {
        if !self.on() {
            return;
        }
        let Some(asking) = self.deps.get().and_then(|s| s.asking) else {
            return;
        };
        self.update(|s| s.asking = None);
        let kept = self.deps.kept_for(&asking.feed);
        if choice == ReportSending::Auto
            && kept.is_some_and(|k| !self.held(Held::Sent, &signature(&k)))
        {
            self.add_due(&asking.feed);
            self.soon(false);
        }
    }

    /// The Student closed the question without sending. True when it was the one asked once.
    pub fn dismiss(&mut self) -> bool {
        let first = self
            .deps
            .get()
            .and_then(|s| s.asking)
            .is_some_and(|a| a.first);
        self.update(|s| s.asking = None);
        first
    }

    /// Whether a report this app sent was filed as that issue.
    pub fn filed(&self, issue: i64) -> bool {
        self.deps.get().is_some_and(|s| {
            s.sent
                .iter()
                .any(|sent| sent.issue.as_ref().is_some_and(|i| i.number == issue))
        })
    }

    /// "Kirim langsung": the report the Student was shown, with their note.
    pub fn send(
        &mut self,
        report: &ProblemReport,
        note: &str,
        os: &str,
    ) -> Result<Sent, EngineError> {
        let Some(relay) = self.relay.clone() else {
            return Err(EngineError::new(
                ErrorKind::Rejected,
                "This copy of the app has no relay to send to",
            ));
        };
        let note = crate::alerts::shared::js::trim(note).to_string();
        let posted = post_report(
            &relay,
            &Envelope {
                envelope: 1,
                report,
                os: os.to_string(),
                lang: lang_word(&self.deps.settings()),
                how: "manual",
                note: (!note.is_empty()).then_some(note),
            },
        );
        if let Posted::Later { offline, .. } = posted {
            if offline {
                return Err(EngineError::unreachable("The relay didn't answer"));
            }
            self.deps
                .log(LogLevel::Warn, "the relay couldn't take a report now");
            return Ok(Sent::Busy);
        }
        let signatures: Vec<String> = report
            .problems
            .iter()
            .filter_map(|p| self.deps.kept_for(&p.feed).map(|k| signature(&k)))
            .collect();
        self.record(&posted, report, SentReportHow::Manual, &signatures);
        for problem in &report.problems {
            self.due.retain(|f| *f != problem.feed);
        }
        let asking = self.deps.get().and_then(|s| s.asking).map(|a| a.feed);
        if report
            .problems
            .iter()
            .any(|p| Some(&p.feed) == asking.as_ref())
        {
            self.update(|s| s.asking = None);
        }
        Ok(match posted {
            Posted::Filed {
                id,
                issue,
                duplicate,
                ..
            } => Sent::Filed {
                id,
                issue,
                duplicate,
            },
            Posted::Stored => Sent::Stored,
            Posted::Refused {
                reason: Refusal::Invalid,
                ..
            } => Sent::Failed,
            Posted::Refused {
                reason: Refusal::TooBig,
                ..
            } => Sent::TooBig,
            Posted::Refused {
                reason: Refusal::Personal,
                ..
            } => Sent::Personal,
            Posted::Later { .. } => Sent::Busy,
        })
    }

    /// The Student's story on a report sent this session: "added", "personal", "failed", "busy" or "gone".
    pub fn note(&mut self, id: &str, note: &str) -> Result<&'static str, EngineError> {
        let (Some(relay), Some(token)) = (self.relay.clone(), self.tokens.get(id).cloned()) else {
            return Ok("gone");
        };
        let noted = post_note(&relay, id, &token, crate::alerts::shared::js::trim(note));
        Ok(match noted {
            NoteAnswer::Later { offline: true, .. } => {
                return Err(EngineError::unreachable("The relay didn't answer"));
            }
            NoteAnswer::Added => {
                self.deps
                    .log(LogLevel::Info, &format!("story added to {id}"));
                "added"
            }
            NoteAnswer::Refused {
                reason: Refusal::Personal,
                ..
            } => "personal",
            NoteAnswer::Refused { .. } => "failed",
            NoteAnswer::Later { .. } => "busy",
            NoteAnswer::Gone => "gone",
        })
    }

    /// Signing out of everything: what went, and what was asked, was another Student's.
    pub fn reset(&mut self) {
        self.stop();
        self.due.clear();
        self.tokens.clear();
        self.failures = 0;
        self.ledger = Ledger::default();
        self.save_ledger();
        if self.deps.get().is_some() {
            self.deps.set(ReportsState {
                sent: Vec::new(),
                asking: None,
            });
        }
    }

    /// The app can reach things again: what waited goes now.
    pub fn wake(&mut self) {
        if !self.due.is_empty() && self.timer.is_some_and(|at| at > self.deps.now()) {
            self.soon(true);
        }
    }

    /// The time moved on: what's due goes.
    pub fn tick(&mut self) {
        if self.timer.is_some_and(|at| at <= self.deps.now()) {
            self.timer = None;
            self.send_due();
            // A problem kept while that went goes next.
            if !self.due.is_empty() && self.timer.is_none() {
                self.soon(false);
            }
        }
    }

    fn add_due(&mut self, feed: &str) {
        if !self.due.iter().any(|f| f == feed) {
            self.due.push(feed.to_string());
        }
    }

    fn held(&self, list: Held, signature: &str) -> bool {
        let at = match list {
            Held::Sent => self.ledger.sent.get(signature),
            Held::Asked => self.ledger.asked.get(signature),
        };
        let Some(&at) = at else { return false };
        let gone = self.ledger.gone.get(signature);
        !(gone.is_some_and(|g| *g > at) && self.deps.now() - at >= SEND_AGAIN_AFTER)
    }

    /// Sends what's due on the next tick, never inside the read that kept it.
    fn soon(&mut self, now: bool) {
        if self.timer.is_some() && (!now || self.timer.is_some_and(|at| at <= self.deps.now())) {
            return;
        }
        self.timer = Some(self.deps.now());
    }

    fn send_due(&mut self) {
        let Some(relay) = self.relay.clone() else {
            return;
        };
        while let Some(feed) = self.due.first().cloned() {
            if sending(&self.deps.settings()) != ReportSending::Auto {
                self.due.clear();
                return;
            }
            let Some(kept) = self
                .deps
                .kept_for(&feed)
                .filter(|k| !self.held(Held::Sent, &signature(k)))
            else {
                self.due.remove(0);
                continue;
            };
            if !self.deps.online() {
                return self.later(None);
            }
            let report = self.deps.build(&feed);
            if report.problems.is_empty() {
                self.due.remove(0);
                continue;
            }
            let settings = self.deps.settings();
            let posted = post_report(
                &relay,
                &Envelope {
                    envelope: 1,
                    report: &report,
                    os: self.deps.os(),
                    lang: lang_word(&settings),
                    how: "auto",
                    note: None,
                },
            );
            if let Posted::Later { after, .. } = posted {
                return self.later(after);
            }
            self.due.remove(0);
            self.failures = 0;
            self.record(&posted, &report, SentReportHow::Auto, &[signature(&kept)]);
        }
    }

    /// No answer, or the relay asked to wait: the same again later, longer each time.
    fn later(&mut self, after: Option<f64>) {
        self.failures += 1;
        let wait = after.unwrap_or(RETRY_AFTER[self.failures.min(RETRY_AFTER.len()) - 1]);
        self.deps.log(
            LogLevel::Warn,
            &format!(
                "couldn't send a report, trying again in {} min",
                (wait / 60_000.0).round()
            ),
        );
        if self.timer.is_none() {
            self.timer = Some(self.deps.now() + wait);
        }
    }

    /// It went (or was refused for good): known by its signatures, and listed when the relay took it.
    fn record(
        &mut self,
        posted: &Posted,
        report: &ProblemReport,
        how: SentReportHow,
        signatures: &[String],
    ) {
        let now = self.deps.now();
        for signature in signatures {
            self.ledger.sent.insert(signature.clone(), now);
        }
        self.save_ledger();
        let (id, issue) = match posted {
            Posted::Refused { reason, found } => {
                let found = if found.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", found.join(", "))
                };
                self.deps.log(
                    LogLevel::Warn,
                    &format!("the relay refused a report: {}{found}", reason.word()),
                );
                return;
            }
            Posted::Filed {
                id,
                note_token,
                issue,
                ..
            } => {
                self.tokens.insert(id.clone(), note_token.clone());
                let number = issue
                    .as_ref()
                    .map(|i| format!(", issue #{}", i.number))
                    .unwrap_or_default();
                self.deps.log(LogLevel::Info, &format!("sent {id}{number}"));
                (Some(id.clone()), issue.clone())
            }
            _ => {
                self.deps
                    .log(LogLevel::Info, "sent, the relay files it later");
                (None, None)
            }
        };
        let sent = SentReport {
            id,
            at: now,
            feeds: report.problems.iter().map(|p| p.feed.clone()).collect(),
            how,
            issue,
        };
        self.update(|s| {
            s.sent.insert(0, sent);
            s.sent.truncate(MAX_LISTED);
        });
    }

    fn update(&self, change: impl FnOnce(&mut ReportsState)) {
        let mut state = self.deps.get().unwrap_or(ReportsState {
            sent: Vec::new(),
            asking: None,
        });
        change(&mut state);
        self.deps.set(state);
    }

    /// Saves the ledger, without what no longer holds anything back.
    fn save_ledger(&mut self) {
        let now = self.deps.now();
        let gone = self.ledger.gone.clone();
        let holding = |list: &BTreeMap<String, f64>| -> BTreeMap<String, f64> {
            list.iter()
                .filter(|(sig, at)| {
                    !(gone.get(*sig).copied().unwrap_or(0.0) > **at
                        && now - **at >= SEND_AGAIN_AFTER)
                })
                .map(|(k, v)| (k.clone(), *v))
                .collect()
        };
        let sent = holding(&self.ledger.sent);
        let asked = holding(&self.ledger.asked);
        let still_gone = gone
            .into_iter()
            .filter(|(sig, _)| sent.contains_key(sig) || asked.contains_key(sig))
            .collect();
        self.ledger = Ledger {
            sent,
            asked,
            gone: still_gone,
        };
        let map = |list: &BTreeMap<String, f64>| -> Value {
            Value::Object(
                list.iter()
                    .map(|(k, v)| (k.clone(), json!(v)))
                    .collect::<Map<_, _>>(),
            )
        };
        let text = edunex_core::json::stringify(&json!({
            "format": 1,
            "sent": map(&self.ledger.sent),
            "asked": map(&self.ledger.asked),
            "gone": map(&self.ledger.gone),
        }));
        if let Err(error) = self.storage.write(LEDGER, &text) {
            self.deps.log(
                LogLevel::Error,
                &format!("saving the reports' ledger failed: {error}"),
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Held {
    Sent,
    Asked,
}
