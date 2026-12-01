//! The bug ledger's rules about the network's own sign-in (campus Wi-Fi that wants a sign-in first, #381, #387),
//! held as properties over SIX's, Edunex's and ITB's clients (`docs/rust/bugs.toml`):
//!
//! - 59a847a9 (#385): a page that only sends the browser on to a network's sign-in answers for SIX: no
//!   connection, never SIX changing or a sign-out, even when the gate's page links to a "/login".
//! - fe5a4a59 (#389): the same for Edunex and ITB's public pages, by a page that refreshes to the gate or a
//!   redirect there the network stack followed, and for SIX by a redirect.

use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::{EngineError, ErrorKind};
use edunex_engine::http::pace::Line;
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::edunex::client::{EDUNEX_API, answer};
use edunex_engine::sources::edunex::schema::Schema;
use edunex_engine::sources::itb::client::PublicClient;
use edunex_engine::sources::six::client::{Known, SIX_HOST, SixClient};
use edunex_engine::sources::six::pages::SixPages;
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

/// A site that answers every request with one response (its `url` empty: where the request went).
struct Answers(Response);

impl Transport for Answers {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let mut response = self.0.clone();
        if response.url.is_empty() {
            response.url = request.url.clone();
        }
        Ok(response)
    }
}

fn response(status: u16, location: Option<&str>, body: &str, url: &str) -> Response {
    let mut headers = BTreeMap::new();
    if let Some(location) = location {
        headers.insert("location".to_string(), location.to_string());
    }
    Response {
        status,
        headers,
        body: body.to_string(),
        url: url.to_string(),
    }
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    edunex_engine::sources::edunex::client::form_encode(text, &mut out);
    out
}

/// A network's sign-in host: never the site's own, never Microsoft's.
fn gate_host() -> impl Strategy<Value = String> {
    (
        "(wifi|login|gate|portal|hotspot|auth)",
        "[a-z]{0,6}",
        "(\\.itb\\.ac\\.id|\\.example|\\.net\\.id|\\.co\\.id)",
        prop::option::of(1024u16..9000),
    )
        .prop_map(|(a, b, tld, port)| match port {
            Some(port) => format!("{a}{b}{tld}:{port}"),
            None => format!("{a}{b}{tld}"),
        })
}

/// The gate's address, carrying the page asked for back the way gates do (query or fragment, encoded or not).
fn gate_address(host: &str, asked: &str, how: u8) -> String {
    match how % 4 {
        0 => format!("https://{host}/login?destination_url={}", encode(asked)),
        1 => format!("http://{host}/?dst={}&x=1", encode(asked)),
        2 => format!("https://{host}/captive#url={}", encode(asked)),
        // Written out as it is, but a "+" (which a query reads as a space) escaped, as a browser sends it.
        _ => format!(
            "https://{host}/login?redirect={}",
            asked.replace('+', "%2B")
        ),
    }
}

