//! Whether a report still shows what went wrong once it's scrubbed (`report/reread.ts`, ADR 0014): the
//! scrubbed pages are read again the way the feed read them, offline, and must fail the same check, or leave
//! out the same rows for the same reasons. The real pages go first, as a control: a read that can't run again
//! offline says "unknown", not "no".
//!
//! SIX's pages go through SIX's own client (its answers checked as they were) and the feed's own code;
//! an Edunex answer through the check its call ran on it, found by its address (and, for a course's page,
//! by the feed that read it: the Tasks feed reads its outline, the materials feed its detail).

use crate::clock::{Clock, Millis};
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Line;
use crate::http::transport::{FailReason, NetworkError, Request, Response, Transport};
use crate::sources::edunex::schema::Schema;
use crate::sources::edunex::{
    client as edunex_client, course_page, feeds as edunex_feeds, notifications,
};
use crate::sources::edunex::{task_records, task_threads, tasks as edunex_tasks};
use crate::sources::six::check_in::register_six_check_in_feed;
use crate::sources::six::client::{Known, SixClient};
use crate::sources::six::feeds::read_schedule;
use crate::sources::six::pages::{SixIdentity, SixPages};
use crate::sources::six::records::register_six_record_feeds;
use crate::sources::six::status::{read_nim, read_status_page};
use crate::sources::source::{Feed, FeedRead, SourceContext, unnoted};
use edunex_core::models::{Reproduces, SkippedRow};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How a read ended: the check that failed, or none and the rows it left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub check: Option<String>,
    pub rows: Vec<SkippedRow>,
}

/// A page as the read is given it again: its path and query on its site, its status, its body.
#[derive(Debug, Clone, PartialEq)]
pub struct PageAgain {
    pub path: String,
    pub status: u16,
    pub body: String,
}

/// One way of reading the pages: as they came (the control), or scrubbed.
pub struct Reading {
    pub pages: Vec<PageAgain>,
    /// Who SIX's pages are about, as these pages name them. None before the status page first read.
    pub who: Option<SixIdentity>,
    /// How the read should end on these pages.
    pub expected: Outcome,
}

/// What the read is run with: the feed, when it ran, and what the app holds now.
pub struct ReadAgainInput<'a> {
    pub feed: &'a str,
    pub at: f64,
    pub get: &'a (dyn Fn(&str) -> Option<Value> + Sync),
}

/// "yes" when the scrubbed pages end the read as the real ones did, "no" when they don't, "unknown" when
/// the read can't be run again from these pages at all.
pub fn reproduces(input: &ReadAgainInput<'_>, real: &Reading, scrubbed: &Reading) -> Reproduces {
    match read_again(input, real) {
        Some(control) if same_outcome(&control, &real.expected) => {}
        _ => return Reproduces::Unknown,
    }
    match read_again(input, scrubbed) {
        None => Reproduces::Unknown,
        Some(again) if same_outcome(&again, &scrubbed.expected) => Reproduces::Yes,
        Some(_) => Reproduces::No,
    }
}

/// A page change, as the engine counts one: not a session or a connection.
pub fn is_change(error: &EngineError) -> bool {
    matches!(
        error.kind,
        ErrorKind::VendorChanged | ErrorKind::Failed | ErrorKind::Rejected
    )
}

/// The feed's read on `reading`'s pages: how it ended, or None when it can't run on them.
pub fn read_again(input: &ReadAgainInput<'_>, reading: &Reading) -> Option<Outcome> {
    if input.feed.starts_with("edunex.") {
        return check_again(input.feed, reading);
    }
    if !input.feed.starts_with("six.") {
        return None;
    }
    let rows = Arc::new(Mutex::new(Vec::new()));
    match read_six_again(input, reading, &rows) {
        Ok(()) => Some(Outcome {
            check: None,
            rows: rows.lock().expect("rows").clone(),
        }),
        Err(error) if is_change(&error) => Some(Outcome {
            check: Some(error.message),
            rows: Vec::new(),
        }),
        Err(_) => None,
    }
}

fn pathname(path: &str) -> String {
    url::Url::parse("https://edunex.invalid")
        .and_then(|base| base.join(path))
        .map(|u| u.path().to_string())
        .unwrap_or_else(|_| path.to_string())
}

