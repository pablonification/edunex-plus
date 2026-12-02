//! What the shell reads (sidebar, top bar, status, bell, Settings, search, the welcome): the snapshot the
//! engine published (or the demo's) as `crates/core`'s models, plus the words in one language at its moment.

use crate::vm::Lang;
use edunex_core::format::Format;
use edunex_core::models::{
    Account, Alert, AlertHistory, Settings, SixStudent, SourceAsks, SourceId,
    SourceState, SourceStatus, UpdateNotice,
};
use edunex_core::strings::{Var, translate};
use edunex_desktop::data::Snapshot;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// The shell's view of a snapshot.
#[derive(Clone, Debug)]
pub struct ShellWorld {
    pub now: f64,
    pub statuses: Vec<SourceStatus>,
    pub account: Option<Account>,
    pub student: Option<SixStudent>,
    pub alerts: Option<AlertHistory>,
    /// What the data itself shows changed (`recentChanges` in src/core/needs.ts): the demo's `derived.changes`
    /// until `crates/core` works it out.
    pub changes: Vec<Alert>,
    pub settings: Settings,
    pub update: Option<UpdateNotice>,
    /// The term's courses as the sidebar shows them (code, name, color).
    pub courses: Vec<crate::screens::tasks::world::TermCourse>,
    /// Whether a relay for problem reports is set (`store.relay`).
    pub relay: bool,
    pub version: String,
}

fn read<T: DeserializeOwned>(value: Option<&Value>) -> Option<T> {
    serde_json::from_value(value?.clone()).ok()
}

impl ShellWorld {
    pub fn from_snapshot(snapshot: &Snapshot) -> ShellWorld {
        let statuses: Vec<SourceStatus> = snapshot
            .statuses
            .iter()
            .filter_map(|s| serde_json::from_value(s.clone()).ok())
            .collect();
        let null = Value::Null;
        let derived = snapshot.derived.as_deref().unwrap_or(&null);
        let changes: Vec<Alert> = read(Some(&derived["changes"])).unwrap_or_default();
        let settings: Settings = serde_json::from_value(snapshot.settings.clone())
            .unwrap_or_else(|_| edunex_engine::engine::settings::defaults());
        let world = crate::screens::tasks::world::World::from_snapshot(snapshot);
        ShellWorld {
            now: snapshot.now as f64,
            statuses,
            account: read(snapshot.dataset("edunex.account")),
            student: read(snapshot.dataset("six.student")),
            alerts: read(snapshot.dataset("app.alerts")),
            changes,
            settings,
            update: read(snapshot.dataset("app.update")),
            courses: world.courses,
            relay: false,
            version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }

    /// The demo's snapshot.
    #[cfg(test)]
    pub fn demo() -> ShellWorld {
        ShellWorld::from_snapshot(&Snapshot::demo())
    }

    /// A source's status; signed out when the engine hasn't said.
    pub fn status(&self, source: SourceId) -> SourceStatus {
        self.statuses
            .iter()
            .find(|s| s.source == source)
            .cloned()
            .unwrap_or(SourceStatus {
                source,
                state: SourceState::SignedOut,
                updated_at: None,
                detail: None,
                changed_pages: None,
                asks: None,
            })
    }

    /// Changes a status (tests and scenarios).
    #[cfg(test)]
    pub fn with_state(mut self, source: SourceId, state: SourceState) -> ShellWorld {
        let mut status = self.status(source);
        status.state = state;
        self.statuses.retain(|s| s.source != source);
        self.statuses.push(status);
        self
    }

    #[cfg(test)]
    pub fn with_asks(mut self, source: SourceId, asks: SourceAsks) -> ShellWorld {
        for s in &mut self.statuses {
            if s.source == source {
                s.asks = Some(asks);
            }
        }
        self
    }

    /// Nobody is in: the welcome screen (src/app/app.tsx `nobodyIn`).
    pub fn nobody_in(&self) -> bool {
        self.status(SourceId::Edunex).state == SourceState::SignedOut
            && self.account.is_none()
            && self.status(SourceId::Six).state == SourceState::SignedOut
            && self.student.is_none()
    }

    /// The Student's first name (`firstName` in src/app/names.ts), from Edunex, else SIX.
    pub fn first_name(&self) -> Option<String> {
        let name = self
            .account
            .as_ref()
            .map(|a| a.name.clone())
            .or_else(|| self.student.as_ref().map(|s| s.name.clone()))?;
        first_name(&name)
    }
}

/// The source's id as the strings name it (`source.edunex`).
pub fn source_id(source: SourceId) -> &'static str {
    match source {
        SourceId::Edunex => "edunex",
        SourceId::Six => "six",
        SourceId::Itb => "itb",
    }
}

