//! For the differential harness (`test/differential`): runs SIX feeds against a transport (the loopback
//! pretend world, through `HttpTransport::pretend`) and returns what they published, as normalised JSON
//! (every object's keys sorted, numbers as JavaScript writes them), to compare with the TS engine's goldens.

use crate::clock::Clock;
use crate::errors::EngineError;
use crate::http::transport::Transport;
use crate::sources::source::{MemoryContext, Source, SourceContext};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What one run published.
#[derive(Debug, Clone, PartialEq)]
pub struct Published {
    /// "ok", or the error as the bridge shows it ("VendorChanged: SIX jadwal: …").
    pub outcome: String,
    /// Every dataset after the run, by name, as normalised JSON.
    pub datasets: BTreeMap<String, String>,
    /// The feeds the run asked to run at once.
    pub asked: Vec<String>,
}

impl Published {
    /// All of it as one normalised JSON document: `{"asked":[…],"datasets":{…},"outcome":"…"}`.
    pub fn to_json(&self) -> String {
        let mut datasets = Map::new();
        for (name, json) in &self.datasets {
            datasets.insert(
                name.clone(),
                serde_json::from_str(json).unwrap_or(Value::Null),
            );
        }
        let mut all = Map::new();
        all.insert("asked".into(), Value::from(self.asked.clone()));
        all.insert("datasets".into(), Value::Object(datasets));
        all.insert("outcome".into(), Value::from(self.outcome.clone()));
        edunex_core::json::stringify_sorted(&Value::Object(all))
    }
}

/// Starts SIX with `cookie` over `saved` datasets (`resumed`: as when the app opens again), runs `feeds` one
/// after another, and says what each published. With `change` (the scenario's change to the world), runs it
/// after that and the feeds again, as a refresh would. `transport` is the harness's: `HttpTransport::pretend(base)`
/// sends every request to `http://127.0.0.1:PORT` with `x-pretend-host: six.itb.ac.id`.
pub fn run_six_feeds(
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    cookie: &str,
    saved: BTreeMap<String, Value>,
    resumed: bool,
    feeds: &[&str],
    change: Option<&dyn Fn()>,
) -> Result<Vec<Published>, EngineError> {
    let context = MemoryContext::new(transport, clock);
    for (name, value) in saved {
        context.put(&name, value);
    }
    let shared: Arc<dyn SourceContext> = context.clone();
    super::Six.start(shared, &serde_json::json!({ "cookie": cookie }), resumed)?;
    let names: Vec<String> = context.feeds().into_iter().map(|f| f.name).collect();
    let among: Vec<&str> = names.iter().map(String::as_str).collect();
    let passes: Vec<&str> = match change {
        Some(_) => feeds.iter().chain(feeds).copied().collect(),
        None => feeds.to_vec(),
    };
    Ok(passes
        .iter()
        .enumerate()
        .map(|(at, feed)| {
            if at == feeds.len()
                && let Some(change) = change
            {
                change();
            }
            let outcome = match context.run(feed) {
                Ok(()) => "ok".to_string(),
                Err(error) => format!("{:?}: {}", error.kind, error.message),
            };
            Published {
                outcome,
                datasets: context
                    .datasets()
                    .into_iter()
                    .map(|(name, value)| (name, edunex_core::json::stringify_sorted(&value)))
                    .collect(),
                asked: context.take_asked(&among),
            }
        })
        .collect())
}

/// The harness's wire (`test/differential/README.md`, "The wire") over a transport that already routes every
/// request to the loopback world with `x-pretend-host` (`HttpTransport::pretend`): each request also says the
/// engine's clock, whether redirects are followed (the world follows them; never this side, since a
/// `location` names the real host) and its timeout; a 599 with `x-pretend-network-error` is no answer at all.
pub struct PretendWire {
    inner: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
}

impl PretendWire {
    pub fn new(inner: Arc<dyn Transport>, clock: Arc<dyn Clock>) -> Self {
        Self { inner, clock }
    }
}

impl Transport for PretendWire {
    fn request(
        &self,
        request: &crate::http::transport::Request,
    ) -> Result<crate::http::transport::Response, crate::http::transport::NetworkError> {
        use crate::http::transport::{FailReason, NetworkError, Redirect};
        let mut wired = request.clone();
        wired
            .headers
            .push(("x-pretend-now".into(), self.clock.now().to_string()));
        let follow = if request.redirect == Redirect::Manual {
            "manual"
        } else {
            "follow"
        };
        wired
            .headers
            .push(("x-pretend-redirect".into(), follow.into()));
        if let Some(timeout) = request.timeout_ms {
            wired
                .headers
                .push(("x-pretend-timeout-ms".into(), timeout.to_string()));
        }
        wired.redirect = Redirect::Manual;
        let mut response = self.inner.request(&wired)?;
        if response.status == 599
            && let Some(kind) = response.headers.get("x-pretend-network-error")
        {
            let reason = match kind.as_str() {
                "offline" => FailReason::Offline,
                "timeout" => FailReason::Timeout,
                _ => FailReason::Failed,
            };
            return Err(NetworkError::new(reason, response.body));
        }
        if let Some(url) = response.headers.get("x-pretend-url") {
            response.url = url.clone();
        }
        Ok(response)
    }
}