/// The check an Edunex call runs on its answer, by the address it went to (and the feed that asked).
pub fn edunex_check(feed: &str, path: &str) -> Option<&'static Schema> {
    let path = pathname(path);
    let numbered = |prefix: &str| {
        path.strip_prefix(prefix)
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
    };
    Some(match path.as_str() {
        "/course/tasks" => &task_records::COURSE_TASKS,
        "/course/comments" => &task_threads::COMMENTS,
        "/login/me" => &edunex_feeds::LOGIN_ME,
        "/course/presences/list" => &edunex_feeds::COURSE_PAIRS,
        "/gradebook" => &course_page::GRADEBOOK,
        "/exam/exams" => &course_page::EXAMS,
        "/course/contents/" => &course_page::CONTENTS,
        "/course/presences" => &course_page::PRESENCES,
        _ if numbered("/notifications/") => &notifications::NOTIFICATION_FEED,
        _ if numbered("/course/announcements/course/") => &course_page::ANNOUNCEMENTS,
        _ if numbered("/course/courses/") && feed == "edunex.materials" => {
            &course_page::COURSE_DETAIL
        }
        _ if numbered("/course/courses/") => &edunex_tasks::COURSE_OUTLINE,
        _ => return None,
    })
}

/// An Edunex answer, checked again the way its call checked it.
fn check_again(feed: &str, reading: &Reading) -> Option<Outcome> {
    for page in &reading.pages {
        let Some(schema) = edunex_check(feed, &page.path) else {
            continue;
        };
        let path = pathname(&page.path);
        return match edunex_client::read(&path, page.status, &page.body, schema) {
            Ok(_) => Some(Outcome {
                check: None,
                rows: Vec::new(),
            }),
            Err(error) if is_change(&error) => Some(Outcome {
                check: Some(error.message),
                rows: Vec::new(),
            }),
            Err(_) => None,
        };
    }
    None
}

const SIX_ORIGIN: &str = "https://six.itb.ac.id";

/// "/app/…?bulan=202610" however it's written, to find a kept page by.
fn normal(path: &str) -> String {
    url::Url::parse(SIX_ORIGIN)
        .and_then(|base| base.join(path))
        .map(|u| {
            format!(
                "{}{}",
                u.path(),
                u.query().map(|q| format!("?{q}")).unwrap_or_default()
            )
        })
        .unwrap_or_else(|_| path.to_string())
}

/// The kept pages as SIX's site: a page not kept is no answer (the read can't run again offline).
struct KeptSite(BTreeMap<String, PageAgain>);

impl Transport for KeptSite {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let path = normal(&request.url);
        let page = self
            .0
            .get(&path)
            .ok_or_else(|| NetworkError::new(FailReason::Failed, format!("{path} wasn't kept")))?;
        Ok(Response {
            status: page.status,
            headers: BTreeMap::new(),
            body: page.body.clone(),
            url: request.url.clone(),
        })
    }
}

/// The read's own moment, standing still: SIX's two seconds between pages pass at once.
struct StillClock(Millis);

impl Clock for StillClock {
    fn now(&self) -> Millis {
        self.0
    }
    fn sleep_until(&self, _at: Millis) {}
    fn real_wait(&self, _at: Millis) -> Duration {
        Duration::ZERO
    }
}

fn not_kept(what: &str) -> EngineError {
    // Not a page change: the read can't be run again from what's kept.
    EngineError::new(ErrorKind::Offline, format!("{what} wasn't kept"))
}

/// SIX's pages for the read: who the Student is only as the report knows it.
struct KeptSix {
    client: SixClient,
    who: Option<SixIdentity>,
}

impl SixPages for KeptSix {
    fn who(&self) -> Result<SixIdentity, EngineError> {
        self.who
            .clone()
            .ok_or_else(|| not_kept("who the Student is"))
    }
    fn page(&self, path: &str, popup: bool) -> Result<String, EngineError> {
        self.client.page(path, popup)
    }
}

/// A context that stores nothing: what a feed would store, its rows left out noted.
/// What the app holds now, by dataset name.
type Lookup = Box<dyn Fn(&str) -> Option<Value> + Send + Sync>;

struct RereadContext {
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    get: Lookup,
    rows: Arc<Mutex<Vec<SkippedRow>>>,
    feeds: Mutex<Vec<Feed>>,
}

impl SourceContext for RereadContext {
    fn transport(&self) -> Arc<dyn Transport> {
        self.transport.clone()
    }
    fn clock(&self) -> Arc<dyn Clock> {
        self.clock.clone()
    }
    fn user_agent(&self) -> String {
        USER_AGENT.into()
    }
    fn get_value(&self, name: &str) -> Option<Value> {
        (self.get)(name)
    }
    fn set_value(
        &self,
        _name: &str,
        _value: Value,
        skipped: &[SkippedRow],
    ) -> Result<bool, EngineError> {
        self.rows.lock().expect("rows").extend_from_slice(skipped);
        Ok(false)
    }
    fn remove(&self, _prefix: &str) -> Result<(), EngineError> {
        Ok(())
    }
    fn feed(&self, feed: Feed) {
        self.feeds.lock().expect("feeds").push(feed);
    }
    fn run_now(&self, _matches: Box<dyn Fn(&str) -> bool + Send + Sync>) {}
    fn pace(&self, site: &str) -> Line {
        Line::for_site(self.clock.clone(), site)
    }
    fn for_read(&self, _read: Arc<dyn FeedRead>) -> Arc<dyn SourceContext> {
        // Nothing is noted: this read is the report's own. The feeds hold the context weakly, so a fresh
        // one would be gone before they ran; they get this one back through `feeds_context`.
        FEEDS_CONTEXT.with(|c| c.borrow().clone().expect("the reread's context"))
    }
}

