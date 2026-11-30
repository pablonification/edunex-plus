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
/// after another, and says what each published. `transport` is the harness's: `HttpTransport::pretend(base)`
/// sends every request to `http://127.0.0.1:PORT` with `x-pretend-host: six.itb.ac.id`.
pub fn run_six_feeds(
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    cookie: &str,
    saved: BTreeMap<String, Value>,
    resumed: bool,
    feeds: &[&str],
) -> Result<Vec<Published>, EngineError> {
    let context = MemoryContext::new(transport, clock);
    for (name, value) in saved {
        context.put(&name, value);
    }
    let shared: Arc<dyn SourceContext> = context.clone();
    super::Six.start(shared, &serde_json::json!({ "cookie": cookie }), resumed)?;
    let names: Vec<String> = context.feeds().into_iter().map(|f| f.name).collect();
    let among: Vec<&str> = names.iter().map(String::as_str).collect();
    Ok(feeds
        .iter()
        .map(|feed| {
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
