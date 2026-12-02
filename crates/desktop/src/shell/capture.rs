//! The sign-in window's rules (src/desktop/signin-flow.ts, signin.ts, six-signin.ts), apart from the window
//! itself so they're tested without one: which page means Microsoft handed back, how a session is read off the
//! page, how often the page is read and when a read is given up, when a quiet try gives up. Shared by the app
//! (its tests) and the webview helper (`src/webview.rs`, which includes this file).

#![allow(dead_code)] // Each binary uses its half.

use std::time::Duration;

/// How often the page is read for the session; reads never stop or reload it.
pub const READ_EVERY: Duration = Duration::from_millis(400);
/// A read that gets no answer this long is given up; the next one tries again.
pub const READ_PATIENCE: Duration = Duration::from_secs(3);
/// The window shows by itself after this, even if its first page hasn't drawn.
pub const SHOW_ANYWAY: Duration = Duration::from_millis(1_500);
/// Hidden this long after Microsoft handed back with no session yet: the window shows again.
pub const SLOW: Duration = Duration::from_secs(20);
/// A quiet try gives up on a page that sits this long without moving on: it waits for the Student.
pub const QUIET_STILL: Duration = Duration::from_secs(4);
/// And gives up after this, whatever it's on.
pub const QUIET_LIMIT: Duration = Duration::from_secs(30);
/// Signed in to SIX, yet no session cookie this long: SIX keeps its session some other way now.
pub const COOKIE_GRACE: Duration = Duration::from_secs(10);

pub const SIX_SESSION_COOKIE: &str = "khongguan";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Edunex,
    Six,
}

impl System {
    pub fn id(self) -> &'static str {
        match self {
            System::Edunex => "edunex",
            System::Six => "six",
        }
    }
    pub fn of(id: &str) -> Option<System> {
        match id {
            "edunex" => Some(System::Edunex),
            "six" => Some(System::Six),
            _ => None,
        }
    }
    pub fn other(self) -> System {
        match self {
            System::Edunex => System::Six,
            System::Six => System::Edunex,
        }
    }
    /// Where its sign-in starts (it goes on to Microsoft).
    pub fn start_path(self) -> (&'static str, &'static str) {
        match self {
            System::Edunex => ("sso-edunex.itb.ac.id", "/"),
            System::Six => ("six.itb.ac.id", "/login/MS365"),
        }
    }
    /// The system's own website: Microsoft handing back to one of these ends the Student's part.
    pub fn hosts(self) -> &'static [&'static str] {
        match self {
            System::Edunex => &["sso-edunex.itb.ac.id", "edunex.itb.ac.id"],
            System::Six => &["six.itb.ac.id"],
        }
    }
}

/// What the page says when read by script: where it is, Edunex's saved session, whether SIX shows its Logout
/// link (only signed-in SIX pages have one), and whether the page offers passkeys.
pub const READ_PAGE: &str = r#"JSON.stringify({
  host: location.host,
  path: location.pathname,
  auth: location.host === 'edunex.itb.ac.id' ? window.localStorage.getItem('auth') : null,
  signedIn: Boolean(document.querySelector('a[href^="/logout"]')),
  passkeys: typeof window.PublicKeyCredential !== 'undefined'
})"#;

/// No passkeys in the sign-in window on Linux and macOS: the webview has no prompt for them, so Microsoft's
/// "Face, fingerprint, PIN or security key" page waited forever. Without the API Microsoft asks for the
/// Authenticator or the password instead. Windows has its own prompt, so it keeps them.
pub const NO_PASSKEYS: &str = r#"(() => {
  try { Object.defineProperty(window, 'PublicKeyCredential', { value: undefined, configurable: false, writable: false }); } catch (e) {}
  try {
    if (navigator.credentials) {
      const refuse = () => Promise.reject(new DOMException('Passkeys are off here', 'NotAllowedError'));
      Object.defineProperty(navigator.credentials, 'create', { value: refuse });
      Object.defineProperty(navigator.credentials, 'get', { value: refuse });
    }
  } catch (e) {}
})();"#;

/// The scripts a sign-in window runs before each page's own, on `platform` (`std::env::consts::OS`).
pub fn page_scripts(platform: &str) -> Vec<&'static str> {
    if platform == "windows" {
        Vec::new()
    } else {
        vec![NO_PASSKEYS]
    }
}

