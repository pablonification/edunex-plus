//! For the differential harness (`test/differential`): runs Edunex's feeds against a transport (the loopback
//! pretend world) and returns what they published, as normalised JSON, to compare with the TS engine's
//! goldens. A feed's `run_now` (the Tasks asking for the threads, a notification asking for the Tasks) runs
//! the asked feeds right after it, as the engine's scheduler would.

use super::Edunex;
use crate::clock::Clock;
use crate::errors::EngineError;
use crate::http::transport::{Method, NetworkError, Request, Response, Transport};
use crate::sources::six::differential::Published;
use crate::sources::source::{MemoryContext, Source, SourceContext};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Edunex's feeds in the order a start runs them (by priority: now, soon, later). The threads come when the
/// Tasks ask for them.
pub const FEEDS: [&str; 8] = [
    "edunex.account",
    "edunex.courses",
    "edunex.tasks",
    "edunex.presence",
    "edunex.notifications",
    "edunex.announcements",
    "edunex.exams",
    "edunex.materials",
];

/// A started Edunex over a [`MemoryContext`], for the harness and the tests.
pub struct Run {
    pub context: Arc<MemoryContext>,
    names: Vec<String>,
    pub token: String,
}

impl Run {
    /// Starts Edunex with `token` over `saved` datasets.
    pub fn start(
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Clock>,
        token: &str,
        saved: BTreeMap<String, Value>,
    ) -> Result<Run, EngineError> {
        let context = MemoryContext::new(transport, clock);
        for (name, value) in saved {
            context.put(&name, value);
        }
        let shared: Arc<dyn SourceContext> = context.clone();
        Edunex.start(shared, &serde_json::json!({ "token": token }), false)?;
        let names = context.feeds().into_iter().map(|f| f.name).collect();
        Ok(Run {
            context,
            names,
            token: token.to_string(),
        })
    }

    /// Runs one feed, then whatever it asked for (each once).
    pub fn feed(&self, name: &str) -> Result<(), EngineError> {
        self.pass(&[name])
            .into_iter()
            .next()
            .map_or(Ok(()), |(_, result)| result)
    }

    /// Runs `feeds` one after another, as a start or a refresh does; a feed one of them asks for runs once,
    /// after them, unless it was still to run anyway (the scheduler folds a run asked for into one pending).
    pub fn pass(&self, feeds: &[&str]) -> Vec<(String, Result<(), EngineError>)> {
        let among: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let mut queue: std::collections::VecDeque<String> =
            feeds.iter().map(|f| f.to_string()).collect();
        let mut results = Vec::new();
        while let Some(feed) = queue.pop_front() {
            let outcome = self.context.run(&feed);
            for asked in self.context.take_asked(&among) {
                if asked != feed && !queue.contains(&asked) {
                    queue.push_back(asked);
                }
            }
            results.push((feed, outcome));
        }
        results
    }

    /// Every Edunex feed once, in [`FEEDS`]' order.
    pub fn all(&self) -> Vec<(String, Result<(), EngineError>)> {
        self.pass(&FEEDS)
    }

    /// An action, as the bridge asks for it.
    pub fn act(&self, name: &str, input: &Value) -> Result<Value, EngineError> {
        let context: Arc<dyn SourceContext> = self.context.clone();
        Edunex
            .action(
                name,
                context,
                &serde_json::json!({ "token": self.token }),
                input,
            )
            .unwrap_or_else(|| {
                Err(EngineError::new(
                    crate::errors::ErrorKind::Rejected,
                    format!("no action {name}"),
                ))
            })
    }

    /// Every dataset now, as normalised JSON.
    pub fn published(&self, outcome: String) -> Published {
        Published {
            outcome,
            datasets: self
                .context
                .datasets()
                .into_iter()
                .map(|(name, value)| (name, edunex_core::json::stringify_sorted(&value)))
                .collect(),
            asked: Vec::new(),
        }
    }
}

/// Starts Edunex, runs every feed (as a sign-in does), then with `change` (the scenario's change to the
/// world) runs it and every feed again (as a refresh does). What was published after each pass.
pub fn run_edunex_feeds(
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    token: &str,
    saved: BTreeMap<String, Value>,
    change: Option<&dyn Fn()>,
) -> Result<Vec<Published>, EngineError> {
    let run = Run::start(transport, clock, token, saved)?;
    let mut passes = Vec::new();
    let outcome = |results: Vec<(String, Result<(), EngineError>)>| {
        results.into_iter().find_map(|(_, r)| r.err()).map_or_else(
            || "ok".to_string(),
            |e| format!("{:?}: {}", e.kind, e.message),
        )
    };
    passes.push(run.published(outcome(run.all())));
    if let Some(change) = change {
        change();
        passes.push(run.published(outcome(run.all())));
    }
    Ok(passes)
}

/// The harness's wire for Edunex's writes: a body says how the world should take it (`x-pretend-body`):
/// Edunex's JSON as text, a file going to the storage as bytes.
pub struct BodyKind {
    inner: Arc<dyn Transport>,
}

impl BodyKind {
    pub fn new(inner: Arc<dyn Transport>) -> Self {
        Self { inner }
    }
}

impl Transport for BodyKind {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        if request.body.is_none() {
            return self.inner.request(request);
        }
        let mut wired = request.clone();
        let kind = if request.method == Method::Put {
            "bytes"
        } else {
            "text"
        };
        wired.headers.push(("x-pretend-body".into(), kind.into()));
        self.inner.request(&wired)
    }
}
