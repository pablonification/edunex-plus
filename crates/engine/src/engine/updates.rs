//! The "new version available" check (`src/engine/updates.ts`, #82): asks GitHub for the latest release at
//! most once a day, or at once when the Student asks ("Periksa pembaruan"), and publishes it when it's newer
//! than the running version. A pre-release copy (an alpha) looks at every release, so it hears about the
//! next alpha too; a full release only ever offers a full release. Quiet by design: offline, a refusal or
//! an odd answer just means no notice. Never downloads anything itself. Also the release versions'
//! arithmetic (`src/core/updates.ts`).

use crate::clock::Millis;
use crate::engine::app_log::AppLog;
use crate::http::transport::{Request, Transport};
use crate::store::Storage;
use crate::sync::{TimerId, Timers};
use edunex_core::models::{LogLevel, UpdateCheckResult, UpdateNotice};
use regex::Regex;
use serde_json::Value;
use std::cmp::Ordering;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

pub const RELEASES_REPO: &str = "pablonification/edunex-plus";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/pablonification/edunex-plus/releases/latest";
/// Every release, pre-releases included, newest first.
pub const RELEASES_API: &str =
    "https://api.github.com/repos/pablonification/edunex-plus/releases?per_page=30";

const DAY: Millis = 24 * 60 * 60_000;
/// After a start, give the Student's own syncing the first minute.
const FIRST_CHECK_AFTER: Millis = 60_000;
/// No answer at all (offline): try again sooner than tomorrow.
const RETRY_OFFLINE_AFTER: Millis = 60 * 60_000;
const STATE_KEY: &str = "updates.json";

/// The release page for a tag (`encodeURIComponent` as JS writes it).
pub fn release_page_url(tag: &str) -> String {
    let mut encoded = String::new();
    for byte in tag.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("https://github.com/{RELEASES_REPO}/releases/tag/{encoded}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<String>,
}

fn version_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z.-]+)?$")
            .expect("a pattern")
    })
}

/// "v1.2.3", "1.2.3-beta.1+build" → its parts; anything else → None.
pub fn parse_version(text: &str) -> Option<Version> {
    let found = version_pattern().captures(text.trim())?;
    let part = |i: usize| found[i].parse::<u64>().ok();
    Some(Version {
        core: [part(1)?, part(2)?, part(3)?],
        pre: found
            .get(4)
            .map(|p| p.as_str().split('.').map(String::from).collect())
            .unwrap_or_default(),
    })
}

/// Older is Less; a pre-release comes before its release.
pub fn compare_versions(a: &Version, b: &Version) -> Ordering {
    let core = a.core.cmp(&b.core);
    if core != Ordering::Equal {
        return core;
    }
    if a.pre.is_empty() || b.pre.is_empty() {
        return b.pre.len().cmp(&a.pre.len());
    }
    for i in 0..a.pre.len().max(b.pre.len()) {
        let (Some(x), Some(y)) = (a.pre.get(i), b.pre.get(i)) else {
            return a.pre.len().cmp(&b.pre.len());
        };
        if x == y {
            continue;
        }
        let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        return match (numeric(x), numeric(y)) {
            (true, true) => {
                let (xn, yn) = (
                    x.parse::<f64>().unwrap_or(0.0),
                    y.parse::<f64>().unwrap_or(0.0),
                );
                xn.partial_cmp(&yn).unwrap_or(Ordering::Equal)
            }
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            // JS compares strings by UTF-16 units; these are ASCII.
            (false, false) => x.cmp(y),
        };
    }
    Ordering::Equal
}

pub fn is_prerelease(version: &str) -> bool {
    parse_version(version).is_some_and(|v| !v.pre.is_empty())
}

/// The newest of the tags given; tags that aren't versions are skipped.
pub fn newest_tag<'a>(tags: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let mut newest: Option<(&str, Version)> = None;
    for tag in tags {
        if let Some(version) = parse_version(tag)
            && newest
                .as_ref()
                .is_none_or(|(_, best)| compare_versions(&version, best) == Ordering::Greater)
        {
            newest = Some((tag, version));
        }
    }
    newest.map(|(tag, _)| tag)
}