/// The access token from Edunex's saved `auth` (`readSignInToken`): a JWT's three parts, whatever else the
/// value holds (its `accounts`, a list or a map, among them).
pub fn read_sign_in_token(raw: &str) -> Option<String> {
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

/// SIX's own pages again, not its sign-in, sign-out or public ones (`isSixAfterSignIn`).
pub fn is_six_after_sign_in(host: &str, path: &str) -> bool {
    let first = path
        .trim_start_matches('/')
        .split('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    host == "six.itb.ac.id" && !matches!(first.as_str(), "login" | "logout" | "pub")
}

/// SIX's session cookie as the engine takes it ("khongguan=…"), from the cookies' names and values.
pub fn read_six_session<'a>(
    cookies: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    cookies
        .into_iter()
        .find(|(name, _)| *name == SIX_SESSION_COOKIE)
        .map(|(_, value)| value)
        .filter(|v| {
            !v.is_empty()
                && v.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "_%+/=.-".contains(c))
        })
        .map(|v| format!("{SIX_SESSION_COOKIE}={v}"))
}

/// A script result arrives JSON-encoded; ours is itself a JSON string.
pub fn parse_page(result: &str) -> Option<serde_json::Value> {
    let outer: serde_json::Value = serde_json::from_str(result).ok()?;
    match outer {
        serde_json::Value::String(inner) => serde_json::from_str(&inner).ok(),
        other => Some(other),
    }
}

/// The page reads: one at a time, every [`READ_EVERY`]; a read with no answer in [`READ_PATIENCE`] is given
/// up and its late answer ignored; once stopped, nothing more is asked and every answer is ignored.
#[derive(Debug, Default)]
pub struct Reads {
    next_id: u64,
    pending: Option<(u64, Duration)>,
    last: Option<Duration>,
    stopped: bool,
}

impl Reads {
    /// At `now` (since the window opened): the id of a read to start, if one is due.
    pub fn due(&mut self, now: Duration) -> Option<u64> {
        if self.stopped {
            return None;
        }
        if let Some((_, started)) = self.pending {
            if now.saturating_sub(started) < READ_PATIENCE {
                return None;
            }
            // Given up: its answer, if it ever comes, is ignored.
            self.pending = None;
        }
        if self
            .last
            .is_some_and(|at| now.saturating_sub(at) < READ_EVERY)
        {
            return None;
        }
        self.next_id += 1;
        self.pending = Some((self.next_id, now));
        self.last = Some(now);
        Some(self.next_id)
    }

    /// A read's answer arrived: true when it's the read still waited for.
    pub fn answered(&mut self, id: u64) -> bool {
        if self.stopped || self.pending.map(|(p, _)| p) != Some(id) {
            return false;
        }
        self.pending = None;
        true
    }

    /// The read couldn't start (the page was between loads): the next tick tries again.
    pub fn failed(&mut self, id: u64) {
        if self.pending.map(|(p, _)| p) == Some(id) {
            self.pending = None;
            self.last = None;
        }
    }

    pub fn stop(&mut self) {
        self.stopped = true;
        self.pending = None;
    }

    pub fn reading(&self) -> bool {
        self.pending.is_some()
    }
}

/// Where a sign-in stands: the Student's (Microsoft's pages), finishing (handed back, hidden), slow (shown
/// again).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Student,
    Finishing,
    Slow,
}

/// What the window does as it moves between pages (`going` in signin-flow.ts).
#[derive(Debug)]
pub struct Flow {
    pub system: System,
    pub phase: Phase,
    /// Microsoft has had the window: the system's website from now on means it handed back.
    pub left_system: bool,
    pub quiet: bool,
    handed_back_at: Option<Duration>,
    moved_at: Duration,
    started: Duration,
}

/// What the window should do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Nothing,
    /// Hide and say "finishing".
    HandedBack,
    /// Show again and say "slow".
    Slow,
    /// Show again: back on Microsoft's pages.
    BackWithStudent,
    /// A quiet try gives up.
    GiveUp,
}

impl Flow {
    pub fn new(system: System, quiet: bool, now: Duration) -> Flow {
        Flow {
            system,
            phase: Phase::Student,
            left_system: false,
            quiet,
            handed_back_at: None,
            moved_at: now,
            started: now,
        }
    }

