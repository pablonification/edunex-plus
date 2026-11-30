//! Phase 0 spike: the real sign-in in a native window (no Electron).
//!
//! Opens Edunex's sign-in in a top-level wry window on a throwaway session.
//! When Microsoft hands back, it reads `localStorage.auth` by script for the
//! Edunex token, then opens SIX, waits for the Logout link and reads SIX's
//! session cookie. Both go to the OS keyring. Then one read-only liveness call
//! each (Edunex `GET /login/me`, SIX `GET /home`). It prints only
//! `edunex: ok` / `six: ok` (or what failed), never any data.
//!
//! `signin-spike --check` skips the window and only runs the liveness calls on
//! what the keyring holds. With `SIGNIN_SPIKE_PRETEND=127.0.0.1:<port>` every
//! address goes over plain http through that loopback proxy (the pretend
//! sign-in pages), and the keyring entries get their own service name.

use std::time::{Duration, Instant};

use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{ProxyConfig, ProxyEndpoint, WebViewBuilder};

const READ_EVERY: Duration = Duration::from_millis(400);
/// A read that gets no answer this long is given up (a script run mid-navigation never answers); the next one tries again.
const READ_PATIENCE: Duration = Duration::from_secs(3);
/// Signed in to SIX, yet no session cookie this long: SIX keeps its session some other way now.
const COOKIE_GRACE: Duration = Duration::from_secs(10);
const SIX_SESSION_COOKIE: &str = "khongguan";

/// What the page says when read by script.
const READ_PAGE: &str = r#"JSON.stringify({
  host: location.host,
  path: location.pathname,
  auth: location.host === 'edunex.itb.ac.id' ? window.localStorage.getItem('auth') : null,
  signedIn: Boolean(document.querySelector('a[href^="/logout"]'))
})"#;

struct Setup {
    scheme: &'static str,
    proxy: Option<(String, String)>,
    service: &'static str,
}

impl Setup {
    fn from_env() -> Self {
        match std::env::var("SIGNIN_SPIKE_PRETEND") {
            Ok(addr) => {
                let (host, port) = addr
                    .rsplit_once(':')
                    .expect("SIGNIN_SPIKE_PRETEND is host:port");
                assert!(
                    host == "127.0.0.1" || host == "localhost",
                    "the pretend world is loopback only"
                );
                Setup {
                    scheme: "http",
                    proxy: Some((host.into(), port.into())),
                    service: "edunex-plus-spike-pretend",
                }
            }
            Err(_) => Setup {
                scheme: "https",
                proxy: None,
                service: "edunex-plus-spike",
            },
        }
    }
    fn url(&self, host: &str, path: &str) -> String {
        format!("{}://{host}{path}", self.scheme)
    }
}

#[derive(Debug)]
enum Found {
    Page(String),
}

#[derive(PartialEq)]
enum Phase {
    Edunex,
    Six { signed_in_at: Option<Instant> },
    Done,
}

/// The access token from the website's saved `auth` value (same rule as `readSignInToken`).
fn read_sign_in_token(raw: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let token = value.get("accessToken")?.as_str()?;
    let parts: Vec<&str> = token.split('.').collect();
    let ok = parts.len() == 3
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        });
    ok.then(|| token.to_string())
}

/// SIX's own pages again: not its sign-in, sign-out or public pages (same rule as `isSixAfterSignIn`).
fn is_six_after_sign_in(host: &str, path: &str) -> bool {
    let first = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    host == "six.itb.ac.id" && !matches!(first.as_str(), "login" | "logout" | "pub")
}

/// A script result arrives JSON-encoded; ours is itself a JSON string.
fn parse_page(result: &str) -> Option<serde_json::Value> {
    let outer: serde_json::Value = serde_json::from_str(result).ok()?;
    match outer {
        serde_json::Value::String(inner) => serde_json::from_str(&inner).ok(),
        other => Some(other),
    }
}

fn keyring_entry(setup: &Setup, who: &str) -> keyring::Entry {
    keyring::Entry::new(setup.service, who).unwrap_or_else(|e| {
        eprintln!("keyring: unavailable ({e})");
        std::process::exit(3)
    })
}

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .http_status_as_error(false)
        .user_agent("EdunexPlus/rust-spike (+https://github.com/pablonification/edunex-plus)");
    config.build().into()
}

/// A read-only GET: the real host, or the loopback pretend world (which is told the host it stands in for).
fn get(
    setup: &Setup,
    agent: &ureq::Agent,
    host: &str,
    path: &str,
) -> ureq::RequestBuilder<ureq::typestate::WithoutBody> {
    match &setup.proxy {
        Some((lo, port)) => agent
            .get(&format!("http://{lo}:{port}{path}"))
            .header("x-pretend-host", host),
        None => agent.get(&format!("https://{host}{path}")),
    }
}

/// One read-only call each. Prints only ok / not ok.
fn liveness(setup: &Setup) -> bool {
    let agent = agent();
    let token = keyring_entry(setup, "edunex").get_password().ok();
    let cookie = keyring_entry(setup, "six").get_password().ok();

    let edunex = match &token {
        None => "no session in the keyring".to_string(),
        Some(token) => match get(setup, &agent, "api-edunex.cognisia.id", "/login/me")
            .header("authorization", &format!("Bearer {token}"))
            .header("accept", "application/json")
            .call()
        {
            Ok(r) if r.status() == 200 => "ok".into(),
            Ok(r) => format!("not ok (HTTP {})", r.status().as_u16()),
            Err(e) => format!("not ok ({})", short_error(&e)),
        },
    };
    let six = match &cookie {
        None => "no session in the keyring".to_string(),
        Some(cookie) => match get(setup, &agent, "six.itb.ac.id", "/home")
            .header("cookie", cookie)
            .call()
        {
            Ok(mut r) if r.status() == 200 => {
                let body = r.body_mut().read_to_string().unwrap_or_default();
                if body.contains("href=\"/logout") {
                    "ok".into()
                } else {
                    "not ok (signed out)".into()
                }
            }
            Ok(r) => format!("not ok (HTTP {})", r.status().as_u16()),
            Err(e) => format!("not ok ({})", short_error(&e)),
        },
    };
    println!("edunex: {edunex}");
    println!("six: {six}");
    edunex == "ok" && six == "ok"
}

