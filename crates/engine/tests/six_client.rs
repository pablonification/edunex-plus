//! The SIX client (`six/client.ts`) against in-memory SIX answers: which answers count as cut short
//! (`test/engine/six-cut-short.test.ts`), sessions, redirects and the human pace
//! (`test/engine/six-session.test.ts`, "human pace", "SIX pages for other readers").

use edunex_core::models::SourceAsks;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::{Detail, EngineError, ErrorKind};
use edunex_engine::http::pace::Line;
use edunex_engine::http::transport::{FailReason, NetworkError, Request, Response, Transport};
use edunex_engine::sources::six::client::{Known, SIX_HOST, SixClient};
use edunex_engine::sources::six::pages::{SixIdentity, SixPages};
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A clock whose time jumps to whatever moment a waiter waits for: every wait is instant, and the order of
/// moments is kept.
#[derive(Default)]
struct JumpClock(Mutex<Millis>);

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

impl JumpClock {
    fn advance(&self, ms: Millis) {
        *self.0.lock().unwrap() += ms;
    }
}

type Answer = dyn Fn(&Request, &str) -> Result<Response, NetworkError> + Send + Sync;

/// SIX in memory: answers by path, noting when each request came (and taking `latency` to answer).
struct Six {
    clock: Arc<JumpClock>,
    answer: Box<Answer>,
    latency: Mutex<Millis>,
    seen: Mutex<Vec<(Millis, Request)>>,
}

impl Transport for Six {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        self.seen
            .lock()
            .unwrap()
            .push((self.clock.now(), request.clone()));
        let path = request
            .url
            .strip_prefix("https://six.itb.ac.id")
            .unwrap_or(&request.url)
            .to_string();
        let latency = *self.latency.lock().unwrap();
        self.clock.advance(latency);
        (self.answer)(request, &path)
    }
}

fn ok(body: &str) -> Result<Response, NetworkError> {
    Ok(Response {
        status: 200,
        headers: BTreeMap::new(),
        body: body.to_string(),
        url: String::new(),
    })
}

fn status(code: u16, headers: &[(&str, &str)]) -> Result<Response, NetworkError> {
    Ok(Response {
        status: code,
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
        body: String::new(),
        url: String::new(),
    })
}

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/six")
            .join(name),
    )
    .unwrap()
}

/// The recorded pages by path, as the pretend SIX serves them.
fn recorded(_request: &Request, path: &str) -> Result<Response, NetworkError> {
    let bare = path.split('?').next().unwrap_or("");
    let file = match bare {
        "/home" => "home.html",
        p if p.ends_with("/statusmhs") => "statusmhs.html",
        p if p.ends_with("/keuangan") => "keuangan.html",
        p if p.contains("/kelas/jadwal/") => "kelas-jadwal-mahasiswa-2021000001.html",
        _ => return status(404, &[]),
    };
    ok(&fixture(file))
}

struct World {
    clock: Arc<JumpClock>,
    six: Arc<Six>,
    client: SixClient,
}

fn world(
    answer: impl Fn(&Request, &str) -> Result<Response, NetworkError> + Send + Sync + 'static,
) -> World {
    let clock = Arc::new(JumpClock::default());
    clock.advance(1_800_000_000_000);
    let six = Arc::new(Six {
        clock: clock.clone(),
        answer: Box::new(answer),
        latency: Mutex::new(0),
        seen: Mutex::default(),
    });
    let line = Line::for_site(clock.clone(), SIX_HOST);
    let client = SixClient::new(
        six.clone(),
        clock.clone(),
        "khongguan=pretend-six-session",
        "EdunexPlus/test",
        line,
        Arc::new(Known::default()),
    );
    World { clock, six, client }
}

fn verdict(result: Result<String, EngineError>) -> String {
    match result {
        Ok(html) => html,
        Err(error) => format!("{:?}: {}", error.kind, error.message),
    }
}

/// How the client takes `body`, answered with 200 for a page (`take` in six-cut-short.test.ts).
fn take(body: &str, popup: bool) -> String {
    let body = body.to_string();
    let w = world(move |_, _| ok(&body));
    verdict(w.client.page("/app/mahasiswa:18223901/keuangan", popup))
}