    /// The window is going to `host` (a navigation's start or a redirect).
    pub fn going(&mut self, host: &str, now: Duration) -> Move {
        self.moved_at = now;
        if !self.system.hosts().contains(&host) {
            self.left_system = true;
            if self.phase != Phase::Student {
                self.phase = Phase::Student;
                self.handed_back_at = None;
                return Move::BackWithStudent;
            }
            Move::Nothing
        } else if self.left_system && self.phase == Phase::Student {
            self.phase = Phase::Finishing;
            self.handed_back_at = Some(now);
            Move::HandedBack
        } else {
            Move::Nothing
        }
    }

    /// Time passing: finishing too long is slow; a quiet try waiting on the Student or too long gives up.
    pub fn tick(&mut self, now: Duration, page_still: bool) -> Move {
        if self.quiet {
            if now.saturating_sub(self.started) >= QUIET_LIMIT {
                return Move::GiveUp;
            }
            if self.phase == Phase::Student
                && page_still
                && now.saturating_sub(self.moved_at) >= QUIET_STILL
            {
                return Move::GiveUp;
            }
        }
        if self.phase == Phase::Finishing
            && self
                .handed_back_at
                .is_some_and(|at| now.saturating_sub(at) >= SLOW)
        {
            self.phase = Phase::Slow;
            return Move::Slow;
        }
        Move::Nothing
    }

