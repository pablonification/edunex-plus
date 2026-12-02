//! The pages behind a read that went wrong, kept for "Laporkan masalah" (`report/kept-pages.ts`): a page
//! whose layout the app doesn't know, or one with rows it left out. They're the Student's own pages, so they
//! stay in memory only, the latest read per feed, gone when its source signs out. A read that goes right
//! again forgets its feed's.
//!
//! The engine calls [`KeptPages::begin`] before a feed's run and hands the run the [`FeedNotes`] it gives
//! back (its `FeedRead`), then [`KeptPages::finish`] with how the run ended.

use super::reread::{edunex_check, is_change};
use crate::errors::EngineError;
use crate::sources::edunex::client as edunex_client;
use crate::sources::source::{FeedRead, KeptPage};
use edunex_core::models::{SkippedRow, SourceId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// What the report counts as "changed" or "skipped".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeptKind {
    Changed,
    Skipped,
}

/// One feed's latest read that went wrong.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub feed: String,
    pub kind: KeptKind,
    pub check: String,
    pub rows: Vec<SkippedRow>,
    /// What the feed fills, or the datasets its rows were left out of.
    pub datasets: Vec<String>,
    pub at: f64,
    pub pages: Vec<KeptPage>,
    /// What the Student lost.
    pub affects: Vec<String>,
    /// When this feed last read with nothing wrong; None: never, as far as the app knows.
    pub last_good_at: Option<f64>,
}

/// What the app knows of a feed's reads besides the one kept, saved with the app's state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FeedHistory {
    pub fills: Vec<String>,
    #[serde(rename = "goodAt")]
    pub good_at: Option<f64>,
}

/// A page this big isn't kept.
const MAX_PAGE: usize = 2_000_000;
/// The last pages a read got are the ones it was reading when it stopped.
const MAX_PAGES: usize = 6;

#[derive(Default)]
struct Notes {
    pages: Vec<KeptPage>,
    left_out: Vec<(String, Vec<SkippedRow>)>,
    stored: Vec<String>,
}

/// One run's notes: the pages it got and what it stored (its `FeedRead`).
#[derive(Default)]
pub struct FeedNotes(Mutex<Notes>);

impl FeedRead for FeedNotes {
    fn saw(&self, page: KeptPage) {
        // JS's `body.length`: UTF-16 units, never more than UTF-8's bytes (counted only past the limit).
        if page.body.len() > MAX_PAGE && page.body.encode_utf16().count() > MAX_PAGE {
            return;
        }
        let mut notes = self.0.lock().expect("notes");
        notes.pages.push(page);
        if notes.pages.len() > MAX_PAGES {
            notes.pages.remove(0);
        }
    }
    fn stored(&self, dataset: &str, rows: &[SkippedRow]) {
        let mut notes = self.0.lock().expect("notes");
        if !notes.stored.iter().any(|d| d == dataset) {
            notes.stored.push(dataset.to_string());
        }
        if !rows.is_empty() {
            notes.left_out.push((dataset.to_string(), rows.to_vec()));
        }
    }
}

/// What a kept problem means to the reports that send themselves (`KeptEvents`).
#[derive(Debug, Clone, PartialEq)]
pub enum KeptEvent {
    Kept(Kept),
    /// Its page read well again (`true`), or its source signed out (`false`).
    Forgotten(Kept, bool),
}

/// Every dataset name (`Object.hasOwn(Datasets, feed)`): a feed named as one fills it.
fn is_dataset(name: &str) -> bool {
    edunex_core::models::datasets::NAMES.contains(&name)
}

#[derive(Default)]
pub struct KeptPages {
    kept: Mutex<Vec<Kept>>,
    history: Mutex<BTreeMap<String, FeedHistory>>,
}

impl KeptPages {
    pub fn new() -> Self {
        Self::default()
    }

