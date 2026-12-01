//! The engine's memory (`src/engine/store/datasets.ts`): every dataset as `{ value, fetchedAt, hash }`,
//! saved to disk, and announced to the screens only when its content really changed.
//!
//! The files are the TypeScript store's, unchanged (ADR 0019): `datasets/<name>.json` holding
//! `{"format":1,"shapes"?,"name","value","fetchedAt","hash"}`, written as `JSON.stringify` writes it, so an
//! Electron install's saved data opens here as is, and this store's files open there.

use super::storage::Storage;
use edunex_core::hash_of;
use edunex_core::json;
use edunex_core::models::DatasetPayload;
use edunex_core::models::datasets::{self, Dataset};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::sync::Mutex;

const FORMAT: u64 = 1;

fn key_of(name: &str) -> String {
    format!("datasets/{name}.json")
}

/// What the store tells the screens (the bridge's `dataset` and `dataset.removed` events).
#[derive(Debug, Clone, PartialEq)]
pub enum StoreEvent {
    Dataset(DatasetPayload),
    Removed(String),
}

type Emit = Box<dyn Fn(StoreEvent) + Send + Sync>;

pub struct DatasetStore {
    storage: Box<dyn Storage>,
    emit: Emit,
    /// This build's stamp of the datasets' shapes: a file saved with it loads without being checked again.
    shapes: Option<String>,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    /// In the order they were first stored, as TS's Map keeps them (the snapshot's order).
    sets: Vec<DatasetPayload>,
    /// Loaded from a file saved under other shapes (or none) and checked against this build's: stamped later.
    unstamped: BTreeSet<String>,
}

impl Inner {
    fn find(&mut self, name: &str) -> Option<&mut DatasetPayload> {
        self.sets.iter_mut().find(|p| p.name == name)
    }
}

/// A stored value that didn't read as its dataset's shape (only through the typed calls).
#[derive(Debug)]
pub enum StoreError {
    Io(io::Error),
    Shape(serde_json::Error),
}