/// A status's state as the strings name it (`status.signed-out`).
pub fn state_id(state: SourceState) -> &'static str {
    match state {
        SourceState::SignedOut => "signed-out",
        SourceState::Connecting => "connecting",
        SourceState::Live => "live",
        SourceState::Offline => "offline",
        SourceState::Expired => "expired",
        SourceState::Changed => "changed",
        SourceState::ActionNeeded => "action-needed",
    }
}

pub fn asks_is(status: &SourceStatus, asks: SourceAsks) -> bool {
    status.asks == Some(asks)
}

/// Words and times in one language at the snapshot's moment.
pub struct Words {
    pub lang: edunex_core::Lang,
    pub f: Format,
}

impl Words {
    pub fn new(lang: Lang, now: f64) -> Words {
        let lang = crate::screens::tasks::world::lang(lang);
        Words {
            lang,
            f: Format::wib(lang, now),
        }
    }

    pub fn t(&self, key: &str) -> String {
        translate(self.lang, key, &[])
    }

    pub fn tv(&self, key: &str, vars: &[(&str, Var)]) -> String {
        translate(self.lang, key, vars)
    }

    /// With one string variable.
    pub fn ts(&self, key: &str, name: &str, value: &str) -> String {
        translate(self.lang, key, &[(name, Var::Str(value.to_string()))])
    }

    pub fn source(&self, source: SourceId) -> String {
        self.t(&format!("source.{}", source_id(source)))
    }
}

/// `facts`: the facts joined with " · ", blanks dropped (Meta in src/app/ui/layout.tsx). Never starts or ends
/// with the separator, nor doubles it.
pub fn facts(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// The name as the app shows it (src/app/names.ts `displayName`): one written all in capitals gets each word's
/// first letter (after a space, `'` or `-`) capitalised; any other is kept as written, spaces tidied.
pub fn display_name(name: &str) -> String {
    let clean = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean != clean.to_uppercase() {
        return clean;
    }
    let mut out = String::with_capacity(clean.len());
    let mut start = true;
    for c in clean.to_lowercase().chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c.is_whitespace() || c == '\'' || c == '-';
    }
    out
}

pub fn first_name(name: &str) -> Option<String> {
    display_name(name)
        .split(' ')
        .next()
        .filter(|w| !w.is_empty())
        .map(String::from)
}

/// A name without the titles around it (`bareName`: "Dr. Siti Rahma, S.T." → "Siti Rahma").
fn bare_name(name: &str) -> String {
    let mut rest = name.split(',').next().unwrap_or("").to_string();
    loop {
        let lower = rest.to_lowercase();
        let title = ["prof", "drs", "dra", "dr", "ir", "hj", "h"]
            .iter()
            .find_map(|t| {
                let after = lower.strip_prefix(t)?;
                let after = after.strip_prefix('.').unwrap_or(after);
                let gap = after.len() - after.trim_start().len();
                (gap > 0).then(|| lower.len() - after.len() + gap)
            });
        match title {
            Some(cut) => rest = rest[cut..].to_string(),
            None => return rest,
        }
    }
}

/// Two letters for the avatar (`initials`).
pub fn initials(name: &str) -> String {
    display_name(&bare_name(name))
        .split(' ')
        .take(2)
        .filter_map(|w| w.chars().next())
        .collect::<String>()
        .to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn names_written_in_capitals_are_shown_as_people_write_them() {
        assert_eq!(display_name("  DIMAS  ADI-PUTRA "), "Dimas Adi-Putra");
        assert_eq!(display_name("Dimas van Dijk"), "Dimas van Dijk");
        assert_eq!(initials("Dr. Siti Rahma, S.T."), "SR");
        assert_eq!(first_name("NADIA PUTRI"), Some("Nadia".into()));
    }

    // fix(ui): stop rows from starting or ending with a stray "·" (#93).
    // proof: mutation: facts keeps blank parts, so a line starts, ends or doubles " · ".
    proptest! {
        #[test]
        fn fix_7e703ad136_facts_never_start_end_or_double_the_separator(
            parts in proptest::collection::vec(prop_oneof!["", " ", "  ", "[A-Za-z0-9 ]{1,8}"], 0..8)
        ) {
            let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
            let line = facts(&refs);
            prop_assert!(!line.starts_with(" · ") && !line.starts_with('·'));
            prop_assert!(!line.ends_with(" · ") && !line.ends_with('·'));
            prop_assert!(!line.contains("·  ·") && !line.contains(" ·  · "));
            let kept = parts.iter().filter(|p| !p.trim().is_empty()).count();
            prop_assert_eq!(line.matches(" · ").count(), kept.saturating_sub(1));
        }
    }
}
