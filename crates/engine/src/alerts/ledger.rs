//! The seen-ledger (`alerts/ledger.ts`): the id of every alert already raised (or silently taken in by a
//! first sync), kept on disk so nothing alerts twice, even across restarts. Oldest go first once it's full.

use crate::store::Storage;
use serde_json::{Map, Value, json};

const KEY: &str = "alerts/seen.json";
const FORMAT: u64 = 1;
const LIMIT: usize = 5_000;

#[derive(Debug, Default, Clone)]
pub struct SeenLedger {
    /// Id → when, in the order they were first seen.
    seen: Map<String, Value>,
    dirty: bool,
}

impl SeenLedger {
    /// What's saved; an unreadable file is an empty ledger (the datasets' own history keeps old items quiet).
    pub fn load(storage: &dyn Storage) -> Self {
        let mut ledger = Self::default();
        let Ok(Some(text)) = storage.read(KEY) else {
            return ledger;
        };
        let Ok(saved) = serde_json::from_str::<Value>(&text) else {
            return ledger;
        };
        if saved.get("format").and_then(Value::as_u64) != Some(FORMAT) {
            return ledger;
        }
        if let Some(seen) = saved.get("seen").and_then(Value::as_object) {
            for (id, at) in seen {
                if at.is_number() {
                    ledger.seen.insert(id.clone(), at.clone());
                }
            }
        }
        ledger
    }

    pub fn has(&self, id: &str) -> bool {
        self.seen.contains_key(id)
    }

    pub fn add(&mut self, id: &str, at: f64) {
        // A Map's set keeps a key's first place.
        self.seen.insert(id.to_string(), json!(at));
        self.dirty = true;
    }

    pub fn len(&self) -> usize {
        self.seen.len()
    }

    pub fn is_empty(&self) -> bool {
        self.seen.is_empty()
    }

    /// Saves it when something was added since; past the limit, the newest 5,000 stay.
    pub fn save(&mut self, storage: &dyn Storage) -> std::io::Result<()> {
        if !self.dirty {
            return Ok(());
        }
        if self.seen.len() > LIMIT {
            let mut entries: Vec<(String, Value)> =
                std::mem::take(&mut self.seen).into_iter().collect();
            entries.sort_by(|a, b| {
                let (x, y) = (a.1.as_f64().unwrap_or(0.0), b.1.as_f64().unwrap_or(0.0));
                y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal)
            });
            entries.truncate(LIMIT);
            self.seen = entries.into_iter().collect();
        }
        let text = edunex_core::json::stringify(&json!({ "format": FORMAT, "seen": self.seen }));
        storage.write(KEY, &text)?;
        self.dirty = false;
        Ok(())
    }

    pub fn clear(&mut self, storage: &dyn Storage) -> std::io::Result<()> {
        self.seen.clear();
        self.dirty = false;
        storage.remove(KEY)
    }
}
