//! The app's side of the webview windows (`webview.rs`): start one as a child process, hear what it says, talk to
//! it (the editor's replies), and check that its web processes are gone once it closes. The real sign-in window's
//! own side is the app's `shell::window`. Toolkit-free.
//!
//! What a window may be: the sign-in, a file in the viewer (the app's own viewers, `src/viewer`), the answer
//! editor. Each is its own process, so the app never maps WebKitGTK and no webview lives while nothing's open
//! (ADR 0019).

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PDF: &[u8] = include_bytes!("../testdata/bakeoff-sample.pdf");
/// The made-up sample PDF's name (Ctrl+Shift+P, the scripted run).
pub const SAMPLE_PDF: &str = "bakeoff-sample.pdf";

/// The sample PDF (`Kind::Pdf`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SignIn,
    Pdf,
}

/// How a window looks: the Student's language and theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub english: bool,
    pub dark: bool,
}

/// A webview window to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    SignIn,
    /// A file on this computer, in the viewer; `kind` as the viewer page names it (`os::files::ViewerKind`).
    File {
        path: PathBuf,
        name: String,
        kind: &'static str,
        look: Look,
    },
    /// The answer editor on a draft (HTML).
    Editor {
        title: String,
        html: String,
        look: Look,
    },
}

/// What a webview window said, line by line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    Children(Vec<u32>),
    SignedIn,
    /// The editor's text changed (HTML).
    Changed(String),
    /// "Simpan draf" with this text.
    Save(String),
    /// "Kumpulkan" with this text.
    Submit(String),
    /// "Unduh" in the viewer.
    Download,
    /// A link in a file or the answer: the app decides where it opens.
    Link(String),
    Closed {
        leftover: Vec<u32>,
    },
}

/// The app's reply to the editor (`Incoming` in `src/viewer/protocol.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Saved,
    Submitted,
    Failed(String),
    Reset(String),
    Close,
}

impl Reply {
    fn line(&self) -> String {
        let json = |v: serde_json::Value| v.to_string();
        match self {
            Reply::Saved => json(serde_json::json!({ "type": "saved" })),
            Reply::Submitted => json(serde_json::json!({ "type": "submitted" })),
            Reply::Failed(message) => {
                json(serde_json::json!({ "type": "failed", "message": message }))
            }
            Reply::Reset(html) => json(serde_json::json!({ "type": "reset", "html": html })),
            Reply::Close => "close".into(),
        }
    }
}

/// An open webview window.
#[derive(Clone)]
pub struct Window {
    pub pid: u32,
    input: Arc<Mutex<Option<ChildStdin>>>,
}

impl Window {
    /// Says `reply` to the window (the editor); false once it's gone.
    pub fn send(&self, reply: &Reply) -> bool {
        let mut input = self.input.lock().expect("not poisoned");
        let Some(stdin) = input.as_mut() else {
            return false;
        };
        let ok = writeln!(stdin, "{}", reply.line())
            .and_then(|_| stdin.flush())
            .is_ok();
        if !ok {
            input.take();
        }
        ok
    }
}

/// The helper next to the app's own binary: `<app>-webview`.
pub fn helper() -> PathBuf {
    let me = std::env::current_exe().expect("the app's path");
    let stem = me
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = me
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    me.with_file_name(format!("{stem}-webview{ext}"))
}

/// The sample PDF, written once to the temp folder so a release build needs no files beside it.
pub fn sample_pdf() -> PathBuf {
    let path = std::env::temp_dir().join(SAMPLE_PDF);
    if std::fs::read(&path)
        .map(|bytes| bytes != PDF)
        .unwrap_or(true)
    {
        std::fs::write(&path, PDF).expect("the temp folder takes the sample PDF");
    }
    path
}

fn alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        std::fs::metadata(format!("/proc/{pid}")).is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        // Only Linux lists a window's web processes (`children` is empty elsewhere).
        let _ = pid;
        false
    }
}