const WHOLE: &str =
    r#"<!DOCTYPE html><html><body><a href="/logout">Logout</a><table></table></body></html>"#;

#[test]
fn a_page_that_starts_and_never_ends_or_came_empty_is_no_answer() {
    assert_eq!(
        take("", false),
        "Offline: SIX's answer for /keuangan came empty"
    );
    assert_eq!(
        take("  \n ", false),
        "Offline: SIX's answer for /keuangan came empty"
    );
    assert_eq!(
        take(&WHOLE[..60], false),
        "Offline: SIX's answer for /keuangan came cut short"
    );
    assert_eq!(
        take("<!DOC", false),
        "Offline: SIX's answer for /keuangan came cut short"
    );
    let inside = format!(
        "{}<script>w.document.write(\"</html>\")</script><table>",
        &WHOLE[..60]
    );
    assert_eq!(
        take(&inside, false),
        "Offline: SIX's answer for /keuangan came cut short"
    );
}

#[test]
fn a_whole_page_reads_with_space_or_a_comment_after_its_end() {
    assert_eq!(take(WHOLE, false), WHOLE);
    let spaced = format!("\n  {WHOLE}\n<!-- served in 12 ms -->\n");
    assert_eq!(take(&spaced, false), spaced);
    assert_eq!(
        take("Service temporarily unavailable", false),
        "Service temporarily unavailable"
    );
    let started = std::time::Instant::now();
    let many = format!("{WHOLE}{}", "<!-- x -->".repeat(2000));
    assert_eq!(take(&many, false), many);
    assert_eq!(
        take(&format!("{many}!"), false),
        "Offline: SIX's answer for /keuangan came cut short"
    );
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_popup_is_a_piece_of_a_page_never_cut_short() {
    let popup = "<table><tr><th>Pertemuan</th></tr></table>";
    assert_eq!(take(popup, true), popup);
}

#[test]
fn every_request_carries_the_session_and_says_who_the_app_is() {
    let w = world(recorded);
    w.client
        .page("/app/mahasiswa:18223901/keuangan", false)
        .unwrap();
    w.client
        .page("/app/mahasiswa:18223901/keuangan", true)
        .unwrap();
    let seen = w.six.seen.lock().unwrap();
    let header = |r: &Request, name: &str| {
        r.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.clone())
    };
    for (_, request) in seen.iter() {
        assert_eq!(
            header(request, "cookie").as_deref(),
            Some("khongguan=pretend-six-session")
        );
        assert_eq!(
            header(request, "user-agent").as_deref(),
            Some("EdunexPlus/test")
        );
        assert_eq!(request.timeout_ms, Some(15_000));
    }
    assert_eq!(header(&seen[0].1, "x-requested-with"), None);
    assert_eq!(
        header(&seen[1].1, "x-requested-with").as_deref(),
        Some("XMLHttpRequest")
    );
}

#[test]
fn who_is_signed_in_and_the_same_polite_line() {
    let w = world(recorded);
    let client = Arc::new(w.client.clone());
    let threads: Vec<_> = (0..3)
        .map(|i| {
            let client = client.clone();
            std::thread::spawn(move || match i {
                1 => client
                    .page("/app/mahasiswa:18223901/keuangan", false)
                    .map(|html| html.contains("Keuangan").to_string()),
                _ => client.who().map(|who| format!("{who:?}")),
            })
        })
        .collect();
    let results: Vec<String> = threads
        .into_iter()
        .map(|t| t.join().unwrap().unwrap())
        .collect();
    let who = SixIdentity {
        nim: "18223901".into(),
        student_id: "2021000001".into(),
        term: "2026-1".into(),
    };
    assert_eq!(results[0], format!("{who:?}"));
    assert_eq!(results[2], results[0]);
    assert_eq!(results[1], "true");
    // Home, status and the bills: the second `who` waited for the first's read.
    let starts: Vec<Millis> = w
        .six
        .seen
        .lock()
        .unwrap()
        .iter()
        .map(|(at, _)| *at)
        .collect();
    assert_eq!(starts.len(), 3);
    for pair in starts.windows(2) {
        assert!(pair[1] - pair[0] >= 2_000, "{starts:?}");
    }
}

