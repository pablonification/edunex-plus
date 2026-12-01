//! Talks to SIX (six.itb.ac.id) the way a person would (`six/client.ts`): one page at a time, at least two
//! seconds apart, with the Student's session cookie. A redirect to /login means SIX ended the session; a
//! redirect to a page the app never reads (SIX's Pengkinian Data Induk form) means SIX wants the Student
//! there first; a rate-limit answer (429) leaves SIX alone for at least 15 minutes; a page that came empty
//! or cut short is no answer, never SIX changing (#403, #396, #407).

use super::pages::{SixIdentity, SixPages};
use super::status::{StatusPage, read_nim, read_status_page};
use crate::clock::{Clock, Millis};
use crate::errors::{EngineError, ErrorKind};
use crate::http::network_sign_in::{away_to, refreshes_away};
use crate::http::pace::{Line, Place, pause_for};
use crate::http::transport::{FailReason, Redirect, Request, Transport};
use crate::sources::source::{FeedRead, Noting};
use edunex_core::models::SourceAsks;
use regex::Regex;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use url::Url;

pub const SIX_ORIGIN: &str = "https://six.itb.ac.id";
pub const SIX_HOST: &str = "six.itb.ac.id";
/// Human pace: at most one page every two seconds.
pub const PAGE_GAP_MS: Millis = 2_000;
const TIMEOUT_MS: u64 = 15_000;
const MAX_REDIRECTS: usize = 3;

/// SIX's pages that hold passwords or family data: the app never reads one (as PRIVATE_PAGES in
/// test/kit/privacy-rules.ts).
pub static PRIVATE_PAGES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)controlpanel|datainduk|ktm|pddikti").unwrap());
static SIGNED_IN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)href=["']/logout(?-u:\b)"#).unwrap());
static SIGN_IN_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)href=["'](?:https://six\.itb\.ac\.id)?/login(?-u:\b)"#).unwrap()
});
static PAGE_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*(?:<!doctype html|<html)").unwrap());
static STUDENT_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/app/mahasiswa:[^/]+").unwrap());

/// An answer that starts as a page, or stops within a page's first few letters ("<!DOC").
fn starts_a_page(body: &str) -> bool {
    let text = crate::html::js_trim(body).to_lowercase();
    PAGE_START.is_match(&text) || "<!doctype html".starts_with(&text) || "<html".starts_with(&text)
}

/// Whether a page ends as a whole one: `</html>`, then only whitespace and comments.
fn ends_a_page(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    lower.match_indices("</html").any(|(at, _)| {
        let rest = &body[at + 6..];
        let mut rest = rest.trim_start_matches(crate::html::is_js_space);
        let Some(after) = rest.strip_prefix('>') else {
            return false;
        };
        rest = after;
        loop {
            rest = rest.trim_start_matches(crate::html::is_js_space);
            if rest.is_empty() {
                return true;
            }
            let Some(comment) = rest.strip_prefix("<!--") else {
                return false;
            };
            let Some(end) = comment.find("-->") else {
                return false;
            };
            rest = &comment[end + 3..];
        }
    })
}

/// "/app/mahasiswa:18223901+2026-1/kelas/jadwal/…?bulan=…" → "/kelas/jadwal/…", for status details.
fn label(path: &str) -> String {
    let path = STUDENT_PREFIX.replace(path, "");
    let path = path.split('?').next().unwrap_or("");
    if path.is_empty() {
        "/".into()
    } else {
        path.to_string()
    }
}

/// One status read under way: whoever asks meanwhile waits for it (TS's shared promise). When it lands, its
/// waiters get it one at a time, each let go as far as it can on the clock before the next
/// ([`Clock::settle`]), in TS's order: an answer in the order they began waiting (each goes on to its next
/// page at the same depth of TS's microtasks); a failure by how many async functions it passes through on
/// its way up to the feed's run (`depth`), then by when they began waiting, and each such run ends in that
/// turn ([`crate::sync::scheduler::ends_in_turn`]), which is the order TS plans their retries in.
#[derive(Default)]
struct Flight {
    state: Mutex<FlightState>,
    over: Condvar,
}

#[derive(Default)]
struct FlightState {
    done: Option<Result<StatusPage, EngineError>>,
    /// Each waiter's depth, by ticket (ticket n at n - 1).
    waiting: Vec<u8>,
    /// Tickets let go so far.
    let_go: Vec<bool>,
}

