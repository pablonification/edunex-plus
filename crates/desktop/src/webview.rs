//! The webview window the slice opens on demand: the (pretend) sign-in, or a PDF. A small program of its own, run as
//! a child of the app, so the app's own process never loads WebKitGTK and the window's web processes go with it when
//! it closes. Byte-identical in `bakeoff-gpui` and `bakeoff-slint` (each builds it under its own name).
//!
//!   <bin> signin            a top-level window on a sign-in page served on 127.0.0.1 (never a real host)
//!   <bin> pdf <file.pdf>    a top-level window showing the PDF (WebKitGTK's own PDF.js viewer)
//!
//! Lines on stdout tell the app what happened: `children <pids>` (the web processes, so the app can check they're
//! gone), `signed-in <token>`, `closed`. `BAKEOFF_WEBVIEW_CLOSE_AFTER=<ms>` closes the window by itself (scripted runs).

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::{Duration, Instant};

use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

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

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (title, url, signin) = match args.first().map(String::as_str) {
        Some("signin") => ("Masuk ke Edunex", serve_sign_in_page(), true),
        Some("pdf") => {
            let path =
                std::fs::canonicalize(args.get(1).expect("pdf <file>")).expect("the PDF exists");
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // A leaked title is fine: the process ends with the window.
            (
                &*Box::leak(name.into_boxed_str()),
                format!("file://{}", path.display()),
                false,
            )
        }
        _ => {
            eprintln!("usage: signin | pdf <file.pdf>");
            std::process::exit(2);
        }
    };
    let close_after = std::env::var("BAKEOFF_WEBVIEW_CLOSE_AFTER")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .map(Duration::from_millis);

    let event_loop = EventLoopBuilder::<Wake>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title(title)
        .with_inner_size(tao::dpi::LogicalSize::new(
            if signin { 480.0 } else { 820.0 },
            640.0,
        ))
        .build(&event_loop)
        .expect("a window");
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        WebViewBuilder::new()
            .with_url(&url)
            .build_gtk(window.default_vbox().expect("a GTK box"))
            .expect("a webview")
    };
    #[cfg(not(target_os = "linux"))]
    let webview = WebViewBuilder::new()
        .with_url(&url)
        .build(&window)
        .expect("a webview");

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
