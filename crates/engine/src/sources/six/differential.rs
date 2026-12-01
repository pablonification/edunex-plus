//! For the differential harness (`test/differential`): runs SIX feeds against a transport (the loopback
//! pretend world, through `HttpTransport::pretend`) and returns what they published, as normalised JSON
//! (every object's keys sorted, numbers as JavaScript writes them), to compare with the TS engine's goldens.

use crate::clock::Clock;
use crate::errors::EngineError;
use crate::http::transport::Transport;
use crate::sources::differential::Published;
use crate::sources::source::{MemoryContext, Source, SourceContext};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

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
