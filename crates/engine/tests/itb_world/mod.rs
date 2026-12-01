//! A pretend for ITB's public pages in memory (`test/pretend/itb.ts`): the academic calendar feed (the
//! goitb.id short link and the file it leads to) and SIX's public catalog (/pub/kur2024…), serving the
//! recorded copies (`test/fixtures/itb`, `test/fixtures/pub`), with ways to change, break or take down a
//! page, and the campus network's own sign-in answering for every site (`test/pretend/network-sign-in.ts`).
//! Feeds run by hand on a clock that jumps to whatever moment a wait asks for.

#![allow(dead_code)]

use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::EngineError;
use edunex_engine::http::transport::{
    FailReason, NetworkError, Redirect, Request, Response, Transport,
};
use edunex_engine::sources::itb::Itb;
use edunex_engine::sources::source::{MemoryContext, Source, SourceContext, unnoted};
use regex::Regex;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const HOUR: Millis = 3_600_000;
pub const DAY: Millis = 24 * HOUR;
/// 2026-10-08 08:12 WIB, the scenarios' "now".
pub const NOW: Millis = 1_791_421_920_000;
/// Where the short link on SIX's home page leads (recorded 2026-10-11).
pub const CALENDAR_FILE_URL: &str =
    "https://publik.akademik.itb.ac.id/Kalender-Pendidikan-20260710.ics";
const ERROR_HTML: &str = "<!DOCTYPE html><html><body><h1>Internal Server Error</h1></body></html>";
pub const NETWORK_SIGN_IN: &str = "https://gate-dev2.itb.ac.id/captive-portal";

/// A clock that moves only when something waits on it.
#[derive(Default)]
pub struct JumpClock(pub Mutex<Millis>);

impl JumpClock {
    pub fn advance(&self, ms: Millis) {
        *self.0.lock().unwrap() += ms;
    }
}

impl Clock for JumpClock {
    fn now(&self) -> Millis {
        *self.0.lock().unwrap()
    }
    fn sleep_until(&self, at: Millis) {
        let mut now = self.0.lock().unwrap();
        *now = (*now).max(at);
    }
    fn real_wait(&self, at: Millis) -> Duration {
        self.sleep_until(at);
        Duration::from_millis(1)
    }
}

pub fn fixture(path: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures")
            .join(path),
    )
    .unwrap()
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum SignIn {
    Page,
    Redirect,
}

#[derive(Debug, Clone)]
pub struct Seen {
    pub at: Millis,
    pub host: String,
    pub path: String,
}

pub struct PretendItb {
    clock: Arc<JumpClock>,
    pub calendar: Mutex<String>,
    pub pages: Mutex<HashMap<String, String>>,
    pub requests: Mutex<Vec<Seen>>,
    faults: Mutex<Vec<(Regex, u16, u32)>>,
    pub offline: Mutex<bool>,
    /// Goes offline once this path has been answered (the connection dropping halfway).
    pub offline_after: Mutex<Option<String>>,
    pub sign_in_first: Mutex<Option<SignIn>>,
}

impl PretendItb {
    pub fn new(clock: Arc<JumpClock>) -> Arc<Self> {
        let mut pages = HashMap::new();
        pages.insert("/pub/kur2024".to_string(), fixture("pub/kur2024.html"));
        for id in ["154", "174", "182"] {
            pages.insert(
                format!("/pub/kur2024/{id}"),
                fixture(&format!("pub/kur2024-{id}.html")),
            );
        }
        Arc::new(Self {
            clock,
            calendar: Mutex::new(fixture("itb/kalender-pendidikan.ics")),
            pages: Mutex::new(pages),
            requests: Mutex::default(),
            faults: Mutex::default(),
            offline: Mutex::new(false),
            offline_after: Mutex::default(),
            sign_in_first: Mutex::default(),
        })
    }

    /// A page that answers this status `times` times.
    pub fn fail(&self, path: &str, status: u16, times: u32) {
        self.faults
            .lock()
            .unwrap()
            .push((Regex::new(path).unwrap(), status, times));
    }

    /// A layout change: SIX renames something the readers rely on.
    pub fn change_layout(&self, path: &str, from: &str, to: &str) {
        let mut pages = self.pages.lock().unwrap();
        let page = pages
            .get_mut(path)
            .unwrap_or_else(|| panic!("No pretend catalog page {path}"));
        *page = page.replace(from, to);
    }

    pub fn page(&self, path: &str) -> String {
        self.pages.lock().unwrap()[path].clone()
    }

    pub fn set_page(&self, path: &str, page: String) {
        self.pages.lock().unwrap().insert(path.to_string(), page);
    }

