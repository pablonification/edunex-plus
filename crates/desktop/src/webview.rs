//! The webview windows the app opens on demand: the sign-in, or a PDF. A small program of its own, run as a
//! child of the app, so the app's own process never loads WebKitGTK and the window's web processes go with it
//! when it closes.
//!
//!   <bin> signin <edunex|six> [<six|edunex>]   the sign-in window (src/desktop/signin-flow.ts): the first
//!                                               system, then the other one tried quietly on the same
//!                                               Microsoft sign-in
//!   <bin> pdf <file.pdf>                        a top-level window showing the PDF (WebKitGTK's own viewer)
//!
//! The sign-in runs on a throwaway profile (an ephemeral web context: nothing is written to disk, and it's gone
//! with the process). Edunex's session is its website's `localStorage.auth`, read by script; SIX's is its
//! `khongguan` cookie (`cookies_for_url`) once a signed-in page shows its Logout link.
//!
//! Lines on stdout tell the app what happened: `children <pids>`, `step <system> finishing|slow|joining|none`,
//! `session <system> <session>`, `gave-up <system>`, `failed <system>`, `passkeys <system> on|off` (with
//! `EDUNEX_SIGNIN_REPORT=1`), `closed`. Lines on stdin: `adopt` (the Student asked for the quiet try: show it
//! when it needs them), `stop`.
//!
//! `EDUNEX_SIGNIN_PROXY=127.0.0.1:<port>`: every address over plain http through that loopback proxy (the
//! pretend sign-in pages, `test/pretend/sign-in-pages.ts`); tests never reach a real host.
//! `EDUNEX_SIGNIN_TITLE`: the window's title. `BAKEOFF_WEBVIEW_CLOSE_AFTER=<ms>` closes it by itself.

#[path = "shell/capture.rs"]
mod capture;

use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use capture::{Flow, Move, Phase, Reads, System};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{PageLoadEvent, ProxyConfig, ProxyEndpoint, WebViewBuilder};

enum Wake {
    Page(u64, String),
    Going(String),
    Loaded(String),
    Adopt,
    Stop,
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

/// Where addresses go: the real https hosts, or the loopback pretend world over http.
struct Setup {
    scheme: &'static str,
    proxy: Option<(String, String)>,
}

impl Setup {
    fn from_env() -> Setup {
        match std::env::var("EDUNEX_SIGNIN_PROXY") {
            Ok(addr) => {
                let (host, port) = addr
                    .rsplit_once(':')
                    .expect("EDUNEX_SIGNIN_PROXY is host:port");
                assert!(
                    host == "127.0.0.1" || host == "localhost",
                    "the pretend world is loopback only"
                );
                Setup {
                    scheme: "http",
                    proxy: Some((host.into(), port.into())),
                }
            }
            Err(_) => Setup {
                scheme: "https",
                proxy: None,
            },
        }
    }
    fn url(&self, (host, path): (&str, &str)) -> String {
        format!("{}://{host}{path}", self.scheme)
    }
}

fn host_of(url: &str) -> Option<String> {
    let rest = url.split_once("://")?.1;
    let host = rest.split(['/', '?', '#']).next()?;
    Some(host.split('@').next_back()?.to_string())
}

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("signin") => sign_in(&args[1..]),
        Some("pdf") => pdf(args.get(1).expect("pdf <file>")),
        _ => {
            eprintln!("usage: signin <edunex|six> [<six|edunex>] | pdf <file.pdf>");
            std::process::exit(2);
        }
    }
}

fn close_after() -> Option<Duration> {
    std::env::var("BAKEOFF_WEBVIEW_CLOSE_AFTER")
        .ok()
        .and_then(|ms| ms.parse::<u64>().ok())
        .map(Duration::from_millis)
}

