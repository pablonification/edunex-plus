//! For the differential harness (`test/differential`): runs ITB's feeds against a transport (the loopback
//! pretend world through `HttpTransport::pretend` and [`crate::sources::six::differential::PretendWire`])
//! and returns what they published, as normalised JSON, to compare with the TS engine's goldens.

use crate::clock::Clock;
use crate::errors::EngineError;
use crate::http::transport::Transport;
use crate::sources::six::differential::Published;
use crate::sources::source::{MemoryContext, Source, SourceContext, unnoted};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Starts ITB over `saved` datasets (the SIX student and Edunex outlines the catalog orders its pages by),
/// runs `feeds` one after another while `current()` holds (false: the run's session ended, store nothing),
/// and says what each published. With `change`, runs it after that and the feeds again, as a refresh would.
pub fn run_itb_feeds(
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    saved: BTreeMap<String, Value>,
    feeds: &[&str],
    current: &dyn Fn() -> bool,
    change: Option<&dyn Fn()>,
) -> Result<Vec<Published>, EngineError> {
    let context = MemoryContext::new(transport, clock);
    for (name, value) in saved {
        context.put(&name, value);
    }
    let shared: Arc<dyn SourceContext> = context.clone();
    super::Itb.start(shared, &Value::Null, false)?;
    let passes: Vec<&str> = match change {
        Some(_) => feeds.iter().chain(feeds).copied().collect(),
        None => feeds.to_vec(),
    };
    Ok(passes
        .iter()
        .enumerate()
        .map(|(at, name)| {
            if at == feeds.len()
                && let Some(change) = change
            {
                change();
            }
            let feed = context
                .feed_named(name)
                .unwrap_or_else(|| panic!("no feed {name}"));
            let outcome = match (feed.run)(current, unnoted()) {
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
                asked: Vec::new(),
            }
        })
        .collect())
}
