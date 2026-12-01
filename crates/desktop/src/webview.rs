//! The webview windows the app opens on demand (ADR 0019): the (pretend) sign-in, a file in the app's own viewer,
//! or the answer editor. A small program of its own, run as a child of the app, so the app's own process never
//! loads WebKitGTK and the window's web processes go with it when it closes.
//!
//!   <bin> signin                                  a sign-in page served on 127.0.0.1 (never a real host)
//!   <bin> view <file> <name> <kind> [--lang en] [--dark]
//!                                                 the file in the app's viewer (`src/viewer`, a PDF, Word, Excel,
//!                                                 PowerPoint, a picture, text)
//!   <bin> editor [--lang en] [--dark]             the answer editor; its draft comes in on stdin's first line
//!                                                 (`{"title","html"}`)
//!
//! The viewer page (`dist/viewer`, built by `src/viewer/vite.config.ts`) is served by the helper itself over its
//! own `edunex:` protocol, with `session.json` (what to show) and `file` (the file's bytes) beside it: no network
//! port, nothing remote. Links don't navigate the window; new windows aren't opened.
//!
//! Lines on stdout tell the app what happened: `children <pids>` (the web processes, so the app can check they're
//! gone), `signed-in <token>`, `change|save|submit <json text>`, `download`, `link <json url>`, `closed`. Lines on
//! stdin after the first are the app's replies, handed to the page (`window.edunexViewer.receive`), or `close`.
//! `BAKEOFF_WEBVIEW_CLOSE_AFTER=<ms>` closes the window by itself (scripted runs, tests).

use std::borrow::Cow;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Theme, WindowBuilder};
use wry::WebViewBuilder;
use wry::http::{Request, Response, StatusCode, header::CONTENT_TYPE};

/// The pretend sign-in: a page that stores a made-up token in localStorage, as Edunex's own page does.
const SIGN_IN_PAGE: &str = r#"<!doctype html><html lang="id"><meta charset="utf-8"><title>Masuk</title>
<style>body{font:15px system-ui;margin:0;display:grid;place-items:center;height:100vh;background:#f5f5f7;color:#1d1d1f}
main{background:#fff;border:1px solid #e4e4e9;border-radius:12px;padding:28px;width:320px}
h1{font-size:20px;margin:0 0 6px}p{color:#5b5b61;margin:0 0 18px}
button{font:inherit;font-weight:600;border:0;border-radius:8px;background:#2f6feb;color:#fff;padding:9px 14px;width:100%}</style>
<main><h1>Pretend Edunex</h1><p>Made-up sign-in on 127.0.0.1. No real account.</p>
<button id="go" autofocus>Masuk</button></main>
<script>document.getElementById('go').onclick=()=>{localStorage.setItem('auth',JSON.stringify({accessToken:'pretend.pretend.pretend'}));document.querySelector('p').textContent='Signed in.'}</script>"#;

const READ_TOKEN: &str = "JSON.stringify(localStorage.getItem('auth'))";

enum Wake {
    Token(String),
    /// A line from the app.
    Reply(String),
    /// The page said something.
    Page(String),
}

fn serve_sign_in_page() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let addr = listener.local_addr().expect("its address");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut reader = BufReader::new(stream.try_clone().expect("the stream"));
            let mut line = String::new();
            // The request line and headers; every path gets the page.
            while reader.read_line(&mut line).is_ok_and(|n| n > 2) {
                line.clear();
            }
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: text/html; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{SIGN_IN_PAGE}",
                SIGN_IN_PAGE.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    format!("http://{addr}/login")
}

/// The web processes WebKitGTK started for this window (its children in /proc).
fn children() -> Vec<u32> {
    let me = std::process::id();
    let mut out = Vec::new();
    for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        // Field 4 (after the command in parentheses) is the parent's pid.
        let ppid = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().nth(1))
            .and_then(|p| p.parse::<u32>().ok());
        if ppid == Some(me) {
            out.push(pid);
        }
    }
    out
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// Where the viewer page is: `EDUNEX_VIEWER_DIR`; beside the helper (`viewer/`, Windows and the AppImage); the
/// `.deb`'s `../share/edunex-plus/viewer`; a Mac bundle's `../Resources/viewer`; the repository's `dist/viewer`
/// in a development build.
fn viewer_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("EDUNEX_VIEWER_DIR") {
        return PathBuf::from(dir);
    }
    let here = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let candidates = [
        here.join("viewer"),
        here.join("../share/edunex-plus/viewer"),
        here.join("../lib/edunex-plus/viewer"),
        here.join("../Resources/viewer"),
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/viewer")),
    ];
    candidates
        .iter()
        .find(|dir| dir.join("index.html").is_file())
        .cloned()
        .unwrap_or_else(|| candidates[candidates.len() - 1].clone())
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit_once('.').map(|(_, ext)| ext) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("pfb") => "application/x-font-type1",
        _ => "application/octet-stream",
    }
}