/// A page that sends the browser to `to` with a refresh, written a few of the ways pages write it.
fn refresh_page(to: &str, how: u8, sign_in_link: bool) -> String {
    let meta = match how % 4 {
        0 => format!(r#"<meta http-equiv="refresh" content="0; url={to}">"#),
        1 => format!(r#"<META HTTP-EQUIV='Refresh' CONTENT='1;URL={to}'>"#),
        2 => format!(r#"<meta content="0;url={to}" http-equiv="refresh" />"#),
        _ => format!(r#"<meta http-equiv=refresh content="2, {to}">"#),
    };
    let link = if sign_in_link {
        r#"<a href="/login">Sign in</a>"#
    } else {
        ""
    };
    format!("<html><head>{meta}<title>Sign in</title></head><body>{link}</body></html>")
}

fn six_client(answer: Response) -> SixClient {
    let clock = Arc::new(JumpClock(Mutex::new(1_800_000_000_000)));
    SixClient::new(
        Arc::new(Answers(answer)),
        clock.clone(),
        "khongguan=pretend-six-session",
        "EdunexPlus/test",
        Line::for_site(clock, SIX_HOST),
        Arc::new(Known::default()),
    )
}

/// No connection yet, the gate named: never the site changing, failing or ending the session.
fn is_the_gate(error: &EngineError, host: &str, site: &str) -> bool {
    error.kind == ErrorKind::Offline
        && error.unreachable
        && error.message == format!("The network's sign-in ({host}) answered for {site}")
}

const SIX_PAGES: [&str; 4] = [
    "/home",
    "/app/mahasiswa:18223901/statusmhs",
    "/app/mahasiswa:18223901/keuangan",
    "/app/mahasiswa:18223901+2025-1/kelas/jadwal/mahasiswa",
];
const EDUNEX_PATHS: [&str; 3] = ["/course/tasks", "/user/me", "/course/contents"];
const ITB_PAGES: [&str; 2] = [
    "https://www.itb.ac.id/kalender-akademik",
    "https://six.itb.ac.id/pub/kurikulum/2024",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// 59a847a9: a page that refreshes to anywhere off SIX (the network's sign-in), however it's written and
    /// even with a sign-in link of its own, answers for SIX: no connection, never "SIX changed" or a sign-out.
    #[test]
    fn fix_59a847a9_a_page_that_only_sends_six_to_a_networks_sign_in_is_no_connection(
        page in 0usize..SIX_PAGES.len(), host in gate_host(), how in any::<u8>(), carry in any::<u8>(), link in any::<bool>(),
    ) {
        let asked = format!("https://six.itb.ac.id{}", SIX_PAGES[page]);
        // The gate may or may not carry the page asked for: a refresh off SIX is the gate's either way.
        let to = if carry % 3 == 0 { format!("https://{host}/") } else { gate_address(&host, &asked, carry) };
        let body = refresh_page(&to, how, link);
        let error = six_client(response(200, None, &body, "")).page(SIX_PAGES[page], false).unwrap_err();
        prop_assert!(is_the_gate(&error, &host, "SIX"), "{body}\n{error:?}");
    }

    /// fe5a4a59: the network's sign-in answering for SIX (a redirect there), Edunex or ITB's public pages (a
    /// page that refreshes there, or a redirect there the network stack followed), carrying the page asked
    /// for: no connection, the gate named. Never the site changing or a sign-out.
    #[test]
    fn fix_fe5a4a59_the_networks_sign_in_answering_for_any_site_is_no_connection(
        host in gate_host(), how in any::<u8>(), carry in any::<u8>(), followed in any::<bool>(), link in any::<bool>(),
        six_page in 0usize..SIX_PAGES.len(), edunex_path in 0usize..EDUNEX_PATHS.len(), itb_page in 0usize..ITB_PAGES.len(),
    ) {
        // SIX: a redirect to the gate.
        let asked = format!("https://six.itb.ac.id{}", SIX_PAGES[six_page]);
        let gate = gate_address(&host, &asked, carry);
        let error = six_client(response(302, Some(&gate), "", "")).page(SIX_PAGES[six_page], false).unwrap_err();
        prop_assert!(is_the_gate(&error, &host, "SIX"), "{gate}\n{error:?}");

        // Edunex: the gate's page, or a redirect to it already followed.
        let path = EDUNEX_PATHS[edunex_path];
        let url = format!("{EDUNEX_API}{path}");
        let gate = gate_address(&host, &url, carry);
        let got = if followed {
            response(200, None, "<html><body>Sign in to the network</body></html>", &gate)
        } else {
            response(200, None, &refresh_page(&gate, how, link), &url)
        };
        let error = answer(path, &url, &got, &Schema::Unknown).unwrap_err().error;
        prop_assert!(is_the_gate(&error, &host, "Edunex"), "{gate}\n{error:?}");

        // ITB's public pages.
        let url = ITB_PAGES[itb_page];
        let gate = gate_address(&host, url, carry);
        let got = if followed {
            response(200, None, "<html><body>Sign in to the network</body></html>", &gate)
        } else {
            response(200, None, &refresh_page(&gate, how, link), "")
        };
        let clock = Arc::new(JumpClock::default());
        let client = PublicClient::new(Arc::new(Answers(got)), clock, "EdunexPlus/test", "ITB's calendar", 0, None, false);
        let error = client.text(url, "text/html", None).unwrap_err().error;
        prop_assert!(is_the_gate(&error, &host, "ITB's calendar"), "{gate}\n{error:?}");
    }
}