#[test]
fn an_ended_session_is_unauthorized_and_a_missing_page_fails_plainly() {
    let w = world(recorded);
    let missing = w
        .client
        .page("/app/mahasiswa:18223901/nothing-here", false)
        .unwrap_err();
    assert_eq!(
        (missing.kind, missing.message.as_str()),
        (ErrorKind::Failed, "SIX answered 404 for /nothing-here")
    );
    let w = world(|_, _| status(302, &[("location", "https://six.itb.ac.id/login")]));
    assert_eq!(
        w.client.page("/home", false).unwrap_err().kind,
        ErrorKind::Unauthorized
    );
    let w = world(|_, _| {
        status(
            302,
            &[(
                "location",
                "https://login.microsoftonline.com/common/oauth2",
            )],
        )
    });
    assert_eq!(
        w.client.page("/home", false).unwrap_err().kind,
        ErrorKind::Unauthorized
    );
    let w = world(|_, _| status(401, &[]));
    assert_eq!(
        w.client.page("/home", false).unwrap_err().kind,
        ErrorKind::Unauthorized
    );
    // SIX showing its sign-in page instead of a redirect ends the session too.
    let w = world(|_, _| ok(r#"<html><a href="/login/MS365">Login dengan ITB Account</a></html>"#));
    let shown = w.client.page("/home", false).unwrap_err();
    assert_eq!(
        (shown.kind, shown.message.as_str()),
        (ErrorKind::Unauthorized, "SIX showed its sign-in page")
    );
}

#[test]
fn a_redirect_to_a_page_the_app_never_reads_stops_there_unread() {
    for (to, asks) in [
        (
            "/app/mahasiswa:18223901/statusmhs/datainduk/edit/2021000001",
            SourceAsks::Datainduk,
        ),
        (
            "/app/mahasiswa:18223901/controlpanel/password",
            SourceAsks::Other,
        ),
        (
            "/app/mahasiswa:18223901/statusmhs/ktm/pilihan/2021000001",
            SourceAsks::Other,
        ),
        (
            "/app/mahasiswa:18223901/statusmhs/pddikti/2021000001",
            SourceAsks::Other,
        ),
    ] {
        let to = to.to_string();
        let w = world(move |request, path| {
            if path.ends_with("/keuangan") {
                status(302, &[("location", &to)])
            } else {
                recorded(request, path)
            }
        });
        let error = w
            .client
            .page("/app/mahasiswa:18223901/keuangan", false)
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::ActionNeeded);
        assert_eq!(error.detail, Detail::ActionNeeded(asks));
        let seen: Vec<String> = w
            .six
            .seen
            .lock()
            .unwrap()
            .iter()
            .map(|(_, r)| r.url.clone())
            .collect();
        assert_eq!(
            seen,
            ["https://six.itb.ac.id/app/mahasiswa:18223901/keuangan"]
        );
    }
    let w = world(|_, _| {
        status(
            302,
            &[("location", "/app/mahasiswa:1/statusmhs/datainduk/edit/1")],
        )
    });
    let error = w
        .client
        .page("/app/mahasiswa:1/statusmhs", false)
        .unwrap_err();
    assert_eq!(
        error.message,
        "SIX sends /statusmhs to its datainduk page first"
    );
}

#[test]
fn redirects_within_six_are_followed_a_few_times() {
    let w = world(|request, path| match path {
        "/a" => status(302, &[("location", "/b")]),
        "/b" => status(301, &[("location", "https://six.itb.ac.id/keuangan?x=1")]),
        _ => recorded(request, "/app/mahasiswa:1/keuangan"),
    });
    assert!(w.client.page("/a", false).unwrap().contains("Keuangan"));
    let w = world(|_, _| status(302, &[("location", "/again")]));
    let error = w.client.page("/loop", false).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::Failed, "SIX kept redirecting /again")
    );
    assert_eq!(w.six.seen.lock().unwrap().len(), 4);
}