    pub fn catalog_paths(&self) -> Vec<String> {
        self.seen("six.itb.ac.id")
            .into_iter()
            .map(|s| s.path)
            .collect()
    }

    pub fn seen(&self, host: &str) -> Vec<Seen> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.host == host)
            .cloned()
            .collect()
    }

    fn answer(status: u16, body: &str, url: &str) -> Response {
        Response {
            status,
            headers: BTreeMap::new(),
            body: body.to_string(),
            url: url.to_string(),
        }
    }
}

impl Transport for PretendItb {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let url = url::Url::parse(&request.url).unwrap();
        let host = url.host_str().unwrap_or("").to_string();
        let path = url.path().to_string();
        if *self.offline.lock().unwrap() {
            return Err(NetworkError::new(FailReason::Offline, "offline"));
        }
        if let Some(kind) = *self.sign_in_first.lock().unwrap() {
            let to = format!("{NETWORK_SIGN_IN}?destination_url={}", request.url);
            return Ok(match kind {
                SignIn::Page => Self::answer(
                    200,
                    &format!(
                        "<html><head><meta http-equiv=\"refresh\" content=\"0; url={to}\"></head></html>"
                    ),
                    &request.url,
                ),
                SignIn::Redirect if request.redirect == Redirect::Manual => {
                    Self::answer(302, "", &request.url)
                }
                SignIn::Redirect => Self::answer(
                    200,
                    "<!DOCTYPE html><html><body><form></form></body></html>",
                    &to,
                ),
            });
        }
        self.requests.lock().unwrap().push(Seen {
            at: self.clock.now(),
            host: host.clone(),
            path: path.clone(),
        });
        if self.offline_after.lock().unwrap().as_deref() == Some(&path) {
            *self.offline.lock().unwrap() = true;
        }
        let mut faults = self.faults.lock().unwrap();
        if let Some(fault) = faults
            .iter_mut()
            .find(|(re, _, times)| re.is_match(&path) && *times > 0)
        {
            fault.2 -= 1;
            return Ok(Self::answer(fault.1, ERROR_HTML, &request.url));
        }
        drop(faults);
        if host == "goitb.id" || host == "publik.akademik.itb.ac.id" {
            // The short link redirects to the current file; the transport follows it.
            if request.url != CALENDAR_FILE_URL && path != "/KalenderPendidikan-ics" {
                return Ok(Self::answer(404, "Not Found", &request.url));
            }
            return Ok(Self::answer(
                200,
                &self.calendar.lock().unwrap(),
                CALENDAR_FILE_URL,
            ));
        }
        match self.pages.lock().unwrap().get(&path) {
            Some(page) => Ok(Self::answer(200, page, &request.url)),
            None => Ok(Self::answer(404, "<h1>Not Found</h1>", &request.url)),
        }
    }
}

/// ITB's source started on a context over the pretend: one launch of the app.
pub struct Launch {
    pub itb: Arc<PretendItb>,
    pub clock: Arc<JumpClock>,
    pub context: Arc<MemoryContext>,
}

impl Launch {
    /// A first launch at `NOW`, with these datasets already saved.
    pub fn new(saved: &[(&str, Value)]) -> Self {
        let clock = Arc::new(JumpClock(Mutex::new(NOW)));
        let itb = PretendItb::new(clock.clone());
        Self::with(
            itb,
            clock,
            saved
                .iter()
                .map(|(n, v)| (n.to_string(), v.clone()))
                .collect(),
        )
    }

    pub fn with(
        itb: Arc<PretendItb>,
        clock: Arc<JumpClock>,
        saved: BTreeMap<String, Value>,
    ) -> Self {
        let context = MemoryContext::new(itb.clone(), clock.clone());
        for (name, value) in saved {
            context.put(&name, value);
        }
        let shared: Arc<dyn SourceContext> = context.clone();
        Itb.start(shared, &Value::Null, false).unwrap();
        Self {
            itb,
            clock,
            context,
        }
    }

    /// The app opened again on what this launch saved.
    pub fn again(&self) -> Self {
        Self::with(
            self.itb.clone(),
            self.clock.clone(),
            self.context.datasets(),
        )
    }

    pub fn run(&self, feed: &str) -> Result<(), EngineError> {
        self.context.run(feed)
    }

    /// Runs a feed while `current` holds.
    pub fn run_while(&self, feed: &str, current: &dyn Fn() -> bool) -> Result<(), EngineError> {
        let feed = self.context.feed_named(feed).unwrap();
        (feed.run)(current, unnoted())
    }

    pub fn dataset(&self, name: &str) -> Option<Value> {
        self.context.datasets().get(name).cloned()
    }

    pub fn wait(&self, ms: Millis) {
        self.clock.advance(ms);
    }
}