thread_local! {
    /// The context the feeds registered on, for their `for_read` (they reach it again through it).
    static FEEDS_CONTEXT: std::cell::RefCell<Option<Arc<dyn SourceContext>>> = const { std::cell::RefCell::new(None) };
}

/// Nothing is asked of the network: no request leaves to say who's asking.
const USER_AGENT: &str = "EdunexPlus (report)";

fn read_six_again(
    input: &ReadAgainInput<'_>,
    reading: &Reading,
    rows: &Arc<Mutex<Vec<SkippedRow>>>,
) -> Result<(), EngineError> {
    let kept: BTreeMap<String, PageAgain> = reading
        .pages
        .iter()
        .map(|p| (normal(&p.path), p.clone()))
        .collect();
    let home = kept.get("/home").map(|p| p.body.clone());
    let transport: Arc<dyn Transport> = Arc::new(KeptSite(kept));
    let at = input.at as Millis;
    let clock: Arc<dyn Clock> = Arc::new(StillClock(at));
    let line = Line::for_site(clock.clone(), "six.itb.ac.id");
    let client = SixClient::new(
        transport.clone(),
        clock.clone(),
        "",
        USER_AGENT,
        line,
        Arc::new(Known::new(reading.who.clone())),
    );
    let six = KeptSix {
        client,
        who: reading.who.clone(),
    };

    if input.feed == "six.status" {
        // As SIX's client reads it: the NIM it knows, or the one on SIX's home page before its first read.
        let nim = match (&reading.who, &home) {
            (Some(who), _) => who.nim.clone(),
            (None, Some(home)) => read_nim(home)?,
            (None, None) => six.who()?.nim,
        };
        let page = six.page(&format!("/app/mahasiswa:{nim}/statusmhs"), false)?;
        rows.lock()
            .expect("rows")
            .extend(read_status_page(&page, &nim)?.skipped);
        return Ok(());
    }
    if input.feed == "six.schedule" {
        read_schedule(&six, at, None)?;
        return Ok(());
    }
    // The other feeds as they're registered: their own code, storing nothing.
    let get = input.get;
    let snapshot: BTreeMap<String, Value> = [
        "six.student",
        "six.schedule",
        "six.checkIn",
        "six.courses",
        "six.transcript",
        "six.progress",
        "six.curriculum",
        "six.krs",
        "six.bills",
    ]
    .iter()
    .filter_map(|name| get(name).map(|v| (name.to_string(), v)))
    .collect();
    let context = Arc::new(RereadContext {
        transport,
        clock,
        get: Box::new(move |name| snapshot.get(name).cloned()),
        rows: rows.clone(),
        feeds: Mutex::new(Vec::new()),
    });
    let as_context: Arc<dyn SourceContext> = context.clone();
    let pages: Arc<dyn SixPages> = Arc::new(six);
    register_six_record_feeds(&as_context, &pages);
    register_six_check_in_feed(&as_context, &pages);
    let feed = context
        .feeds
        .lock()
        .expect("feeds")
        .iter()
        .find(|f| f.name == input.feed)
        .cloned()
        .ok_or_else(|| not_kept(&format!("{} can't be read again", input.feed)))?;
    FEEDS_CONTEXT.with(|c| *c.borrow_mut() = Some(as_context.clone()));
    let result = (feed.run)(&|| true, unnoted());
    FEEDS_CONTEXT.with(|c| *c.borrow_mut() = None);
    result
}

/// The same check, or the same rows for the same reasons (a row cut at its length matches up to the cut).
fn same_outcome(a: &Outcome, b: &Outcome) -> bool {
    a.check == b.check
        && a.rows.len() == b.rows.len()
        && a.rows
            .iter()
            .zip(&b.rows)
            .all(|(x, y)| same_text(&x.row, &y.row) && x.why == y.why)
}

/// As much of a cut row as must match: half of what a reader keeps.
const SAME_FROM: usize = 60;

/// Two rows' words the same, or the same up to where one was cut ("…").
pub fn same_text(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let cut = |text: &str| text.strip_suffix('…').map(str::to_string);
    let (ca, cb) = (cut(a), cut(b));
    if ca.is_none() && cb.is_none() {
        return false;
    }
    let x: Vec<u16> = ca.unwrap_or_else(|| a.to_string()).encode_utf16().collect();
    let y: Vec<u16> = cb.unwrap_or_else(|| b.to_string()).encode_utf16().collect();
    let length = x.len().min(y.len());
    length >= SAME_FROM && x[..length] == y[..length]
}