    /// The notes for one run of a feed, to hand the run.
    pub fn begin(&self) -> Arc<FeedNotes> {
        Arc::new(FeedNotes::default())
    }

    /// How the run went: it keeps the pages if it went wrong (an error that's a page change, or rows left
    /// out) or forgets the feed's if it went right. `shows`: what the feed fills. `current`: false once the
    /// session it ran under ended (it keeps nothing then). Says what the reports should hear.
    pub fn finish(
        &self,
        feed: &str,
        shows: Option<&[&str]>,
        notes: &FeedNotes,
        outcome: Result<(), &EngineError>,
        now: f64,
        current: bool,
    ) -> Vec<KeptEvent> {
        let notes = std::mem::take(&mut *notes.0.lock().expect("notes"));
        if let Err(error) = outcome {
            if is_change(error) && current {
                let datasets: Vec<String> =
                    shows.unwrap_or(&[]).iter().map(|s| s.to_string()).collect();
                let fills: Vec<String> = match shows {
                    Some(shows) => shows.iter().map(|s| s.to_string()).collect(),
                    None => match self.history.lock().expect("history").get(feed) {
                        Some(history) => history.fills.clone(),
                        None if is_dataset(feed) => vec![feed.to_string()],
                        None => Vec::new(),
                    },
                };
                let pages = pages_for(feed, error, notes.pages);
                return vec![self.keep(
                    feed,
                    KeptKind::Changed,
                    error.message.clone(),
                    Vec::new(),
                    datasets,
                    fills,
                    now,
                    pages,
                )];
            }
            return Vec::new();
        }
        if !current {
            return Vec::new();
        }
        let rows: Vec<SkippedRow> = notes
            .left_out
            .iter()
            .flat_map(|(_, rows)| rows.clone())
            .collect();
        let mut history = self.history.lock().expect("history");
        let before = history.get(feed).cloned();
        let fills = if notes.stored.is_empty() {
            before.as_ref().map(|b| b.fills.clone()).unwrap_or_default()
        } else {
            notes.stored.clone()
        };
        if rows.is_empty() {
            let mut events = Vec::new();
            let mut kept = self.kept.lock().expect("kept");
            if let Some(i) = kept.iter().position(|k| k.feed == feed) {
                events.push(KeptEvent::Forgotten(kept.remove(i), true));
            }
            history.insert(
                feed.to_string(),
                FeedHistory {
                    fills,
                    good_at: Some(now),
                },
            );
            return events;
        }
        history.insert(
            feed.to_string(),
            FeedHistory {
                fills,
                good_at: before.and_then(|b| b.good_at),
            },
        );
        drop(history);
        let mut datasets: Vec<String> = Vec::new();
        for (dataset, left) in &notes.left_out {
            if !left.is_empty() && !datasets.contains(dataset) {
                datasets.push(dataset.clone());
            }
        }
        let check = rows[0].why.clone();
        vec![self.keep(
            feed,
            KeptKind::Skipped,
            check,
            rows,
            datasets.clone(),
            datasets,
            now,
            notes.pages,
        )]
    }

    #[allow(clippy::too_many_arguments)]
    fn keep(
        &self,
        feed: &str,
        kind: KeptKind,
        check: String,
        rows: Vec<SkippedRow>,
        datasets: Vec<String>,
        affects: Vec<String>,
        at: f64,
        pages: Vec<KeptPage>,
    ) -> KeptEvent {
        let last_good_at = self
            .history
            .lock()
            .expect("history")
            .get(feed)
            .and_then(|h| h.good_at);
        let whole = Kept {
            feed: feed.to_string(),
            kind,
            check,
            rows,
            datasets,
            at,
            pages,
            affects,
            last_good_at,
        };
        let mut kept = self.kept.lock().expect("kept");
        // A Map's set: a feed already kept keeps its place.
        match kept.iter_mut().find(|k| k.feed == feed) {
            Some(slot) => *slot = whole.clone(),
            None => kept.push(whole.clone()),
        }
        KeptEvent::Kept(whole)
    }