fn short_error(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            "no connection".into()
        }
        _ => "request failed".into(),
    }
}

fn main() {
    let setup = Setup::from_env();
    if std::env::args().any(|a| a == "--check") {
        std::process::exit(if liveness(&setup) { 0 } else { 1 });
    }
    // Fail before the Student types a password if the keyring can't take the session.
    let _ = keyring_entry(&setup, "edunex");

    let event_loop = EventLoopBuilder::<Found>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Edunex Plus: sign in (Rust)")
        .with_inner_size(tao::dpi::LogicalSize::new(1000.0, 760.0))
        .build(&event_loop)
        .expect("window");

    let mut builder = WebViewBuilder::new()
        .with_incognito(true)
        .with_url(setup.url("sso-edunex.itb.ac.id", "/"));
    if let Some((host, port)) = &setup.proxy {
        builder = builder.with_proxy_config(ProxyConfig::Http(ProxyEndpoint {
            host: host.clone(),
            port: port.clone(),
        }));
    }
    if let Ok(ua) = std::env::var("SIGNIN_SPIKE_UA") {
        builder = builder.with_user_agent(ua);
    }
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder
            .build_gtk(window.default_vbox().expect("gtk box"))
            .expect("webview")
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window).expect("webview");

    let mut phase = Phase::Edunex;
    let mut token: Option<String> = None;
    let mut reading: Option<Instant> = None;
    // Only where the window is (host and path), never what the page holds.
    let debug = std::env::var_os("SIGNIN_SPIKE_DEBUG").is_some();
    let six_home = setup.url("six.itb.ac.id", "/");

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + READ_EVERY);
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::NewEvents(StartCause::Init) => {
                if phase != Phase::Done && reading.is_none_or(|at| at.elapsed() > READ_PATIENCE) {
                    reading = Some(Instant::now());
                    let proxy = proxy.clone();
                    if webview.evaluate_script_with_callback(READ_PAGE, move |r| {
                        let _ = proxy.send_event(Found::Page(r));
                    }).is_err() {
                        reading = None;
                    }
                }
            }
            Event::UserEvent(Found::Page(result)) => {
                reading = None;
                let Some(page) = parse_page(&result) else {
                    if debug { eprintln!("debug: unreadable page ({} bytes)", result.len()); }
                    return;
                };
                let host = page["host"].as_str().unwrap_or("");
                let path = page["path"].as_str().unwrap_or("");
                if debug { eprintln!("debug: on {host}{path}"); }
                match &mut phase {
                    Phase::Edunex => {
                        if let Some(found) = page["auth"].as_str().and_then(read_sign_in_token) {
                            token = Some(found);
                            eprintln!("edunex: signed in, opening SIX");
                            phase = Phase::Six { signed_in_at: None };
                            let _ = webview.load_url(&setup.url("six.itb.ac.id", "/login/MS365"));
                        }
                    }
                    Phase::Six { signed_in_at } => {
                        if !(is_six_after_sign_in(host, path) && page["signedIn"].as_bool() == Some(true)) {
                            return;
                        }
                        let cookies = webview.cookies_for_url(&six_home).unwrap_or_default();
                        let found = cookies.iter().find(|c| c.name() == SIX_SESSION_COOKIE).map(|c| c.value().to_string());
                        let found = found.filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || "_%+/=.-".contains(c)));
                        match found {
                            Some(value) => {
                                let edunex = token.take().expect("edunex token");
                                keyring_entry(&setup, "edunex").set_password(&edunex).expect("keyring write");
                                keyring_entry(&setup, "six").set_password(&format!("{SIX_SESSION_COOKIE}={value}")).expect("keyring write");
                                eprintln!("both sessions saved in the keyring; checking them");
                                phase = Phase::Done;
                                let ok = liveness(&setup);
                                std::process::exit(if ok { 0 } else { 1 });
                            }
                            None => {
                                let since = *signed_in_at.get_or_insert_with(Instant::now);
                                if since.elapsed() > COOKIE_GRACE {
                                    eprintln!("six: signed in, but its session cookie never showed (cookies_for_url)");
                                    std::process::exit(2);
                                }
                            }
                        }
                    }
                    Phase::Done => {}
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                eprintln!("closed before sign-in finished");
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_needs_a_jwt() {
        assert_eq!(
            read_sign_in_token(r#"{"accessToken":"a.b.c"}"#).as_deref(),
            Some("a.b.c")
        );
        assert_eq!(read_sign_in_token(r#"{"accessToken":"nope"}"#), None);
        assert_eq!(read_sign_in_token("not json"), None);
    }

    #[test]
    fn six_pages_after_sign_in() {
        assert!(is_six_after_sign_in("six.itb.ac.id", "/home"));
        assert!(!is_six_after_sign_in("six.itb.ac.id", "/login/MS365"));
        assert!(!is_six_after_sign_in("six.itb.ac.id", "/Logout"));
        assert!(!is_six_after_sign_in("login.microsoftonline.com", "/home"));
    }

    #[test]
    fn script_results_unwrap() {
        let v = parse_page(r#""{\"host\":\"x\"}""#).unwrap();
        assert_eq!(v["host"], "x");
    }
}