/// What the page asks of the helper's protocol: the page's own files, `session.json`, `file`.
struct Served {
    root: PathBuf,
    session: String,
    file: Option<PathBuf>,
}

impl Served {
    fn answer(&self, request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
        let path = request.uri().path().trim_start_matches('/');
        let reply = |status: StatusCode, kind: &str, body: Vec<u8>| {
            Response::builder()
                .status(status)
                .header(CONTENT_TYPE, kind)
                // The page and its parts only: nothing remote, no frames, nothing inline but styles.
                .header(
                    "Content-Security-Policy",
                    "default-src 'self' edunex: http://edunex.viewer; img-src 'self' edunex: http://edunex.viewer blob: data:; style-src 'self' edunex: http://edunex.viewer 'unsafe-inline'; worker-src 'self' edunex: http://edunex.viewer blob:; connect-src 'self' edunex: http://edunex.viewer; frame-src 'none'; object-src 'none'",
                )
                .body(Cow::Owned(body))
                .expect("a response")
        };
        match path {
            "session.json" => reply(
                StatusCode::OK,
                "application/json",
                self.session.clone().into_bytes(),
            ),
            "file" => match self.file.as_ref().map(std::fs::read) {
                Some(Ok(bytes)) => reply(StatusCode::OK, "application/octet-stream", bytes),
                _ => reply(StatusCode::NOT_FOUND, "text/plain", b"no file".to_vec()),
            },
            _ => {
                let relative = Path::new(if path.is_empty() { "index.html" } else { path });
                // Only plain names inside the page's folder.
                if relative
                    .components()
                    .any(|c| !matches!(c, Component::Normal(_)))
                {
                    return reply(StatusCode::FORBIDDEN, "text/plain", Vec::new());
                }
                match std::fs::read(self.root.join(relative)) {
                    Ok(bytes) => reply(StatusCode::OK, content_type(path), bytes),
                    Err(_) => reply(StatusCode::NOT_FOUND, "text/plain", Vec::new()),
                }
            }
        }
    }
}

/// The page's errors, said to the helper (they end up on its stderr, in the app's log).
const PAGE_ERRORS: &str = "(() => { const say = (text) => window.ipc && window.ipc.postMessage(JSON.stringify({ type: 'log', text: String(text).slice(0, 2000) })); addEventListener('error', (e) => say(`${e.message} ${e.filename || (e.target && (e.target.src || e.target.href)) || ''}:${e.lineno || ''}`), true); addEventListener('securitypolicyviolation', (e) => say(`refused by the page's policy: ${e.violatedDirective} ${e.blockedURI}`)); addEventListener('unhandledrejection', (e) => say(e.reason && (e.reason.stack ? `${e.reason.message}\\n${e.reason.stack}` : e.reason))); const error = console.error; console.error = (...a) => { say(a.map((x) => (x && x.stack ? `${x.message}\\n${x.stack}` : x)).join(' ')); error(...a); }; })();";

/// The page's address on this system (wry serves a custom protocol as `http://<name>.<host>` on Windows).
fn page_url() -> &'static str {
    if cfg!(windows) {
        "http://edunex.viewer/index.html"
    } else {
        "edunex://viewer/index.html"
    }
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin"
    } else if cfg!(windows) {
        "win32"
    } else {
        "linux"
    }
}

fn flag(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == name)
        .map(|w| w[1].as_str())
}