pub fn is_newer_release(tag: &str, current: &str) -> bool {
    match (parse_version(tag), parse_version(current)) {
        (Some(release), Some(running)) => compare_versions(&release, &running) == Ordering::Greater,
        _ => false,
    }
}

pub type Publish = Box<dyn Fn(Option<UpdateNotice>) + Send + Sync>;

pub struct UpdateDeps {
    pub transport: Arc<dyn Transport>,
    pub clock: Arc<dyn Timers>,
    pub storage: Arc<dyn Storage>,
    pub version: String,
    pub user_agent: String,
    /// A newer release, or None when the running version is the latest.
    pub publish: Publish,
    pub log: Option<Arc<AppLog>>,
    /// Only a release carrying a file this matches counts (the phone's APK).
    pub asset: Option<Regex>,
}

#[derive(Default)]
struct State {
    timer: Option<TimerId>,
    running: bool,
    /// A check under way: whoever asks meanwhile gets its answer.
    asking: Option<Arc<Asking>>,
}

#[derive(Default)]
struct Asking {
    found: Mutex<Option<UpdateCheckResult>>,
    done: Condvar,
}

#[derive(Clone)]
pub struct UpdateCheck {
    deps: Arc<UpdateDeps>,
    state: Arc<Mutex<State>>,
}