fn sign_in(args: &[String]) {
    let first = args
        .first()
        .and_then(|s| System::of(s))
        .expect("signin <edunex|six>");
    let then = args.get(1).and_then(|s| System::of(s));
    let setup = Setup::from_env();
    let report = std::env::var("EDUNEX_SIGNIN_REPORT").is_ok_and(|v| v == "1");
    let title = std::env::var("EDUNEX_SIGNIN_TITLE").unwrap_or_else(|_| "Edunex Plus".into());
    let close_after = close_after();

    let event_loop = EventLoopBuilder::<Wake>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // The app's word: adopt the quiet try, or stop.
    {
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let wake = match line.trim() {
                    "adopt" => Wake::Adopt,
                    "stop" => Wake::Stop,
                    _ => continue,
                };
                if proxy.send_event(wake).is_err() {
                    break;
                }
            }
            // The app went away: so does the window.
            let _ = proxy.send_event(Wake::Stop);
        });
    }
    let window = WindowBuilder::new()
        .with_title(&title)
        .with_inner_size(tao::dpi::LogicalSize::new(480.0, 700.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(380.0, 520.0))
        .with_visible(false)
        .build(&event_loop)
        .expect("a window");

    let mut builder = WebViewBuilder::new()
        // The throwaway profile: in memory only, gone with this process.
        .with_incognito(true)
        .with_url(setup.url(first.start_path()));
    for script in capture::page_scripts(std::env::consts::OS) {
        builder = builder.with_initialization_script(script);
    }
    if let Some((host, port)) = &setup.proxy {
        builder = builder.with_proxy_config(ProxyConfig::Http(ProxyEndpoint {
            host: host.clone(),
            port: port.clone(),
        }));
    }
    {
        let proxy = proxy.clone();
        builder = builder.with_navigation_handler(move |url| {
            let _ = proxy.send_event(Wake::Going(url));
            true
        });
    }
    {
        let proxy = proxy.clone();
        builder = builder.with_on_page_load_handler(move |event, url| {
            let _ = proxy.send_event(match event {
                PageLoadEvent::Started => Wake::Going(url),
                PageLoadEvent::Finished => Wake::Loaded(url),
            });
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
    let since = move || opened.elapsed();
    let mut said_children = false;
    let mut shown = false;
    let mut flow = Flow::new(first, false, Duration::ZERO);
    let mut reads = Reads::default();
    let mut page_still = false;
    let mut said_passkeys = false;
    let mut signed_in_at: Option<Duration> = None;
    let mut pending_then = then;
    let mut adopted_early = false;
    let mut webview = Some(webview);
    let mut window = Some(window);
    let six_home = setup.url(("six.itb.ac.id", "/"));

    event_loop.run(move |event, _, control| {
        *control = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100));
        let now = since();
        let mut close = false;
        // What to do with the window: show, hide.
        let mut visible: Option<bool> = None;
        // The session read, and the system moving on.
        let mut found: Option<String> = None;
        let mut give_up = false;
        let mut failed = false;
        let mut stop = false;
        match event {
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::NewEvents(StartCause::Init) => {
                if !said_children && now > Duration::from_millis(1500) {
                    said_children = true;
                    let pids: Vec<String> = children().iter().map(u32::to_string).collect();
                    say(&format!("children {}", pids.join(" ")));
                }
                if !flow.quiet && flow.phase == Phase::Student && !shown && now >= capture::SHOW_ANYWAY {
                    visible = Some(true);
                }
                match flow.tick(now, page_still) {
                    Move::Slow => {
                        say(&format!("step {} slow", flow.system.id()));
                        visible = Some(true);
                    }
                    Move::GiveUp => give_up = true,
                    _ => {}
                }
                if let (Some(view), Some(id)) = (&webview, reads.due(now)) {
                    let proxy = proxy.clone();
                    let started = view.evaluate_script_with_callback(capture::READ_PAGE, move |r| {
                        let _ = proxy.send_event(Wake::Page(id, r));
                    });
                    if started.is_err() {
                        reads.failed(id);
                    }
                }
                if close_after.is_some_and(|after| now >= after) {
                    close = true;
                }
            }
            Event::UserEvent(Wake::Going(url)) => {
                page_still = false;
                if let Some(host) = host_of(&url) {
                    match flow.going(&host, now) {
                        Move::HandedBack => {
                            if !flow.quiet {
                                say(&format!("step {} finishing", flow.system.id()));
                            }
                            visible = Some(false);
                        }
                        Move::BackWithStudent => {
                            say(&format!("step {} none", flow.system.id()));
                            if !flow.quiet {
                                visible = Some(true);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(Wake::Loaded(url)) => {
                page_still = true;
                if let Some(host) = host_of(&url) {
                    let _ = flow.going(&host, now);
                }
                if !flow.quiet && flow.phase == Phase::Student && !shown {
                    visible = Some(true);
                }
            }
            Event::UserEvent(Wake::Page(id, result)) => {
                if reads.answered(id)
                    && let Some(page) = capture::parse_page(&result)
                {
                    let host = page["host"].as_str().unwrap_or("");
                    let path = page["path"].as_str().unwrap_or("");
                    if report && !said_passkeys {
                        said_passkeys = true;
                        let on = page["passkeys"].as_bool().unwrap_or(false);
                        say(&format!("passkeys {} {}", flow.system.id(), if on { "on" } else { "off" }));
                    }
                    match flow.system {
                        System::Edunex => {
                            found = page["auth"].as_str().and_then(capture::read_sign_in_token);
                        }
                        System::Six => {
                            if capture::is_six_after_sign_in(host, path) && page["signedIn"].as_bool() == Some(true) {
                                let cookies = webview
                                    .as_ref()
                                    .and_then(|v| v.cookies_for_url(&six_home).ok())
                                    .unwrap_or_default();
                                found = capture::read_six_session(
                                    cookies.iter().map(|c| (c.name(), c.value())),
                                );
                                if found.is_none() {
                                    let at = *signed_in_at.get_or_insert(now);
                                    if now.saturating_sub(at) > capture::COOKIE_GRACE {
                                        failed = true;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Event::UserEvent(Wake::Adopt) => {
                if flow.quiet {
                    flow.adopt();
                    if flow.phase != Phase::Finishing {
                        visible = Some(true);
                    }
                } else if pending_then.is_some() {
                    // Asked for before its turn: the other system's window will be the Student's.
                    adopted_early = true;
                }
            }
            Event::UserEvent(Wake::Stop) => stop = true,
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => give_up = true,
            _ => {}
        }

        if let Some(session) = found {
            say(&format!("session {} {session}", flow.system.id()));
            match pending_then.take() {
                // On to the other system, on the same Microsoft sign-in.
                Some(system) => {
                    let quiet = !adopted_early;
                    flow = Flow::new(system, quiet, now);
                    reads = Reads::default();
                    signed_in_at = None;
                    said_passkeys = false;
                    page_still = false;
                    if quiet {
                        say(&format!("step {} joining", system.id()));
                        visible = Some(false);
                    }
                    if let Some(view) = &webview {
                        let _ = view.load_url(&setup.url(system.start_path()));
                    }
                }
                None => close = true,
            }
        } else if failed {
            say(&format!("failed {}", flow.system.id()));
            close = true;
        } else if give_up {
            say(&format!("gave-up {}", flow.system.id()));
            close = true;
        }
        if stop {
            close = true;
        }
        if let (Some(show), Some(w)) = (visible, &window) {
            w.set_visible(show);
            shown = show || shown;
            if show {
                w.set_focus();
            }
        }
        if close && window.is_some() {
            reads.stop();
            // The webview first, then its window: WebKit's web processes end with them.
            webview.take();
            window.take();
            say("closed");
            *control = ControlFlow::Exit;
        }
    });
}

fn pdf(file: &str) {
    let path = std::fs::canonicalize(file).expect("the PDF exists");
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let url = format!("file://{}", path.display());
    let close_after = close_after();
    let event_loop = EventLoopBuilder::<Wake>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(&name)
        .with_inner_size(tao::dpi::LogicalSize::new(820.0, 640.0))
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
            Event::NewEvents(StartCause::ResumeTimeReached { .. }) | Event::NewEvents(StartCause::Init) => {
                if !said_children && opened.elapsed() > Duration::from_millis(1500) {
                    said_children = true;
                    let pids: Vec<String> = children().iter().map(u32::to_string).collect();
                    say(&format!("children {}", pids.join(" ")));
                }
                if close_after.is_some_and(|after| opened.elapsed() >= after) {
                    close = true;
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => close = true,
            _ => {}
        }
        if close && window.is_some() {
            webview.take();
            window.take();
            say("closed");
            *flow = ControlFlow::Exit;
        }
    });
}
