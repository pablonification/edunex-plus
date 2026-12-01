//! The app's side of the webview windows (`webview.rs`): start one as a child process, hear what it says, and check
//! that its web processes are gone once it closes. Toolkit-free; byte-identical in both slices.

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PDF: &[u8] = include_bytes!("../testdata/bakeoff-sample.pdf");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SignIn,
    Pdf,
}

/// What a webview window said, line by line (`children 123 456`, `signed-in …`, `closed`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Children(Vec<u32>),
    SignedIn,
    Closed { leftover: Vec<u32> },
}

/// The helper next to the app's own binary: `<app>-webview`.
fn helper() -> PathBuf {
    let me = std::env::current_exe().expect("the app's path");
    let name = format!(
        "{}-webview",
        me.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    me.with_file_name(name)
}

/// The sample PDF, written once to the temp folder so a release build needs no files beside it.
fn pdf_file() -> PathBuf {
    let path = std::env::temp_dir().join(crate::vm::PDF_NAME);
    if std::fs::read(&path)
        .map(|bytes| bytes != PDF)
        .unwrap_or(true)
    {
        std::fs::write(&path, PDF).expect("the temp folder takes the sample PDF");
    }
    path
}

fn alive(pid: u32) -> bool {
    std::fs::metadata(format!("/proc/{pid}")).is_ok()
}

/// The helpers still open, so the app can close them when it quits.
static OPEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Opens the window; `news` hears what it says, on a thread of its own. `close_after`: it closes itself (scripted runs).
pub fn open(
    kind: Kind,
    close_after: Option<Duration>,
    news: impl Fn(News) + Send + 'static,
) -> std::io::Result<u32> {
    let mut command = Command::new(helper());
    match kind {
        Kind::SignIn => command.arg("signin"),
        Kind::Pdf => command.arg("pdf").arg(pdf_file()),
    };
    if let Some(after) = close_after {
        command.env("BAKEOFF_WEBVIEW_CLOSE_AFTER", after.as_millis().to_string());
    }
    let mut child: Child = command.stdout(Stdio::piped()).spawn()?;
    let pid = child.id();
    OPEN.lock().expect("not poisoned").push(pid);
    let stdout = child.stdout.take().expect("piped");
    std::thread::spawn(move || {
        let mut web = Vec::new();
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let (word, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            match word {
                "children" => {
                    web = rest
                        .split_whitespace()
                        .filter_map(|p| p.parse().ok())
                        .collect();
                    news(News::Children(web.clone()));
                }
                "signed-in" => news(News::SignedIn),
                "closed" => break,
                _ => {}
            }
        }
        // The window closed: its process ends, and its web processes get up to 10 s to follow (a busy box is slow to end them).
        let _ = child.wait();
        OPEN.lock()
            .expect("not poisoned")
            .retain(|&open| open != pid);
        let since = Instant::now();
        while web.iter().any(|&pid| alive(pid)) && since.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(50));
        }
        news(News::Closed {
            leftover: web.into_iter().filter(|&pid| alive(pid)).collect(),
        });
    });
    Ok(pid)
}

/// Closes every webview window still open (the app is quitting).
pub fn close_all() {
    for pid in OPEN.lock().expect("not poisoned").drain(..) {
        let _ = Command::new("kill").arg(pid.to_string()).status();
    }
}
