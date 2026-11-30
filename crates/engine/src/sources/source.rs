//! What every source gives the engine (`src/engine/sources/source.ts`): whether its saved session has the
//! right shape, which feed proves the session alive, its feeds, and its actions (things the Student asks
//! for). Edunex and SIX need a session; ITB's public pages don't.
//!
//! Also the little of `src/engine/report/kept-pages.ts` a source needs: a [`FeedRead`] notes the pages one
//! run of a feed got and what it stored, for "Laporkan masalah"; the report itself is the engine's.
//!
//! Threads, not promises (ADR 0019): a feed's `run` blocks its own thread while it waits for its turn in
//! a site's line and for the answer.

use crate::clock::{Clock, Millis};
use crate::errors::EngineError;
use crate::http::pace::Line;
use crate::http::transport::{Method, NetworkError, Request, Response, Transport};
use crate::sync::scheduler::Priority;
use edunex_core::Dataset;
use edunex_core::models::{SkippedRow, SourceId};
use serde_json::Value;
use std::sync::Arc;

/// A response as it came: where from, its status, its body (SIX's HTML, Edunex's JSON).
#[derive(Debug, Clone, PartialEq)]
pub struct KeptPage {
    pub url: String,
    pub status: u16,
    pub body: String,
}

/// What one run of a feed got and stored, noted as it runs (`FeedRead` in kept-pages.ts).
pub trait FeedRead: Send + Sync {
    /// A response came for this run.
    fn saw(&self, page: KeptPage);
    /// This run stored `dataset`, with these rows left out.
    fn stored(&self, dataset: &str, rows: &[SkippedRow]);
}

/// A run nobody notes: ITB's public pages (the same for everyone), or work that isn't a feed's.
pub struct Unnoted;

impl FeedRead for Unnoted {
    fn saw(&self, _page: KeptPage) {}
    fn stored(&self, _dataset: &str, _rows: &[SkippedRow]) {}
}

pub fn unnoted() -> Arc<dyn FeedRead> {
    Arc::new(Unnoted)
}

/// `transport`, its answers noted for `read`: every GET answered with a page (not a redirect).
pub struct Noting {
    transport: Arc<dyn Transport>,
    read: Arc<dyn FeedRead>,
}

impl Noting {
    pub fn new(transport: Arc<dyn Transport>, read: Arc<dyn FeedRead>) -> Self {
        Self { transport, read }
    }
}

impl Transport for Noting {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let response = self.transport.request(request)?;
        if request.method == Method::Get && !(300..400).contains(&response.status) {
            self.read.saw(KeptPage {
                url: request.url.clone(),
                status: response.status,
                body: response.body.clone(),
            });
        }
        Ok(response)
    }
}

/// Whether the session this run started under is still on: false once it ended (store nothing then).
pub type Current<'a> = &'a dyn Fn() -> bool;

/// One run of a feed: it reads through `read`'s view of the network and stores through the context's.
pub type FeedRun = Arc<dyn Fn(Current<'_>, Arc<dyn FeedRead>) -> Result<(), EngineError> + Send + Sync>;

/// A feed (`FeedSpec`): what the scheduler runs, and what its runs fill.
#[derive(Clone)]
pub struct Feed {
    /// "<source>.<what>", e.g. "six.status".
    pub name: String,
    /// Normal time between runs (ms).
    pub every: Millis,
    /// Up to this much is added or removed at random each time (ms).
    pub jitter: Millis,
    /// Its turn when a start or a refresh runs many feeds of its source at once.
    pub priority: Priority,
    /// On the phone, a manual refresh reads it again only when its last good read is older than this.
    pub refresh_after: Option<Millis>,
    /// Runs only on its own schedule, never on a refresh; no answer doesn't mark the source offline.
    pub background: bool,
    /// The datasets this feed fills from one page: when it changes, only their screens say so.
    pub shows: Option<&'static [&'static str]>,
    /// The datasets a part of the page fills when that part can change alone (SIX's course table): the
    /// run stores the rest and fails with PartChanged.
    pub part: Option<&'static [&'static str]>,
    pub run: FeedRun,
}