    /// The Student asked for it: it's theirs now (shown when it needs them, never given up).
    pub fn adopt(&mut self) {
        self.quiet = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_token_needs_a_jwt() {
        assert_eq!(
            read_sign_in_token(r#"{"accessToken":"a.b.c"}"#).as_deref(),
            Some("a.b.c")
        );
        assert_eq!(read_sign_in_token(r#"{"accessToken":"nope"}"#), None);
        assert_eq!(read_sign_in_token("not json"), None);
    }

    #[test]
    fn six_after_sign_in_is_its_own_pages() {
        assert!(is_six_after_sign_in("six.itb.ac.id", "/home"));
        assert!(!is_six_after_sign_in("six.itb.ac.id", "/login/MS365"));
        assert!(!is_six_after_sign_in("six.itb.ac.id", "/Logout"));
        assert!(!is_six_after_sign_in("login.microsoftonline.com", "/home"));
    }

    #[test]
    fn six_session_is_its_cookie() {
        assert_eq!(
            read_six_session([("other", "x"), ("khongguan", "abc%2B")]).as_deref(),
            Some("khongguan=abc%2B")
        );
        assert_eq!(read_six_session([("khongguan", "")]), None);
        assert_eq!(read_six_session([("khongguan", "a b")]), None);
    }

    #[test]
    fn handing_back_hides_then_slow_shows_again() {
        let mut flow = Flow::new(System::Edunex, false, ms(0));
        assert_eq!(flow.going("sso-edunex.itb.ac.id", ms(10)), Move::Nothing);
        assert_eq!(
            flow.going("login.microsoftonline.com", ms(20)),
            Move::Nothing
        );
        assert_eq!(
            flow.going("sso-edunex.itb.ac.id", ms(5_000)),
            Move::HandedBack
        );
        assert_eq!(flow.tick(ms(10_000), true), Move::Nothing);
        assert_eq!(flow.tick(ms(25_000), true), Move::Slow);
        assert_eq!(
            flow.going("login.microsoftonline.com", ms(26_000)),
            Move::BackWithStudent
        );
    }

    #[test]
    fn a_quiet_try_gives_up_on_a_page_waiting_for_the_student() {
        let mut flow = Flow::new(System::Six, true, ms(0));
        flow.going("six.itb.ac.id", ms(0));
        flow.going("login.microsoftonline.com", ms(100));
        assert_eq!(flow.tick(ms(3_000), true), Move::Nothing);
        assert_eq!(flow.tick(ms(4_200), true), Move::GiveUp);
        flow.adopt();
        assert_eq!(flow.tick(ms(60_000), true), Move::Nothing);
    }

    #[test]
    fn passkeys_go_everywhere_but_windows() {
        assert!(page_scripts("linux").contains(&NO_PASSKEYS));
        assert!(page_scripts("macos").contains(&NO_PASSKEYS));
        assert!(page_scripts("windows").is_empty());
    }

    // fix(sign-in): skip Microsoft's passkey page, which waited forever in the app's window (#377).
    // proof: mutation: page_scripts returns no script on any platform (fails: platform = "aaa").
    proptest! {
        #[test]
        fn fix_c780e77492_no_passkeys_off_windows(platform in "[a-z]{3,10}") {
            let scripts = page_scripts(&platform);
            prop_assert_eq!(scripts.contains(&NO_PASSKEYS), platform != "windows");
        }
    }

    // fix: accept the SSO webhook's array accounts shape in capture (#18).
    // proof: mutation: read_sign_in_token refuses an `auth` whose accounts are a list.
    proptest! {
        #[test]
        fn fix_e605386d38_token_read_whatever_the_accounts_shape(
            parts in proptest::collection::vec("[A-Za-z0-9_-]{1,12}", 3),
            shape in 0usize..4,
            ids in proptest::collection::vec(0u32..1000, 0..4),
        ) {
            let token = parts.join(".");
            let accounts = match shape {
                0 => serde_json::json!(ids.iter().map(|i| serde_json::json!({"id": i})).collect::<Vec<_>>()),
                1 => serde_json::json!(ids.iter().map(|i| (i.to_string(), serde_json::json!({"id": i}))).collect::<serde_json::Map<_, _>>()),
                2 => serde_json::Value::Null,
                _ => serde_json::json!("x"),
            };
            let raw = serde_json::json!({ "accessToken": token, "accounts": accounts, "verified": true }).to_string();
            prop_assert_eq!(read_sign_in_token(&raw), Some(token));
        }
    }

    #[derive(Clone, Debug)]
    enum Step {
        Tick(u64),
        Answer(u8),
        Fail(u8),
        Stop,
    }

    fn step() -> impl Strategy<Value = Step> {
        prop_oneof![
            (1u64..2_000).prop_map(Step::Tick),
            (0u8..6).prop_map(Step::Answer),
            (0u8..6).prop_map(Step::Fail),
            Just(Step::Stop),
        ]
    }

    // fix: capture loop died on first read against an empty frame (#18): one read at a time, never two loops;
    // fix(platform): cancel pending webview reads / propagate webview read cancellation: a read past its
    // patience is given up and its late answer ignored; fix(auth): own capture polling / cancel webview capture
    // reads on shutdown: once stopped, nothing more is read and every late answer is ignored.
    // proof: mutations, one build each: Reads::answered takes any answer while a read is pending (3d445e0964,
    // 86eaea842f: a late answer counted); Reads::due never gives a pending read up (a83a9a0898: the loop stuck);
    // Reads::stop leaves reading on (4b0e0d9251, d6e46c6da6: "no read after stop").
    proptest! {
        #[test]
        fn fix_a83a9a0898_3d445e0964_86eaea842f_4b0e0d9251_d6e46c6da6_one_read_at_a_time_and_late_answers_ignored(
            steps in proptest::collection::vec(step(), 1..80)
        ) {
            let mut reads = Reads::default();
            let mut now = Duration::ZERO;
            let mut issued: Vec<u64> = Vec::new();
            // The newest read: its id, when it started, and whether it's still waited for.
            let mut newest: Option<(u64, Duration, bool)> = None;
            let mut stopped = false;
            for s in steps {
                match s {
                    Step::Tick(dt) => {
                        now += Duration::from_millis(dt);
                        let waiting = newest.is_some_and(|(_, at, open)| open && now.saturating_sub(at) < READ_PATIENCE);
                        if let Some(id) = reads.due(now) {
                            prop_assert!(!stopped, "no read after stop");
                            prop_assert!(!waiting, "never a second read while one is waited for");
                            issued.push(id);
                            newest = Some((id, now, true));
                        }
                    }
                    Step::Answer(back) | Step::Fail(back) if issued.is_empty() => { let _ = back; }
                    Step::Answer(back) => {
                        let id = issued[issued.len() - 1 - back as usize % issued.len()];
                        let ok = reads.answered(id);
                        let expected = !stopped && newest.is_some_and(|(n, at, open)| n == id && open && now.saturating_sub(at) < READ_PATIENCE);
                        prop_assert_eq!(ok, expected, "only the newest read, in time, before stop");
                        if ok { newest = newest.map(|(n, at, _)| (n, at, false)); }
                    }
                    Step::Fail(back) => {
                        let id = issued[issued.len() - 1 - back as usize % issued.len()];
                        reads.failed(id);
                        if newest.is_some_and(|(n, _, _)| n == id) { newest = newest.map(|(n, at, _)| (n, at, false)); }
                    }
                    Step::Stop => {
                        reads.stop();
                        stopped = true;
                        prop_assert!(!reads.reading());
                    }
                }
            }
        }
    }
}