    /// What's kept for `source`'s feeds (every source's without one), the latest first.
    pub fn list(&self, source: Option<SourceId>) -> Vec<Kept> {
        let prefix = source.map(|s| format!("{}.", source_name(s)));
        let mut out: Vec<Kept> = self
            .kept
            .lock()
            .expect("kept")
            .iter()
            .filter(|k| prefix.as_deref().is_none_or(|p| k.feed.starts_with(p)))
            .cloned()
            .collect();
        out.sort_by(|a, b| b.at.partial_cmp(&a.at).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    /// The feed's problem as kept now.
    pub fn get(&self, feed: &str) -> Option<Kept> {
        self.kept
            .lock()
            .expect("kept")
            .iter()
            .find(|k| k.feed == feed)
            .cloned()
    }

    /// The source signed out, its session ended or another Student's began: its pages go.
    pub fn forget(&self, source: SourceId) -> Vec<KeptEvent> {
        let prefix = format!("{}.", source_name(source));
        let mut kept = self.kept.lock().expect("kept");
        let (gone, stay): (Vec<Kept>, Vec<Kept>) =
            kept.drain(..).partition(|k| k.feed.starts_with(&prefix));
        *kept = stay;
        gone.into_iter()
            .map(|k| KeptEvent::Forgotten(k, false))
            .collect()
    }

    /// The source signed out, or another Student's data arrived: what its feeds' reads did is no one's now.
    pub fn forget_reads(&self, source: SourceId) {
        let prefix = format!("{}.", source_name(source));
        self.history
            .lock()
            .expect("history")
            .retain(|feed, _| !feed.starts_with(&prefix));
    }

    /// Every feed's history, to save with the app's state.
    pub fn histories(&self) -> BTreeMap<String, FeedHistory> {
        self.history.lock().expect("history").clone()
    }

    /// The feeds' history as it was saved.
    pub fn remember(&self, saved: BTreeMap<String, FeedHistory>) {
        self.history.lock().expect("history").extend(saved);
    }
}

pub fn source_name(source: SourceId) -> &'static str {
    match source {
        SourceId::Edunex => "edunex",
        SourceId::Six => "six",
        SourceId::Itb => "itb",
    }
}

fn pathname(url: &str) -> String {
    url::Url::parse(url)
        .map(|u| u.path().to_string())
        .unwrap_or_default()
}

/// The pages to keep from a read that failed. An Edunex answer that didn't pass its check is kept alone,
/// even when the read went on to other courses after it (#276): it's the noted answer that fails its call's
/// check with this very error. Any other Edunex error names its call: the last answer from it. A SIX read
/// keeps all its pages (a check on one is often about another).
pub fn pages_for(feed: &str, error: &EngineError, pages: Vec<KeptPage>) -> Vec<KeptPage> {
    if !feed.starts_with("edunex.") {
        return pages;
    }
    let failed = pages.iter().find(|page| {
        let path = pathname(&page.url);
        let query = url::Url::parse(&page.url).ok().and_then(|u| u.query().map(str::to_string));
        let full = match query {
            Some(q) => format!("{path}?{q}"),
            None => path.clone(),
        };
        edunex_check(feed, &full).is_some_and(|schema| {
            matches!(edunex_client::read(&path, page.status, &page.body, schema), Err(e) if e == *error || (e.kind == error.kind && e.message == error.message))
        })
    });
    if let Some(failed) = failed {
        return vec![failed.clone()];
    }
    let named: Vec<KeptPage> = pages
        .iter()
        .filter(|page| {
            let path = pathname(&page.url);
            error.message.starts_with(&format!("{path}:"))
                || error.message.ends_with(&format!(" {path}"))
        })
        .cloned()
        .collect();
    let from = if named.is_empty() { pages } else { named };
    from.last().cloned().into_iter().collect()
}