impl From<io::Error> for StoreError {
    fn from(error: io::Error) -> Self {
        StoreError::Io(error)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(error: serde_json::Error) -> Self {
        StoreError::Shape(error)
    }
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Io(e) => write!(f, "{e}"),
            StoreError::Shape(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl DatasetStore {
    pub fn new(
        storage: Box<dyn Storage>,
        emit: impl Fn(StoreEvent) + Send + Sync + 'static,
        shapes: Option<String>,
    ) -> Self {
        Self {
            storage,
            emit: Box::new(emit),
            shapes,
            inner: Mutex::new(Inner::default()),
        }
    }

    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Loads what was saved; anything unreadable, from another format, or not this build's shape is
    /// skipped, not trusted (the next sync rewrites it).
    pub fn load(&self) -> io::Result<()> {
        let keys = self.storage.list("datasets/")?;
        let mut inner = self.inner();
        for key in keys {
            let Ok(Some(text)) = self.storage.read(&key) else {
                continue;
            };
            let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            let Some(name) = saved.get("name").and_then(Value::as_str) else {
                continue;
            };
            if saved.get("format").and_then(Value::as_f64) != Some(FORMAT as f64)
                || !datasets::NAMES.contains(&name)
            {
                continue;
            }
            let value = saved.get("value").cloned().unwrap_or(Value::Null);
            let ours = self.shapes.is_some()
                && saved.get("shapes").and_then(Value::as_str) == self.shapes.as_deref();
            if !ours {
                match datasets::check(name, &value) {
                    Some(Ok(())) => {}
                    _ => continue,
                }
                if self.shapes.is_some() {
                    inner.unstamped.insert(name.to_string());
                }
            }
            // TS keeps whatever fetchedAt and hash the file holds, as they are.
            let payload: Result<DatasetPayload, _> =
                serde_json::from_value(Value::Object(Map::from_iter([
                    ("name".into(), Value::String(name.into())),
                    ("value".into(), value),
                    (
                        "fetchedAt".into(),
                        saved.get("fetchedAt").cloned().unwrap_or(Value::Null),
                    ),
                    (
                        "hash".into(),
                        saved.get("hash").cloned().unwrap_or(Value::Null),
                    ),
                ])));
            let Ok(payload) = payload else { continue };
            match inner.find(name) {
                Some(existing) => *existing = payload,
                None => inner.sets.push(payload),
            }
        }
        Ok(())
    }

    /// Saves again, with this build's stamp, each dataset loaded from a file saved under other shapes
    /// (the first start after an update). Unchanged datasets are never written otherwise.
    pub fn restamp(&self) -> io::Result<()> {
        let payloads: Vec<DatasetPayload> = {
            let mut inner = self.inner();
            let names = std::mem::take(&mut inner.unstamped);
            inner
                .sets
                .iter()
                .filter(|p| names.contains(&p.name))
                .cloned()
                .collect()
        };
        for payload in payloads {
            self.save(&payload)?;
        }
        Ok(())
    }

    /// A dataset's value as saved.
    pub fn get_value(&self, name: &str) -> Option<Value> {
        self.inner().find(name).map(|p| p.value.clone())
    }

    /// Hands `read` a dataset's value as saved, in place (the store is held meanwhile: `read` must be quick
    /// and never touch the store).
    pub fn read_value(&self, name: &str, read: &mut dyn FnMut(Option<&Value>)) {
        let inner = self.inner();
        read(inner.sets.iter().find(|p| p.name == name).map(|p| &p.value));
    }

    /// A dataset's value in its Rust shape.
    pub fn get<D: Dataset>(&self) -> Option<Result<D::Value, serde_json::Error>> {
        // Read from the stored value in place, never copied first.
        let inner = self.inner();
        inner
            .sets
            .iter()
            .find(|p| p.name == D::NAME)
            .map(|p| <D::Value as serde::Deserialize>::deserialize(&p.value))
    }

    /// When the dataset was last read from its source, changed or not.
    pub fn fetched_at(&self, name: &str) -> Option<f64> {
        self.inner().find(name).map(|p| p.fetched_at)
    }

    /// Stores a fresh value. True when the content changed (then it's saved and the screens are told).
    pub fn set_value(&self, name: &str, value: Value, fetched_at: f64) -> io::Result<bool> {
        let hash = hash_of(&value);
        let payload = {
            let mut inner = self.inner();
            if let Some(previous) = inner.find(name)
                && previous.hash == hash
            {
                previous.fetched_at = fetched_at;
                return Ok(false);
            }
            let payload = DatasetPayload {
                name: name.into(),
                value,
                fetched_at,
                hash,
            };
            match inner.find(name) {
                Some(existing) => *existing = payload.clone(),
                None => inner.sets.push(payload.clone()),
            }
            inner.unstamped.remove(name);
            payload
        };
        self.save(&payload)?;
        (self.emit)(StoreEvent::Dataset(payload));
        Ok(true)
    }

    /// [`DatasetStore::set_value`] for a value in its Rust shape.
    pub fn set<D: Dataset>(&self, value: &D::Value, fetched_at: f64) -> Result<bool, StoreError> {
        let value = serde_json::to_value(value)?;
        Ok(self.set_value(D::NAME, value, fetched_at)?)
    }

    /// Forgets every dataset whose name starts with `prefix` ("edunex." on sign-out).
    pub fn remove(&self, prefix: &str) -> io::Result<()> {
        let names: Vec<String> = self
            .inner()
            .sets
            .iter()
            .filter(|p| p.name.starts_with(prefix))
            .map(|p| p.name.clone())
            .collect();
        for name in names {
            {
                let mut inner = self.inner();
                inner.sets.retain(|p| p.name != name);
                inner.unstamped.remove(&name);
            }
            self.storage.remove(&key_of(&name))?;
            (self.emit)(StoreEvent::Removed(name));
        }
        Ok(())
    }

    pub fn snapshot(&self) -> Vec<DatasetPayload> {
        self.inner().sets.clone()
    }

    /// The file's text, as TS writes it: `JSON.stringify({ format: 1, ...stamp, ...payload })`. Written
    /// straight out, the value never copied.
    pub fn file_text(&self, payload: &DatasetPayload) -> String {
        use std::fmt::Write;
        let mut out = String::with_capacity(256);
        let _ = write!(out, "{{\"format\":{FORMAT}");
        if let Some(shapes) = &self.shapes {
            out.push_str(",\"shapes\":");
            json::write_string(&mut out, shapes);
        }
        out.push_str(",\"name\":");
        json::write_string(&mut out, &payload.name);
        out.push_str(",\"value\":");
        json::write(&mut out, &payload.value);
        out.push_str(",\"fetchedAt\":");
        match serde_json::Number::from_f64(payload.fetched_at) {
            Some(n) => json::write(&mut out, &Value::Number(n)),
            None => out.push_str("null"),
        }
        out.push_str(",\"hash\":");
        json::write_string(&mut out, &payload.hash);
        out.push('}')
        ;
        out
    }

    fn save(&self, payload: &DatasetPayload) -> io::Result<()> {
        self.storage
            .write(&key_of(&payload.name), &self.file_text(payload))
    }
}

/// Every dataset's hash, by name (for comparisons in tests and the differential harness).
pub fn hashes(store: &DatasetStore) -> BTreeMap<String, String> {
    store
        .snapshot()
        .into_iter()
        .map(|p| (p.name, p.hash))
        .collect()
}