impl Flight {
    /// A place in the queue of waiters. Taken while the flight is still the one being read.
    fn join(&self, depth: u8) -> usize {
        let mut state = self.state.lock().expect("flight");
        state.waiting.push(depth);
        state.let_go.push(false);
        state.waiting.len() - 1
    }

    fn wait(&self, ticket: usize) -> Result<StatusPage, EngineError> {
        let mut state = self.state.lock().expect("flight");
        loop {
            if let Some(result) = &state.done
                && state.let_go[ticket]
            {
                if result.is_err() {
                    crate::sync::scheduler::ends_in_turn();
                }
                return result.clone();
            }
            state = self.over.wait(state).expect("flight");
        }
    }

    /// Hands the result to every waiter, in order. No one joins any more (the flight is no longer listed).
    fn finish(&self, result: Result<StatusPage, EngineError>, clock: &dyn Clock) {
        let order: Vec<usize> = {
            let mut state = self.state.lock().expect("flight");
            let mut order: Vec<usize> = (0..state.waiting.len()).collect();
            if result.is_err() {
                order.sort_by_key(|&ticket| state.waiting[ticket]);
            }
            state.done = Some(result);
            order
        };
        if !order.is_empty() {
            clock.starting();
        }
        for &ticket in &order {
            self.state.lock().expect("flight").let_go[ticket] = true;
            self.over.notify_all();
            clock.settle();
        }
        if !order.is_empty() {
            clock.settled();
        }
    }
}

/// Who is signed in, and the status page being read: one of each per session, shared by every run's view.
#[derive(Default)]
pub struct Known {
    identity: Mutex<Option<SixIdentity>>,
    reading: Mutex<Option<Arc<Flight>>>,
}

impl Known {
    pub fn new(identity: Option<SixIdentity>) -> Self {
        Self {
            identity: Mutex::new(identity),
            reading: Mutex::default(),
        }
    }
}

#[derive(Clone)]
pub struct SixClient {
    transport: Arc<dyn Transport>,
    clock: Arc<dyn Clock>,
    /// The Cookie header that carries the session ("khongguan=…").
    cookie: Arc<str>,
    user_agent: Arc<str>,
    /// SIX's line, shared with the public catalog on the same site.
    line: Line,
    known: Arc<Known>,
    /// Where its pages wait in SIX's line.
    place: Place,
}

impl SixClient {
    pub fn new(
        transport: Arc<dyn Transport>,
        clock: Arc<dyn Clock>,
        cookie: &str,
        user_agent: &str,
        line: Line,
        known: Arc<Known>,
    ) -> Self {
        Self {
            transport,
            clock,
            cookie: cookie.into(),
            user_agent: user_agent.into(),
            line,
            known,
            place: Place::Normal,
        }
    }

    /// This client for one feed run: the same line and session, its pages noted for that run's report.
    pub fn noted(&self, read: Arc<dyn FeedRead>) -> SixClient {
        SixClient {
            transport: Arc::new(Noting::new(self.transport.clone(), read)),
            ..self.clone()
        }
    }

    /// This client with its pages behind the others in SIX's line: the records, after today's pages.
    pub fn behind(&self) -> SixClient {
        SixClient {
            place: Place::Behind,
            ..self.clone()
        }
    }

    /// The student status page, read now: who the Student is, this term and its courses. It also keeps
    /// `who()` current (a new term starts mid-session). Callers meanwhile share this read.
    pub fn status(&self) -> Result<StatusPage, EngineError> {
        let (flight, ticket) = {
            let mut reading = self.known.reading.lock().expect("known");
            match &*reading {
                Some(flight) => (flight.clone(), Some(flight.join(0))),
                None => {
                    let flight = Arc::new(Flight::default());
                    *reading = Some(flight.clone());
                    (flight, None)
                }
            }
        };
        if let Some(ticket) = ticket {
            return flight.wait(ticket);
        }
        let result = self.read_status();
        // Read at once (SIX's line paused): the others asking meanwhile still join it, as in TS.
        self.clock.hold_result();
        *self.known.reading.lock().expect("known") = None;
        flight.finish(result.clone(), self.clock.as_ref());
        result
    }

    fn read_status(&self) -> Result<StatusPage, EngineError> {
        let known = self.known.identity.lock().expect("known").clone();
        let nim = match known {
            Some(identity) => identity.nim,
            None => read_nim(&self.get("/home", false)?)?,
        };
        let status = read_status_page(
            &self.get(&format!("/app/mahasiswa:{nim}/statusmhs"), false)?,
            &nim,
        )?;
        *self.known.identity.lock().expect("known") = Some(SixIdentity {
            nim,
            student_id: status.student.student_id.clone(),
            term: status.student.term.clone(),
        });
        Ok(status)
    }

