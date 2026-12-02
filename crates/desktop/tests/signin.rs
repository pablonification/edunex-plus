//! The sign-in window end to end, against the pretend sign-in pages (`test/pretend/sign-in-pages.ts`, served as
//! a loopback proxy by `crates/signin-spike/pretend-proxy.ts`): Edunex through the pretend Microsoft, its
//! `localStorage.auth` read by script; then SIX tried quietly on the same Microsoft sign-in, its `khongguan`
//! cookie read once the Logout link shows; both handed to an engine, whose vault keeps them. Never a real host.
//!
//! Needs a display and Node (WebKitGTK draws the window):
//!
//!   xvfb-run -a -s "-screen 0 1280x800x24" env EDUNEX_NODE_BIN=/home/pabs/tools/node22/bin \
//!     cargo test -p edunex-desktop --test signin -- --nocapture
//!
//! Without a display it says so and passes (CI without Xvfb). `EDUNEX_WEBVIEW_BIN=<path>` runs a helper copied
//! out of the shared target dir, which another worktree's build may have replaced.

use edunex_core::models::SourceId;
use edunex_engine::http::transport::{FailReason, NetworkError, Request, Response, Transport};
use edunex_engine::store::{MemoryStorage, MemoryVault, Vault};
use edunex_engine::sync::RealTimers;
use edunex_engine::{Engine, EngineDeps};
use serde_json::json;
use std::io::{BufRead, BufReader};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// What the pretend sign-in hands Edunex's website and SIX (`PRETEND_SIGN_IN_TOKEN`, `PRETEND_SIGN_IN_COOKIE`).
const TOKEN: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiI5MDAwMDEifQ.c2lnbmF0dXJl";
const COOKIE: &str = "khongguan=pretend-six-from-sign-in";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct Killed(Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a loopback port")
        .local_addr()
        .expect("its address")
        .port()
}

fn pretend_pages(port: u16) -> Killed {
    let node = std::env::var("EDUNEX_NODE_BIN")
        .map(|dir| PathBuf::from(dir).join("node"))
        .unwrap_or_else(|_| PathBuf::from("node"));
    let child = Command::new(node)
        .current_dir(repo())
        .arg("crates/signin-spike/pretend-proxy.ts")
        .arg(port.to_string())
        // The pretend Microsoft's password page submits itself: no one types here.
        .env("AUTO_SUBMIT", "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("node runs the pretend sign-in pages");
    let since = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        // Node takes a while to start on a busy box.
        assert!(
            since.elapsed() < Duration::from_secs(120),
            "the pretend pages listen"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    Killed(child)
}

/// No answer from anywhere: the engine takes the session without reading anything.
struct Unplugged;

impl Transport for Unplugged {
    fn request(&self, _: &Request) -> Result<Response, NetworkError> {
        Err(NetworkError::new(FailReason::Offline, "unplugged"))
    }
}

#[test]
fn one_sign_in_captures_edunex_then_six_and_the_engine_keeps_both() {
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        eprintln!("skipped: no display (run under xvfb-run)");
        return;
    }
    let port = free_port();
    let _pages = pretend_pages(port);
    // EDUNEX_WEBVIEW_BIN: this branch's helper copied out of the shared target dir (docs/rust/README.md).
    let bin = std::env::var("EDUNEX_WEBVIEW_BIN")
        .unwrap_or_else(|_| env!("CARGO_BIN_EXE_edunex-plus-webview").to_string());
    let mut helper = Command::new(bin)
        .args(["signin", "edunex", "six"])
        .env("EDUNEX_SIGNIN_PROXY", format!("127.0.0.1:{port}"))
        .env("EDUNEX_SIGNIN_REPORT", "1")
        .env("EDUNEX_SIGNIN_TITLE", "Masuk ke Edunex")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the sign-in window starts");
    let stdout = helper.stdout.take().expect("piped");
    let (lines, heard) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });
    let helper = Killed(helper);
    let mut said = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(150);
    while Instant::now() < deadline {
        match heard.recv_timeout(Duration::from_secs(1)) {
            Ok(line) => {
                eprintln!(
                    "sign-in window: {}",
                    line.split(' ').take(2).collect::<Vec<_>>().join(" ")
                );
                let done = line == "closed";
                said.push(line);
                if done {
                    break;
                }
            }
            Err(_) => continue,
        }
    }
    drop(helper);
    let at = |line: &str| said.iter().position(|l| l == line);
    assert!(
        said.contains(&"closed".to_string()),
        "the window closed by itself: {said:?}"
    );
    assert!(
        !said
            .iter()
            .any(|l| l.starts_with("gave-up") || l.starts_with("failed")),
        "{said:?}"
    );
    // No passkeys offered: Microsoft asks for the password instead (fix c780e77492).
    assert_eq!(at("passkeys edunex off").is_some(), true, "{said:?}");
    // Microsoft handed back: the window hid and said it's finishing, then Edunex's session.
    let finishing = at("step edunex finishing").expect("finishing");
    let edunex = at(&format!("session edunex {TOKEN}")).expect("Edunex's token");
    assert!(finishing < edunex);
    // SIX by itself on the same Microsoft sign-in, with no password asked again.
    let joining = at("step six joining").expect("joining");
    let six = at(&format!("session six {COOKIE}")).expect("SIX's cookie");
    assert!(edunex < joining && joining < six);

    // Handed to the engine: each kept in its vault under the source's name.
    let vault = Arc::new(MemoryVault::default());
    let deps = EngineDeps::new(
        Arc::new(Unplugged),
        Arc::new(RealTimers::new()),
        Arc::new(MemoryStorage::default()),
        vault.clone(),
    );
    let engine = Engine::new(deps);
    engine.load();
    engine
        .sign_in(SourceId::Edunex, &json!({ "token": TOKEN }), None)
        .expect("Edunex's session is taken");
    engine
        .sign_in(SourceId::Six, &json!({ "cookie": COOKIE }), None)
        .expect("SIX's session is taken");
    let kept = |name: &str| {
        vault
            .get(name)
            .expect("the vault reads")
            .unwrap_or_default()
    };
    assert!(kept("edunex.session").contains(TOKEN));
    assert!(kept("six.session").contains(COOKIE));
}
