//! The sign-in window's side in the app (`webview.rs signin`): open it, tell it `adopt`/`stop`, and read its
//! lines as news for `shell::signin`.

use super::capture::System;
use super::signin::News as SignInNews;
use super::status::SignInStep;
use edunex_desktop::launcher::{helper, track, untrack};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};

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
    let mut child: Child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let pid = child.id();
    track(pid);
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
        untrack(pid);
        news(SignInNews::Closed);
    });
    Ok(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_windows_lines_read_as_news() {
        assert_eq!(
            sign_in_news("step edunex finishing"),
            Some(SignInNews::Step(
                System::Edunex,
                Some(SignInStep::Finishing)
            ))
        );
        assert_eq!(
            sign_in_news("step six none"),
            Some(SignInNews::Step(System::Six, None))
        );
        assert_eq!(
            sign_in_news("session six khongguan=a b"),
            Some(SignInNews::Session(System::Six, "khongguan=a b".into()))
        );
        assert_eq!(
            sign_in_news("gave-up edunex"),
            Some(SignInNews::GaveUp(System::Edunex))
        );
        assert_eq!(sign_in_news("closed"), Some(SignInNews::Closed));
        assert_eq!(sign_in_news("children 1 2"), None);
        assert_eq!(sign_in_news("session six"), None);
        assert_eq!(sign_in_news("step itb finishing"), None);
    }
}