    fn get(&self, path: &str, popup: bool) -> Result<String, EngineError> {
        self.line
            .turn(self.place, || self.fetch(path, 0, popup, path))
    }

    /// `asked`: the page the app asked for, before any redirect.
    fn fetch(
        &self,
        path: &str,
        redirects: usize,
        popup: bool,
        asked: &str,
    ) -> Result<String, EngineError> {
        if self.line.paused() {
            return Err(EngineError::new(ErrorKind::Offline, "SIX answered 429"));
        }
        self.line.gap(PAGE_GAP_MS);

        let mut request = Request::get(format!("{SIX_ORIGIN}{path}"))
            .header("cookie", &*self.cookie)
            .header("user-agent", &*self.user_agent)
            .header("accept", "text/html,application/xhtml+xml")
            // The pages the readers were checked against; English ones read the same.
            .header("accept-language", "id-ID,id;q=0.9");
        if popup {
            // SIX's timetable loads a class's popup with jQuery, which says so.
            request = request.header("x-requested-with", "XMLHttpRequest");
        }
        request.redirect = Redirect::Manual;
        request.timeout_ms = Some(TIMEOUT_MS);
        let response = self.transport.request(&request).map_err(|error| {
            EngineError::unreachable(if error.reason == FailReason::Timeout {
                "SIX didn't answer in time"
            } else {
                "SIX is unreachable"
            })
        })?;

        let status = response.status;
        let from = format!("{SIX_ORIGIN}{path}");
        if (300..400).contains(&status) {
            let location = response.headers.get("location").map(String::as_str);
            // Off SIX to anywhere but Microsoft's sign-in, carrying the page asked for: the network's own
            // sign-in answered for SIX (#387), not SIX.
            if let Some(gate) = away_to(location, &from, true) {
                return Err(EngineError::unreachable(format!(
                    "The network's sign-in ({gate}) answered for SIX"
                )));
            }
            // To /login, or off SIX to Microsoft's sign-in: the session is over.
            let Some(next) = same_site(location, path) else {
                return Err(EngineError::new(
                    ErrorKind::Unauthorized,
                    "SIX ended the session",
                ));
            };
            // To a page the app never reads: SIX wants the Student there first. That page isn't fetched,
            // so its family data never reaches the app.
            let next_path = next.split('?').next().unwrap_or("");
            if let Some(unread) = PRIVATE_PAGES.find(next_path)
                && !PRIVATE_PAGES.is_match(asked)
            {
                let unread = unread.as_str().to_lowercase();
                let asks = if unread == "datainduk" {
                    SourceAsks::Datainduk
                } else {
                    SourceAsks::Other
                };
                return Err(EngineError::action_needed(
                    asks,
                    format!("SIX sends {} to its {unread} page first", label(asked)),
                ));
            }
            if redirects >= MAX_REDIRECTS {
                return Err(EngineError::new(
                    ErrorKind::Failed,
                    format!("SIX kept redirecting {}", label(path)),
                ));
            }
            return self.fetch(&next, redirects + 1, popup, asked);
        }
        if status == 429 {
            let retry = response.headers.get("retry-after").map(String::as_str);
            self.line.pause(self.clock.now() + pause_for(retry));
            return Err(EngineError::new(ErrorKind::Offline, "SIX answered 429"));
        }
        if status == 401 {
            return Err(EngineError::new(
                ErrorKind::Unauthorized,
                "SIX ended the session",
            ));
        }
        if status >= 500 {
            return Err(EngineError::new(
                ErrorKind::Offline,
                format!("SIX answered {status}"),
            ));
        }
        if status >= 400 {
            return Err(EngineError::new(
                ErrorKind::Failed,
                format!("SIX answered {status} for {}", label(path)),
            ));
        }
        let body = response.body;
        // Campus Wi-Fi that wants its own sign-in first answers for SIX with a page that sends the browser
        // there (#381). A signed-in page (it links to /logout) is SIX's, whatever it refreshes to.
        let signed_in = SIGNED_IN.is_match(&body);
        if !signed_in && let Some(away) = refreshes_away(&body, &from, false) {
            return Err(EngineError::unreachable(format!(
                "The network's sign-in ({away}) answered for SIX"
            )));
        }
        if !signed_in && SIGN_IN_LINK.is_match(&body) {
            return Err(EngineError::new(
                ErrorKind::Unauthorized,
                "SIX showed its sign-in page",
            ));
        }
        // A whole SIX page ends with </html>. One that came empty, or starts as a page and stops partway, was
        // cut short by a connection that dropped, not SIX changing its page: no answer. Not a popup, a piece
        // of a page with no </html> of its own.
        let empty = crate::html::js_trim(&body).is_empty();
        if !popup && (empty || (starts_a_page(&body) && !ends_a_page(&body))) {
            return Err(EngineError::unreachable(format!(
                "SIX's answer for {} came {}",
                label(asked),
                if empty { "empty" } else { "cut short" }
            )));
        }
        Ok(body)
    }
}