#[test]
fn the_networks_own_sign_in_answering_for_six_is_no_connection() {
    let gate = "https://wifi.itb.ac.id/login?destination_url=https%3A%2F%2Fsix.itb.ac.id%2Fhome";
    let w = world(move |_, _| status(302, &[("location", gate)]));
    let error = w.client.page("/home", false).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Offline);
    assert!(error.unreachable);
    assert_eq!(
        error.message,
        "The network's sign-in (wifi.itb.ac.id) answered for SIX"
    );
    let w = world(|_, _| {
        ok(
            r#"<html><head><meta http-equiv="refresh" content="0;url=https://gate.example/"></head><a href="/login">x</a></html>"#,
        )
    });
    let error = w.client.page("/home", false).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (
            ErrorKind::Offline,
            "The network's sign-in (gate.example) answered for SIX"
        )
    );
}

#[test]
fn no_answer_and_six_down_are_offline() {
    let w = world(|_, _| Err(NetworkError::new(FailReason::Timeout, "slow")));
    let error = w.client.page("/home", false).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str(), error.unreachable),
        (ErrorKind::Offline, "SIX didn't answer in time", true)
    );
    let w = world(|_, _| Err(NetworkError::new(FailReason::Offline, "no route")));
    assert_eq!(
        w.client.page("/home", false).unwrap_err().message,
        "SIX is unreachable"
    );
    let w = world(|_, _| status(503, &[]));
    let error = w.client.page("/home", false).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str(), error.unreachable),
        (ErrorKind::Offline, "SIX answered 503", false)
    );
}

#[test]
fn a_rate_limit_leaves_six_alone_for_at_least_15_minutes_then_recovers() {
    let limited = Arc::new(Mutex::new(1));
    let left = limited.clone();
    let w = world(move |request, path| {
        let mut left = left.lock().unwrap();
        if *left > 0 {
            *left -= 1;
            return status(429, &[("retry-after", "60")]);
        }
        recorded(request, path)
    });
    let at = w.clock.now();
    let error = w.client.page("/home", false).unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::Offline, "SIX answered 429")
    );
    // Nothing reaches SIX while it's paused.
    w.clock.advance(14 * 60_000);
    assert_eq!(
        w.client.page("/home", false).unwrap_err().message,
        "SIX answered 429"
    );
    assert_eq!(w.six.seen.lock().unwrap().len(), 1);
    w.clock.advance(60_000 + 1);
    assert!(w.client.page("/home", false).is_ok());
    let seen = w.six.seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].0 >= at + 15 * 60_000);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// No two SIX requests start less than two seconds apart, however feeds interleave, whatever their place
    /// in the line, and however slowly SIX answers. (A shrunk case once failed when the test itself moved
    /// SIX's clock between a request's start and its sending: feeds now start apart in real time.)
    #[test]
    fn no_two_six_requests_start_less_than_two_seconds_apart(
        feeds in proptest::collection::vec((0u8..3, 0usize..4, 0u64..3_000), 1..8),
        latency in 0i64..3_000,
    ) {
        let w = world(recorded);
        *w.six.latency.lock().unwrap() = latency;
        let threads: Vec<_> = feeds
            .into_iter()
            .map(|(place, pages, pause)| {
                let client = match place {
                    0 => w.client.clone(),
                    1 => w.client.behind(),
                    _ => w.client.clone(),
                };
                std::thread::spawn(move || {
                    // Feeds start in any order (real time: SIX's clock is only moved by waiting and answering).
                    std::thread::sleep(Duration::from_micros(pause));
                    for _ in 0..pages {
                        let _ = client.page("/app/mahasiswa:18223901/keuangan", false);
                    }
                    let _ = client.who();
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        let starts: Vec<Millis> = w.six.seen.lock().unwrap().iter().map(|(at, _)| *at).collect();
        for pair in starts.windows(2) {
            prop_assert!(pair[1] - pair[0] >= 2_000, "{:?}", starts);
        }
    }
}