/// The helpers still open, so the app can close them when it quits.
static OPEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Opens the sample PDF or the sign-in (the bake-off's two windows); see [`open_request`].
pub fn open(
    kind: Kind,
    close_after: Option<Duration>,
    news: impl Fn(News) + Send + 'static,
) -> std::io::Result<u32> {
    let request = match kind {
        Kind::SignIn => Request::SignIn,
        Kind::Pdf => Request::File {
            path: sample_pdf(),
            name: SAMPLE_PDF.into(),
            kind: "pdf",
            look: Look::default(),
        },
    };
    open_request(&helper(), request, close_after, news).map(|w| w.pid)
}

fn look_args(command: &mut Command, look: &Look) {
    command
        .arg("--lang")
        .arg(if look.english { "en" } else { "id" });
    if look.dark {
        command.arg("--dark");
    }
}

/// Opens a window with `helper`; `news` hears what it says, on a thread of its own. `close_after`: it closes
/// itself (scripted runs and tests).
pub fn open_request(
    helper: &Path,
    request: Request,
    close_after: Option<Duration>,
    news: impl Fn(News) + Send + 'static,
) -> std::io::Result<Window> {
    let mut command = Command::new(helper);
    let mut first_line = None;
    match &request {
        Request::SignIn => {
            // The scripted run's: the window on Edunex's first page, closed by itself.
            command.arg("signin").arg("edunex");
        }
        Request::File {
            path,
            name,
            kind,
            look,
        } => {
            command.arg("view").arg(path).arg(name).arg(kind);
            look_args(&mut command, look);
        }
        Request::Editor { title, html, look } => {
            command.arg("editor");
            look_args(&mut command, look);
            // The draft goes in on stdin, never in an argument or a file another program could read.
            first_line = Some(serde_json::json!({ "title": title, "html": html }).to_string());
        }
    }
    if let Some(after) = close_after {
        command.env("BAKEOFF_WEBVIEW_CLOSE_AFTER", after.as_millis().to_string());
    }
    let mut child: Child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let pid = child.id();
    let mut stdin = child.stdin.take().expect("piped");
    if let Some(line) = first_line
        && let Err(error) = writeln!(stdin, "{line}").and_then(|_| stdin.flush())
    {
        // The helper went at once: end it and reap it, so nothing is left behind.
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let window = Window {
        pid,
        input: Arc::new(Mutex::new(Some(stdin))),
    };
    OPEN.lock().expect("not poisoned").push(pid);
    let stdout = child.stdout.take().expect("piped");
    let input = window.input.clone();
    std::thread::spawn(move || {
        let mut web = Vec::new();
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            let (word, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            let text = || serde_json::from_str::<String>(rest).unwrap_or_default();
            match word {
                "children" => {
                    web = rest
                        .split_whitespace()
                        .filter_map(|p| p.parse().ok())
                        .collect();
                    news(News::Children(web.clone()));
                }
                "signed-in" => news(News::SignedIn),
                "change" => news(News::Changed(text())),
                "save" => news(News::Save(text())),
                "submit" => news(News::Submit(text())),
                "download" => news(News::Download),
                "link" => news(News::Link(text())),
                "closed" => break,
                _ => {}
            }
        }
        input.lock().expect("not poisoned").take();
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
    Ok(window)
}

/// Counts a window the app opened itself (`shell::window`), so [`close_all`] closes it too.
pub fn track(pid: u32) {
    OPEN.lock().expect("not poisoned").push(pid);
}

/// The window `pid` is gone.
pub fn untrack(pid: u32) {
    OPEN.lock()
        .expect("not poisoned")
        .retain(|&open| open != pid);
}

/// Closes every webview window still open (the app is quitting).
pub fn close_all() {
    for pid in OPEN.lock().expect("not poisoned").drain(..) {
        #[cfg(unix)]
        let _ = Command::new("kill").arg(pid.to_string()).status();
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T"])
            .status();
    }
}