impl UpdateCheck {
    pub fn new(deps: UpdateDeps) -> Self {
        Self {
            deps: Arc::new(deps),
            state: Arc::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn schedule(&self, ms: Millis) {
        let mut state = self.state();
        if !state.running {
            return;
        }
        if let Some(timer) = state.timer.take() {
            self.deps.clock.clear_timeout(timer);
        }
        let me = self.clone();
        state.timer = Some(self.deps.clock.set_timeout(
            ms,
            Box::new(move || {
                std::thread::spawn(move || me.check_now());
            }),
        ));
    }

    fn last_checked(&self) -> Option<Millis> {
        let text = self.deps.storage.read(STATE_KEY).ok()??;
        let saved: Value = serde_json::from_str(&text).ok()?;
        saved.get("checkedAt")?.as_f64().map(|at| at as Millis)
    }

    pub fn start(&self) {
        {
            let mut state = self.state();
            if state.running {
                return;
            }
            state.running = true;
        }
        let at = self.last_checked();
        let now = self.deps.clock.now();
        self.schedule(FIRST_CHECK_AFTER.max(at.map_or(0, |at| at + DAY - now)));
    }

    pub fn stop(&self) {
        let mut state = self.state();
        state.running = false;
        if let Some(timer) = state.timer.take() {
            self.deps.clock.clear_timeout(timer);
        }
    }

    /// Asks now, and the daily check counts from now. A check already asking is the one answered.
    pub fn check_now(&self) -> UpdateCheckResult {
        let (asking, mine) = {
            let mut state = self.state();
            match &state.asking {
                Some(asking) => (asking.clone(), false),
                None => {
                    let asking = Arc::new(Asking::default());
                    state.asking = Some(asking.clone());
                    (asking, true)
                }
            }
        };
        if !mine {
            let mut found = asking.found.lock().expect("asking");
            loop {
                if let Some(found) = *found {
                    return found;
                }
                found = asking.done.wait(found).expect("asking");
            }
        }
        let found = self.check();
        if let Some(log) = &self.deps.log {
            let level = if found == UpdateCheckResult::Unknown {
                LogLevel::Warn
            } else {
                LogLevel::Info
            };
            log.add(level, "update", &format!("check: {}", result_name(found)));
        }
        self.state().asking = None;
        *asking.found.lock().expect("asking") = Some(found);
        asking.done.notify_all();
        found
    }

    /// The tag to compare with: Some(None) when there's nothing to offer, None when the answer is odd.
    fn offered(&self, body: &str, every_release: bool) -> Option<Option<String>> {
        let answer: Value = serde_json::from_str(body).ok()?;
        let carries = |release: &Value| match &self.deps.asset {
            None => true,
            Some(asset) => release["assets"].as_array().is_some_and(|files| {
                files
                    .iter()
                    .filter_map(|f| f["name"].as_str())
                    .any(|name| asset.is_match(name))
            }),
        };
        let shaped = |release: &Value| {
            release["tag_name"].is_string()
                && ["draft", "prerelease"]
                    .iter()
                    .all(|k| release.get(k).is_none_or(Value::is_boolean))
                && release.get("assets").is_none_or(|assets| {
                    assets
                        .as_array()
                        .is_some_and(|a| a.iter().all(|f| f["name"].is_string()))
                })
        };
        if every_release {
            let releases = answer.as_array()?;
            if !releases.iter().all(shaped) {
                return None;
            }
            let tags = releases
                .iter()
                .filter(|r| r["draft"] != Value::Bool(true) && carries(r))
                .filter_map(|r| r["tag_name"].as_str());
            return Some(newest_tag(tags).map(String::from));
        }
        if !shaped(&answer)
            || answer["draft"] == Value::Bool(true)
            || answer["prerelease"] == Value::Bool(true)
        {
            return None;
        }
        // The latest release without this app's file: nothing to offer it yet.
        Some(carries(&answer).then(|| answer["tag_name"].as_str().unwrap_or_default().to_string()))
    }

    fn check(&self) -> UpdateCheckResult {
        let every_release = is_prerelease(&self.deps.version);
        let request = Request::get(if every_release {
            RELEASES_API
        } else {
            LATEST_RELEASE_API
        })
        .header("user-agent", self.deps.user_agent.clone())
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28");
        let request = Request {
            timeout_ms: Some(15_000),
            ..request
        };
        let Ok(response) = self.deps.transport.request(&request) else {
            // Offline or timed out: no notice this time, and another try within the hour.
            self.schedule(RETRY_OFFLINE_AFTER);
            return UpdateCheckResult::Unknown;
        };
        let checked_at = edunex_core::json::stringify(
            &serde_json::json!({ "checkedAt": self.deps.clock.now() }),
        );
        let _ = self.deps.storage.write(STATE_KEY, &checked_at);
        let found = (|| {
            // 404: no release published yet.
            if response.status == 404 {
                (self.deps.publish)(None);
                return UpdateCheckResult::Latest;
            }
            if response.status != 200 {
                return UpdateCheckResult::Unknown;
            }
            let Some(tag) = self.offered(&response.body, every_release) else {
                return UpdateCheckResult::Unknown;
            };
            let newer = tag
                .as_deref()
                .filter(|tag| is_newer_release(tag, &self.deps.version));
            match newer {
                Some(tag) => {
                    (self.deps.publish)(Some(UpdateNotice {
                        version: tag.strip_prefix('v').unwrap_or(tag).to_string(),
                        url: release_page_url(tag),
                    }));
                    UpdateCheckResult::Newer
                }
                None => {
                    (self.deps.publish)(None);
                    UpdateCheckResult::Latest
                }
            }
        })();
        self.schedule(DAY);
        found
    }
}

pub fn result_name(result: UpdateCheckResult) -> &'static str {
    match serde_json::to_value(result)
        .ok()
        .as_ref()
        .and_then(Value::as_str)
    {
        Some("newer") => "newer",
        Some("latest") => "latest",
        Some("off") => "off",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_versions_compare_as_semver() {
        assert!(is_newer_release("v1.10.0", "1.9.0"));
        assert!(!is_newer_release("2.0.0-beta.1", "2.0.0"));
        assert!(is_newer_release("0.1.0-alpha.10", "0.1.0-alpha.9"));
        assert!(is_newer_release("0.1.0-beta", "0.1.0-alpha.9"));
        assert!(!is_newer_release("nonsense", "0.1.0"));
        assert!(is_prerelease("0.1.0-alpha.1") && !is_prerelease("0.1.0"));
        assert_eq!(
            newest_tag(["v0.1.0-alpha.2", "x", "v0.1.0-alpha.10"]),
            Some("v0.1.0-alpha.10")
        );
        assert_eq!(
            release_page_url("v0.1.0+b/1"),
            "https://github.com/pablonification/edunex-plus/releases/tag/v0.1.0%2Bb%2F1"
        );
    }
}