/// The page's word to the app, as a line on stdout; `close` closes the window.
fn page_said(raw: &str) -> bool {
    let Ok(message) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    let text = |key: &str| {
        serde_json::to_string(message[key].as_str().unwrap_or_default()).unwrap_or_default()
    };
    match message["type"].as_str() {
        Some("change") => say(&format!("change {}", text("html"))),
        Some("save") => say(&format!("save {}", text("html"))),
        Some("submit") => say(&format!("submit {}", text("html"))),
        Some("download") => say("download"),
        Some("link") => say(&format!("link {}", text("url"))),
        Some("close") => return true,
        // What went wrong in the page, for the app's log (stderr).
        Some("log") => eprintln!(
            "viewer page: {}",
            message["text"].as_str().unwrap_or_default()
        ),
        _ => {}
    }
    false
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lang = if option(&args, "--lang") == Some("en") {
        "en"
    } else {
        "id"
    };
    let dark = flag(&args, "--dark");
    let mut input = BufReader::new(std::io::stdin());
    // (title, url, sign-in?, what the protocol serves)
    let (title, url, signin, served): (String, String, bool, Option<Served>) = match args
        .first()
        .map(String::as_str)
    {
        Some("signin") => ("Masuk ke Edunex".into(), serve_sign_in_page(), true, None),
        Some("view" | "pdf") => {
            let file = std::fs::canonicalize(args.get(1).expect("view <file> <name> <kind>"))
                .expect("the file exists");
            let fallback = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = args
                .get(2)
                .filter(|n| !n.starts_with("--"))
                .cloned()
                .unwrap_or(fallback);
            let kind = args
                .get(3)
                .filter(|k| !k.starts_with("--"))
                .cloned()
                .unwrap_or_else(|| "pdf".into());
            let session = serde_json::json!({ "mode": "file", "name": name, "kind": kind, "lang": lang, "platform": platform() });
            let served = Served {
                root: viewer_dir(),
                session: session.to_string(),
                file: Some(file),
            };
            (name, page_url().into(), false, Some(served))
        }
        Some("editor") => {
            let mut first = String::new();
            let _ = input.read_line(&mut first);
            let draft: serde_json::Value = serde_json::from_str(&first).unwrap_or_default();
            let title = draft["title"].as_str().unwrap_or_default().to_string();
            let session = serde_json::json!({ "mode": "editor", "title": title, "html": draft["html"].as_str().unwrap_or_default(), "lang": lang, "platform": platform() });
            let served = Served {
                root: viewer_dir(),
                session: session.to_string(),
                file: None,
            };
            (title, page_url().into(), false, Some(served))
        }
        _ => {
            eprintln!("usage: signin | view <file> <name> <kind> | editor  [--lang en] [--dark]");
            std::process::exit(2);
        }
    };
    let close_after = std::env::var("BAKEOFF_WEBVIEW_CLOSE_AFTER")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .map(Duration::from_millis);

    let event_loop = EventLoopBuilder::<Wake>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    {
        // The app's replies, a line at a time; the window closes when the app goes.
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            for line in input.lines().map_while(Result::ok) {
                let _ = proxy.send_event(Wake::Reply(line));
            }
            let _ = proxy.send_event(Wake::Reply("close".into()));
        });
    }
    let window = WindowBuilder::new()
        .with_title(title)
        .with_theme(Some(if dark { Theme::Dark } else { Theme::Light }))
        .with_inner_size(tao::dpi::LogicalSize::new(
            if signin { 480.0 } else { 900.0 },
            if signin { 640.0 } else { 720.0 },
        ))
        .build(&event_loop)
        .expect("a window");
    let mut builder = WebViewBuilder::new()
        .with_url(&url)
        .with_devtools(false)
        // Nothing opens a window of its own; a link the page doesn't handle goes nowhere.
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
    if let Some(served) = served {
        let page_proxy = proxy.clone();
        builder = builder
            .with_custom_protocol("edunex".into(), move |_, request| served.answer(&request))
            .with_initialization_script(PAGE_ERRORS)
            .with_navigation_handler(|to| {
                to.starts_with("edunex://") || to.starts_with("http://edunex.")
            })
            .with_ipc_handler(move |message| {
                let _ = page_proxy.send_event(Wake::Page(message.body().clone()));
            });
    }
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder
            .build_gtk(window.default_vbox().expect("a GTK box"))
            .expect("a webview")
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window).expect("a webview");

    let opened = Instant::now();
    let mut said_children = false;
    let mut webview = Some(webview);
    let mut window = Some(window);
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(300));
        let mut close = false;
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. })
            | Event::NewEvents(StartCause::Init) => {
                if !said_children && opened.elapsed() > Duration::from_millis(1500) {
                    said_children = true;
                    let pids: Vec<String> = children().iter().map(u32::to_string).collect();
                    say(&format!("children {}", pids.join(" ")));
                }
                if signin && let Some(view) = &webview {
                    let proxy = proxy.clone();
                    let _ = view.evaluate_script_with_callback(READ_TOKEN, move |raw: String| {
                        let raw: serde_json::Value = serde_json::from_str(&raw).unwrap_or_default();
                        if let Some(text) = raw.as_str()
                            && let Ok(auth) = serde_json::from_str::<serde_json::Value>(text)
                            && let Some(token) = auth["accessToken"].as_str()
                        {
                            let _ = proxy.send_event(Wake::Token(token.to_string()));
                        }
                    });
                }
                if close_after.is_some_and(|after| opened.elapsed() >= after) {
                    close = true;
                }
            }
            Event::UserEvent(Wake::Token(token)) => {
                say(&format!("signed-in {token}"));
                close = true;
            }
            Event::UserEvent(Wake::Page(raw)) => close = page_said(&raw),
            Event::UserEvent(Wake::Reply(line)) => {
                if line.trim() == "close" {
                    close = true;
                } else if let Some(view) = &webview
                    && serde_json::from_str::<serde_json::Value>(&line).is_ok()
                {
                    // Checked as JSON first: only data reaches the page, never script.
                    let _ = view.evaluate_script(&format!(
                        "window.edunexViewer && window.edunexViewer.receive({line})"
                    ));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => close = true,
            _ => {}
        }
        if close && window.is_some() {
            // The webview first, then its window: WebKit's web processes end with them.
            webview.take();
            window.take();
            say("closed");
            *flow = ControlFlow::Exit;
        }
    });
}
