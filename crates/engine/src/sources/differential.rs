//! What the differential harness (`test/differential`) reads back from a source's feeds run outside the
//! engine (each source's `differential` module): shared by every source.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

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