/// Where a redirect leads, when it stays on SIX and isn't its sign-in.
fn same_site(location: Option<&str>, from: &str) -> Option<String> {
    let location = location.filter(|l| !l.is_empty())?;
    let url = Url::parse(&format!("{SIX_ORIGIN}{from}"))
        .ok()?
        .join(location)
        .ok()?;
    let on_six =
        url.scheme() == "https" && url.host_str() == Some(SIX_HOST) && url.port().is_none();
    let path = url.path();
    let login = path.len() >= 6
        && path[..6].eq_ignore_ascii_case("/login")
        && !path[6..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
    if !on_six || login {
        return None;
    }
    Some(match url.query() {
        Some(query) if !query.is_empty() => format!("{path}?{query}"),
        _ => path.to_string(),
    })
}

impl SixPages for SixClient {
    /// Who is signed in. While the status page is being read, what it says (a new term) rather than what
    /// was known.
    fn who(&self) -> Result<SixIdentity, EngineError> {
        self.who_within(0)
    }

    fn who_within(&self, depth: u8) -> Result<SixIdentity, EngineError> {
        let waiting = {
            let reading = self.known.reading.lock().expect("known");
            reading
                .as_ref()
                .map(|flight| (flight.clone(), flight.join(depth)))
        };
        if let Some((flight, ticket)) = waiting {
            flight.wait(ticket)?;
        }
        if let Some(identity) = self.known.identity.lock().expect("known").clone() {
            return Ok(identity);
        }
        self.status()?;
        Ok(self
            .known
            .identity
            .lock()
            .expect("known")
            .clone()
            .expect("read with the status page"))
    }

    fn page(&self, path: &str, popup: bool) -> Result<String, EngineError> {
        self.get(path, popup)
    }

    fn for_read(&self, read: Arc<dyn FeedRead>) -> Option<Arc<dyn SixPages>> {
        Some(Arc::new(self.noted(read)))
    }

    fn later(&self) -> Option<Arc<dyn SixPages>> {
        Some(Arc::new(self.behind()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_page_ends_with_html_and_maybe_comments() {
        assert!(ends_a_page("<html><body></body></html>"));
        assert!(ends_a_page(
            "<html></HTML >\n<!-- served in 3 ms -->\n<!---->"
        ));
        assert!(!ends_a_page("<html><body><table><tr><td>1"));
        assert!(!ends_a_page("<html></html><!-- cut"));
        assert!(!ends_a_page("<html></html><div>"));
        assert!(starts_a_page("  <!DOCTYPE html><html>"));
        assert!(starts_a_page("<!DOC"));
        assert!(!starts_a_page("Gateway Timeout"));
    }

    #[test]
    fn labels_say_which_page_without_whose() {
        assert_eq!(
            label("/app/mahasiswa:18223901+2026-1/kelas/jadwal/mahasiswa/1?bulan=202610"),
            "/kelas/jadwal/mahasiswa/1"
        );
        assert_eq!(label("/app/mahasiswa:18223901"), "/");
        assert_eq!(label("/home"), "/home");
    }

    #[test]
    fn a_redirect_stays_on_six_unless_it_goes_to_sign_in() {
        assert_eq!(same_site(Some("/login"), "/home"), None);
        assert_eq!(same_site(Some("/LOGIN/MS365"), "/home"), None);
        assert_eq!(
            same_site(Some("/loginx"), "/home").as_deref(),
            Some("/loginx")
        );
        assert_eq!(
            same_site(Some("https://login.microsoftonline.com/"), "/home"),
            None
        );
        assert_eq!(
            same_site(Some("statusmhs?x=1"), "/app/mahasiswa:1/home").as_deref(),
            Some("/app/mahasiswa:1/statusmhs?x=1")
        );
        assert_eq!(
            same_site(Some("https://six.itb.ac.id:443/a?"), "/home").as_deref(),
            Some("/a")
        );
    }
}