impl Feed {
    pub fn new(
        name: &str,
        every: Millis,
        jitter: Millis,
        run: impl Fn(Current<'_>, Arc<dyn FeedRead>) -> Result<(), EngineError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.to_string(),
            every,
            jitter,
            priority: Priority::Soon,
            refresh_after: None,
            background: false,
            shows: None,
            part: None,
            run: Arc::new(run),
        }
    }
}

impl std::fmt::Debug for Feed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Feed")
            .field("name", &self.name)
            .field("every", &self.every)
            .field("priority", &self.priority)
            .field("shows", &self.shows)
            .field("part", &self.part)
            .finish()
    }
}

/// What a source can reach while its session is on (`SourceContext`).
pub trait SourceContext: Send + Sync {
    fn transport(&self) -> Arc<dyn Transport>;
    fn clock(&self) -> Arc<dyn Clock>;
    /// "EdunexPlus/<version> (+repo)": every request says who it is.
    fn user_agent(&self) -> String;
    /// A dataset's value as stored (JSON), or None.
    fn get_value(&self, name: &str) -> Option<Value>;
    /// Stores a fresh value; true when it changed. `skipped`: the rows of its page the reader left out,
    /// kept in "<source>.skipped"; none clears what an earlier read left out.
    fn set_value(&self, name: &str, value: Value, skipped: &[SkippedRow]) -> Result<bool, EngineError>;
    /// Forgets every dataset whose name starts with `prefix`.
    fn remove(&self, prefix: &str) -> Result<(), EngineError>;
    fn feed(&self, feed: Feed);
    /// Runs matching feeds soon (a new term, a press in the SIX window); doesn't wait for them.
    fn run_now(&self, matches: Box<dyn Fn(&str) -> bool + Send + Sync>);
    /// The line every source shares for one website ("six.itb.ac.id").
    fn pace(&self, site: &str) -> Line;
    /// This context for one feed run: what it stores is noted for that run.
    fn for_read(&self, read: Arc<dyn FeedRead>) -> Arc<dyn SourceContext>;
}

/// Typed reads and writes over [`SourceContext`], by dataset.
pub trait Datasets {
    /// The stored value, or None (also when it no longer reads as its shape).
    fn get<D: Dataset>(&self) -> Option<D::Value>;
    fn set<D: Dataset>(&self, value: &D::Value, skipped: &[SkippedRow]) -> Result<bool, EngineError>;
}

impl<C: SourceContext + ?Sized> Datasets for C {
    fn get<D: Dataset>(&self) -> Option<D::Value> {
        serde_json::from_value(self.get_value(D::NAME)?).ok()
    }

    fn set<D: Dataset>(&self, value: &D::Value, skipped: &[SkippedRow]) -> Result<bool, EngineError> {
        let json = serde_json::to_value(value).map_err(|error| {
            EngineError::new(
                edunex_core::models::ErrorKind::Failed,
                format!("{}: {error}", D::NAME),
            )
        })?;
        self.set_value(D::NAME, json, skipped)
    }
}

/// A source (`Source`).
pub trait Source: Send + Sync {
    fn id(&self) -> SourceId;
    /// Whether it signs in at all (ITB's public pages don't).
    fn needs_session(&self) -> bool;
    /// Whether a saved session has this source's shape (TS's zod schema).
    fn session_ok(&self, session: &Value) -> bool;
    /// The feed whose Unauthorized means the session has ended.
    fn liveness(&self) -> Option<&'static str>;
    /// Registers the source's feeds for this session. `resumed`: the session was saved with the data the
    /// store holds (the app opened again), not handed over by a sign-in, which may be another Student's.
    fn start(
        &self,
        context: Arc<dyn SourceContext>,
        session: &Value,
        resumed: bool,
    ) -> Result<(), EngineError>;
    /// A write the Student asked for, by name, with the current session; None when it has no such action.
    fn action(
        &self,
        _name: &str,
        _context: Arc<dyn SourceContext>,
        _session: &Value,
        _input: &Value,
    ) -> Option<Result<Value, EngineError>> {
        None
    }
}
