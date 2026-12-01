//! The app's side of the webview windows (`webview.rs`): start one as a child process, hear what it says, and check
//! that its web processes are gone once it closes. The sign-in window also takes words from the app (`adopt`,
//! `stop`) and says each step and session (`shell::signin` decides what to do with them). Toolkit-free.

use crate::shell::capture::System;
use crate::shell::signin::News as SignInNews;
use crate::shell::status::SignInStep;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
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
        // The scripted run's: the window on Edunex's first page, closed by itself.
        Kind::SignIn => command.arg("signin").arg("edunex"),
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

/// One line of the sign-in window (`webview.rs`), as the coordinator takes it. `children`, `passkeys` and
/// unknown lines aren't its business.
pub fn sign_in_news(line: &str) -> Option<SignInNews> {
    let mut words = line.splitn(3, ' ');
    let word = words.next()?;
    if word == "closed" {
        return Some(SignInNews::Closed);
    }
    let system = System::of(words.next()?)?;
    let rest = words.next().unwrap_or("");
    Some(match word {
        "step" => SignInNews::Step(
            system,
            match rest {
                "finishing" => Some(SignInStep::Finishing),
                "slow" => Some(SignInStep::Slow),
                "joining" => Some(SignInStep::Joining),
                _ => None,
            },
        ),
        "session" if !rest.is_empty() => SignInNews::Session(system, rest.to_string()),
        "gave-up" => SignInNews::GaveUp(system),
        "failed" => SignInNews::Failed(system),
        _ => return None,
    })
}

/// The sign-in window while it's open: the app can hand the quiet try to the Student, or stop it.
#[derive(Clone)]
pub struct SignInWindow {
    stdin: Arc<Mutex<Option<ChildStdin>>>,
}

impl SignInWindow {
    fn tell(&self, word: &str) {
        if let Some(stdin) = self.stdin.lock().expect("not poisoned").as_mut() {
            let _ = writeln!(stdin, "{word}");
            let _ = stdin.flush();
        }
    }
    /// The Student asked for the system being tried quietly.
    pub fn adopt(&self) {
        self.tell("adopt");
    }
    pub fn stop(&self) {
        self.tell("stop");
        // Closing its input ends it too, should it miss the word.
        self.stdin.lock().expect("not poisoned").take();
    }
}

/// Opens the sign-in window on `first` (then `then`, quietly); `news` hears each line on a thread of its own,
/// and `Closed` last, once its process and web processes are gone. `title`: the window's.
pub fn open_sign_in(
    first: System,
    then: Option<System>,
    title: &str,
    news: impl Fn(SignInNews) + Send + 'static,
) -> std::io::Result<SignInWindow> {
    let mut command = Command::new(helper());
    command.arg("signin").arg(first.id());
    if let Some(then) = then {
        command.arg(then.id());
    }
    command.env("EDUNEX_SIGNIN_TITLE", title);
    let mut child: Child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let pid = child.id();
    OPEN.lock().expect("not poisoned").push(pid);
    let window = SignInWindow {
        stdin: Arc::new(Mutex::new(child.stdin.take())),
    };
    let stdout = child.stdout.take().expect("piped");
    let held = window.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if line == "closed" {
                break;
            }
            if let Some(said) = sign_in_news(&line) {
                news(said);
            }
        }
        held.stdin.lock().expect("not poisoned").take();
        let _ = child.wait();
        OPEN.lock().expect("not poisoned").retain(|&open| open != pid);
        news(SignInNews::Closed);
    });
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_windows_lines_read_as_news() {
        assert_eq!(sign_in_news("step edunex finishing"), Some(SignInNews::Step(System::Edunex, Some(SignInStep::Finishing))));
        assert_eq!(sign_in_news("step six none"), Some(SignInNews::Step(System::Six, None)));
        assert_eq!(sign_in_news("session six khongguan=a b"), Some(SignInNews::Session(System::Six, "khongguan=a b".into())));
        assert_eq!(sign_in_news("gave-up edunex"), Some(SignInNews::GaveUp(System::Edunex)));
        assert_eq!(sign_in_news("closed"), Some(SignInNews::Closed));
        assert_eq!(sign_in_news("children 1 2"), None);
        assert_eq!(sign_in_news("session six"), None);
        assert_eq!(sign_in_news("step itb finishing"), None);
    }
}
