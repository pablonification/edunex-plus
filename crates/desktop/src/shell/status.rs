//! How each source is doing (src/app/shell/source-status.tsx): the top bar's one quiet status control, the panel
//! it opens (each source in words with its fix, and "Perbarui sekarang"), and the banner under the top bar when
//! something needs the Student.

use super::world::{ShellWorld, Words, asks_is, source_id, state_id};
use edunex_core::models::{SourceAsks, SourceId, SourceState, SourceStatus};

/// A sign-in's step past the Student's part (`SignInStep`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInStep {
    Joining,
    Finishing,
    Slow,
}

/// What's going on right now that the snapshot doesn't say: sources being read, sign-ins under way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// Sources a refresh is reading.
    pub reading: Vec<SourceId>,
    pub edunex_step: Option<SignInStep>,
    pub six_step: Option<SignInStep>,
    /// Sources whose sign-in window is open (the Student's own).
    pub signing_in: Vec<SourceId>,
}

impl Live {
    pub fn step(&self, source: SourceId) -> Option<SignInStep> {
        match source {
            SourceId::Edunex => self.edunex_step,
            SourceId::Six => self.six_step,
            SourceId::Itb => None,
        }
    }
}

/// The mark beside a state: 0 dot (live), 1 spinner, 2 wifi-off, 3 amber dot, 4 warning triangle (danger),
/// 5 clipboard (warning), 6 hollow ring (signed out).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Live,
    Spinner,
    Offline,
    Expired,
    Changed,
    Asked,
    SignedOut,
}

impl Mark {
    pub fn of(state: SourceState, busy: bool) -> Mark {
        if busy || state == SourceState::Connecting {
            return Mark::Spinner;
        }
        match state {
            SourceState::Live => Mark::Live,
            SourceState::Offline => Mark::Offline,
            SourceState::Expired => Mark::Expired,
            SourceState::Changed => Mark::Changed,
            SourceState::ActionNeeded => Mark::Asked,
            _ => Mark::SignedOut,
        }
    }
    pub fn index(self) -> i32 {
        self as i32
    }
}

/// The control's tint: 0 quiet, 1 warning (amber), 2 danger (red).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Quiet,
    Warning,
    Danger,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TopStatus {
    pub state: SourceState,
    pub text: String,
    pub said: String,
    pub mark: Mark,
    pub tint: Tint,
}

/// What a row's (or the banner's) button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fix {
    None,
    SignIn { again: bool },
    SignOut,
    OpenSource,
    TryAgain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceRow {
    pub source: SourceId,
    pub name: String,
    pub word: String,
    /// 0 muted, 2 warning, 3 danger (vm::Tone's numbers).
    pub word_tone: i32,
    pub line: String,
    pub mark: Mark,
    pub fix: Fix,
    pub fix_label: String,
    pub fix_primary: bool,
    pub busy: bool,
    pub report: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Panel {
    pub title: String,
    pub rows: Vec<SourceRow>,
    pub refresh_label: String,
    pub refresh_busy: bool,
    pub refresh_enabled: bool,
}

/// The banner's look: 0 offline (grey), 1 warning (amber), 2 danger (red).
#[derive(Clone, Debug, PartialEq)]
pub struct Banner {
    pub source: SourceId,
    pub state: SourceState,
    pub tone: i32,
    /// 0 wifi-off, 1 lock, 2 clipboard, 3 warning triangle.
    pub icon: i32,
    pub title: String,
    pub detail: String,
    pub fix: Fix,
    pub fix_label: String,
    /// "Coba lagi" beside "Buka …" (a source asking for something).
    pub try_again: bool,
    pub report: bool,
    pub closable: bool,
    /// Dismissed until the problem changes.
    pub key: String,
}

/// The worst thing going on across the signed-in sources (`overall`).
pub fn overall(states: &[SourceState]) -> SourceState {
    use SourceState::*;
    for state in [Changed, Expired, ActionNeeded, Offline, Connecting, Live] {
        if states.contains(&state) {
            return state;
        }
    }
    SignedOut
}

fn signed_in(world: &ShellWorld) -> Vec<SourceStatus> {
    [SourceId::Edunex, SourceId::Six]
        .into_iter()
        .map(|s| world.status(s))
        .filter(|s| s.state != SourceState::SignedOut)
        .collect()
}

/// The top bar's status control (`SyncStatus`).
pub fn top(world: &ShellWorld, live: &Live, w: &Words) -> TopStatus {
    let signed_in = signed_in(world);
    let going: Vec<&SourceStatus> = signed_in
        .iter()
        .filter(|s| live.reading.contains(&s.source))
        .collect();
    let worst = overall(&signed_in.iter().map(|s| s.state).collect::<Vec<_>>());
    let state = if !going.is_empty() && matches!(worst, SourceState::Live | SourceState::SignedOut)
    {
        SourceState::Connecting
    } else {
        worst
    };
    let troubled = signed_in.iter().find(|s| {
        s.state == state
            && matches!(
                state,
                SourceState::Changed | SourceState::Expired | SourceState::ActionNeeded
            )
    });
    let unreachable: Vec<&SourceStatus> = signed_in
        .iter()
        .filter(|s| s.state == SourceState::Offline)
        .collect();
    let updated = signed_in
        .iter()
        .filter_map(|s| s.updated_at)
        .fold(0.0, f64::max);
    let text = if state == SourceState::Connecting {
        if going.len() == 1 && signed_in.len() > 1 {
            w.ts("sync.checkingOne", "source", &w.source(going[0].source))
        } else {
            w.t("sync.checking")
        }
    } else if let Some(troubled) = troubled {
        let key = match state {
            SourceState::Expired => "sync.expired",
            SourceState::ActionNeeded => "sync.actionNeeded",
            _ => "status.changed",
        };
        w.ts(key, "source", &w.source(troubled.source))
    } else if state == SourceState::Offline {
        if unreachable.len() < signed_in.len() {
            w.ts(
                "sync.offlineOne",
                "source",
                &w.source(unreachable[0].source),
            )
        } else {
            w.t("status.offline")
        }
    } else if updated > 0.0 {
        w.ts("status.updated", "when", &w.f.from_now(updated))
    } else {
        w.t("status.neverUpdated")
    };
    TopStatus {
        said: format!("{}: {text}", w.t("sync.title")),
        mark: Mark::of(state, state == SourceState::Connecting),
        tint: match state {
            SourceState::Changed => Tint::Danger,
            SourceState::Expired | SourceState::ActionNeeded => Tint::Warning,
            _ => Tint::Quiet,
        },
        state,
        text,
    }
}

/// What a source in "action-needed" asks of the Student (`askedHint`).
fn asked_hint(status: &SourceStatus, source: &str, w: &Words) -> String {
    if asks_is(status, SourceAsks::Student) {
        w.t("status.notStudentHint")
    } else if asks_is(status, SourceAsks::Datainduk) {
        w.t("status.dataIndukHint")
    } else {
        w.ts("status.actionNeededHint", "source", source)
    }
}

fn hint_for(status: &SourceStatus, source: &str, w: &Words) -> Option<String> {
    match status.state {
        SourceState::ActionNeeded => Some(asked_hint(status, source, w)),
        SourceState::Expired => Some(w.ts("status.expiredHint", "source", source)),
        SourceState::Changed => Some(w.ts("status.changedHint", "source", source)),
        SourceState::Offline => Some(w.ts("status.offlineHint", "source", source)),
        _ => None,
    }
}

/// What a sign-in says while the Student has nothing to do in it (`useSignInNote`).
pub fn sign_in_note(source: SourceId, live: &Live, w: &Words) -> Option<(SignInStep, String)> {
    let step = live.step(source)?;
    let name = w.source(source);
    let text = match step {
        SignInStep::Slow => w.ts("signIn.slow", "source", &name),
        SignInStep::Joining => w.ts("signIn.joining", "source", &name),
        SignInStep::Finishing => w.ts("signIn.finishing", "source", &name),
    };
    Some((step, text))
}

/// The panel (`SyncStatus`'s popover): Edunex, SIX, ITB, then "Perbarui sekarang".
pub fn panel(world: &ShellWorld, live: &Live, w: &Words) -> Panel {
    let rows = [SourceId::Edunex, SourceId::Six, SourceId::Itb]
        .into_iter()
        .map(|source| source_row(world, live, w, source))
        .collect();
    let busy = !live.reading.is_empty();
    Panel {
        title: w.t("sync.title"),
        rows,
        refresh_label: w.t(if busy {
            "sync.checking"
        } else {
            "sync.refreshNow"
        }),
        refresh_busy: busy,
        refresh_enabled: !signed_in(world).is_empty(),
    }
}

fn source_row(world: &ShellWorld, live: &Live, w: &Words, source: SourceId) -> SourceRow {
    let status = world.status(source);
    let name = w.source(source);
    let refreshing = live.reading.contains(&source);
    let signing_in = live.signing_in.contains(&source);
    let needs_sign_in = source != SourceId::Itb
        && matches!(status.state, SourceState::Expired | SourceState::SignedOut);
    let note = sign_in_note(source, live, w);
    let hint = match (&note, needs_sign_in) {
        (Some((_, text)), true) => Some(text.clone()),
        _ if refreshing => Some(w.t("sync.checking")),
        _ => hint_for(&status, &name, w),
    };
    let line = hint.unwrap_or_else(|| match status.updated_at {
        Some(at) => w.ts("status.updated", "when", &w.f.from_now(at)),
        None => w.t("status.neverUpdated"),
    });
    let word = if status.state == SourceState::Changed {
        w.t("status.changedShort")
    } else {
        w.t(&format!("status.{}", state_id(status.state)))
    };
    let word_tone = match status.state {
        SourceState::Expired | SourceState::ActionNeeded => 2,
        SourceState::Changed => 3,
        _ => 1,
    };
    let (fix, fix_label, fix_primary) = if needs_sign_in {
        let again = status.state == SourceState::Expired;
        let label = if again {
            w.t("action.signInAgain")
        } else {
            w.ts("action.signInTo", "source", &name)
        };
        (Fix::SignIn { again }, label, again)
    } else if status.state == SourceState::ActionNeeded && asks_is(&status, SourceAsks::Student) {
        (Fix::SignOut, w.t("action.signOut"), true)
    } else if status.state == SourceState::ActionNeeded {
        (
            Fix::OpenSource,
            w.ts("action.openSource", "source", &name),
            true,
        )
    } else if matches!(status.state, SourceState::Changed | SourceState::Offline) {
        (Fix::TryAgain, w.t("action.tryAgain"), false)
    } else {
        (Fix::None, String::new(), false)
    };
    SourceRow {
        source,
        mark: Mark::of(status.state, refreshing || signing_in),
        busy: if needs_sign_in {
            signing_in
        } else {
            refreshing
        },
        report: status.state == SourceState::Changed && source != SourceId::Itb,
        name,
        word,
        word_tone,
        line,
        fix,
        fix_label,
        fix_primary,
    }
}

/// Under the top bar on every screen (`ProblemBanner`); None when nothing needs the Student, or it was closed.
pub fn banner(
    world: &ShellWorld,
    live: &Live,
    w: &Words,
    dismissed: Option<&str>,
) -> Option<Banner> {
    let both = [world.status(SourceId::Edunex), world.status(SourceId::Six)];
    let has = |s: &SourceStatus| match s.source {
        SourceId::Edunex => world.account.is_some(),
        _ => world.student.is_some(),
    };
    let signed_in: Vec<&SourceStatus> = both
        .iter()
        .filter(|s| s.state != SourceState::SignedOut)
        .collect();
    let problem = both
        .iter()
        .find(|s| s.state == SourceState::Changed)
        .or_else(|| {
            both.iter().find(|s| {
                s.state == SourceState::Expired || (s.state == SourceState::SignedOut && has(s))
            })
        })
        .or_else(|| both.iter().find(|s| s.state == SourceState::ActionNeeded))
        .or_else(|| {
            let all_offline = signed_in.iter().all(|s| s.state == SourceState::Offline);
            let any_offline = both.iter().any(|s| s.state == SourceState::Offline);
            (all_offline && any_offline)
                .then(|| both.iter().find(|s| s.state == SourceState::Offline))
                .flatten()
        })?;
    let key = format!("{}:{}", source_id(problem.source), state_id(problem.state));
    if dismissed == Some(key.as_str()) {
        return None;
    }
    let name = w.source(problem.source);
    let offline = problem.state == SourceState::Offline;
    let needs_sign_in = matches!(problem.state, SourceState::Expired | SourceState::SignedOut);
    let asked = problem.state == SourceState::ActionNeeded;
    let last_update = both.iter().filter_map(|s| s.updated_at).fold(0.0, f64::max);
    let title = if offline {
        w.t("banner.offline")
    } else if problem.state == SourceState::Expired {
        w.ts("banner.expired", "source", &name)
    } else if problem.state == SourceState::SignedOut {
        w.ts("banner.signedOut", "source", &name)
    } else if asked {
        if asks_is(problem, SourceAsks::Datainduk) {
            w.t("banner.dataInduk")
        } else if asks_is(problem, SourceAsks::Student) {
            w.ts("banner.notStudent", "source", &name)
        } else {
            w.ts("banner.actionNeeded", "source", &name)
        }
    } else {
        w.ts("banner.changed", "source", &name)
    };
    let note = needs_sign_in
        .then(|| sign_in_note(problem.source, live, w))
        .flatten();
    let detail = match note {
        Some((_, text)) => text,
        None if offline => {
            if last_update > 0.0 {
                w.ts("banner.offlineHint", "time", &w.f.time(last_update))
            } else {
                String::new()
            }
        }
        None if problem.state == SourceState::Changed => {
            w.ts("status.changedHint", "source", &name)
        }
        None if asked => asked_hint(problem, &name, w),
        None => w.t("banner.keptHint"),
    };
    let (fix, fix_label) = if needs_sign_in {
        let again = problem.state == SourceState::Expired;
        (
            Fix::SignIn { again },
            if again {
                w.t("action.signInAgain")
            } else {
                w.ts("action.signInTo", "source", &name)
            },
        )
    } else if asked && asks_is(problem, SourceAsks::Student) {
        (Fix::SignOut, w.t("action.signOut"))
    } else if asked {
        (Fix::OpenSource, w.ts("action.openSource", "source", &name))
    } else {
        (Fix::TryAgain, w.t("action.tryAgain"))
    };
    Some(Banner {
        source: problem.source,
        state: problem.state,
        tone: if problem.state == SourceState::Changed {
            2
        } else if offline {
            0
        } else {
            1
        },
        icon: if offline {
            0
        } else if needs_sign_in {
            1
        } else if asked {
            2
        } else {
            3
        },
        title,
        detail,
        try_again: asked && !asks_is(problem, SourceAsks::Student),
        report: problem.state == SourceState::Changed,
        closable: !offline,
        fix,
        fix_label,
        key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang;

    fn words(world: &ShellWorld) -> Words {
        Words::new(Lang::Id, world.now)
    }

    #[test]
    fn every_source_fresh_is_quiet_with_when_it_last_updated() {
        let world = ShellWorld::demo();
        let w = words(&world);
        let top = top(&world, &Live::default(), &w);
        assert_eq!(top.state, SourceState::Live);
        assert_eq!(top.tint, Tint::Quiet);
        assert!(top.text.starts_with("Diperbarui "), "{}", top.text);
        assert_eq!(top.said, format!("Status data: {}", top.text));
        assert!(banner(&world, &Live::default(), &w, None).is_none());
    }

    #[test]
    fn the_panel_lists_edunex_six_and_itb_with_refresh() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::En, world.now);
        let panel = panel(&world, &Live::default(), &w);
        let names: Vec<&str> = panel.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Edunex", "SIX", w.t("source.itb").as_str()]);
        assert!(panel.rows.iter().all(|r| r.fix == Fix::None));
        assert_eq!(panel.refresh_label, "Refresh now");
        assert!(panel.refresh_enabled);
    }

    #[test]
    fn six_changed_is_named_red_with_its_report_and_try_again() {
        let world = ShellWorld::demo().with_state(SourceId::Six, SourceState::Changed);
        let w = words(&world);
        let top = top(&world, &Live::default(), &w);
        assert_eq!(top.tint, Tint::Danger);
        assert_eq!(top.text, w.ts("status.changed", "source", "SIX"));
        let row = &panel(&world, &Live::default(), &w).rows[1];
        assert_eq!(row.fix, Fix::TryAgain);
        assert!(row.report);
        assert_eq!(row.word, w.t("status.changedShort"));
        let banner = banner(&world, &Live::default(), &w, None).expect("a banner");
        assert_eq!(banner.tone, 2);
        assert_eq!(banner.title, w.ts("banner.changed", "source", "SIX"));
        assert!(banner.report && banner.closable);
        assert!(super::banner(&world, &Live::default(), &w, Some(&banner.key)).is_none());
    }

    #[test]
    fn offline_everywhere_says_so_with_the_last_time_and_cannot_be_closed() {
        let world = ShellWorld::demo()
            .with_state(SourceId::Edunex, SourceState::Offline)
            .with_state(SourceId::Six, SourceState::Offline);
        let w = words(&world);
        assert_eq!(
            top(&world, &Live::default(), &w).text,
            w.t("status.offline")
        );
        let banner = banner(&world, &Live::default(), &w, None).expect("a banner");
        assert_eq!(banner.title, w.t("banner.offline"));
        assert!(banner.detail.contains(':'), "{}", banner.detail);
        assert!(!banner.closable);
        assert_eq!(banner.fix, Fix::TryAgain);
    }

    #[test]
    fn one_source_offline_names_it_without_a_banner() {
        let world = ShellWorld::demo().with_state(SourceId::Six, SourceState::Offline);
        let w = words(&world);
        assert_eq!(
            top(&world, &Live::default(), &w).text,
            w.ts("sync.offlineOne", "source", "SIX")
        );
        assert!(banner(&world, &Live::default(), &w, None).is_none());
    }

    #[test]
    fn signed_out_with_saved_data_asks_to_sign_in() {
        let world = ShellWorld::demo().with_state(SourceId::Edunex, SourceState::SignedOut);
        let w = words(&world);
        let banner = banner(&world, &Live::default(), &w, None).expect("a banner");
        assert_eq!(banner.fix, Fix::SignIn { again: false });
        assert_eq!(
            banner.fix_label,
            w.ts("action.signInTo", "source", "Edunex")
        );
        assert_eq!(banner.detail, w.t("banner.keptHint"));
        let row = &panel(&world, &Live::default(), &w).rows[0];
        assert_eq!(row.fix, Fix::SignIn { again: false });
        assert!(!row.fix_primary);
    }

    #[test]
    fn a_sign_in_finishing_out_of_sight_says_so_in_the_banner_and_the_row() {
        let world = ShellWorld::demo().with_state(SourceId::Edunex, SourceState::Expired);
        let w = words(&world);
        let live = Live {
            edunex_step: Some(SignInStep::Finishing),
            ..Live::default()
        };
        let text = w.ts("signIn.finishing", "source", "Edunex");
        assert_eq!(banner(&world, &live, &w, None).unwrap().detail, text);
        assert_eq!(panel(&world, &live, &w).rows[0].line, text);
    }

    #[test]
    fn a_source_asking_for_data_induk_opens_it_and_tries_again() {
        let world = ShellWorld::demo()
            .with_state(SourceId::Six, SourceState::ActionNeeded)
            .with_asks(SourceId::Six, SourceAsks::Datainduk);
        let w = words(&world);
        let b = banner(&world, &Live::default(), &w, None).unwrap();
        assert_eq!(b.title, w.t("banner.dataInduk"));
        assert_eq!(b.fix, Fix::OpenSource);
        assert!(b.try_again);
        assert_eq!(top(&world, &Live::default(), &w).tint, Tint::Warning);
    }

    #[test]
    fn reading_one_of_two_says_which() {
        let world = ShellWorld::demo();
        let w = words(&world);
        let live = Live {
            reading: vec![SourceId::Six],
            ..Live::default()
        };
        let top = top(&world, &live, &w);
        assert_eq!(top.mark, Mark::Spinner);
        assert_eq!(top.text, w.ts("sync.checkingOne", "source", "SIX"));
        assert_eq!(panel(&world, &live, &w).refresh_label, w.t("sync.checking"));
    }

    #[test]
    fn nobody_signed_in_never_updated_and_refresh_is_off() {
        let world = ShellWorld::demo()
            .with_state(SourceId::Edunex, SourceState::SignedOut)
            .with_state(SourceId::Six, SourceState::SignedOut);
        let w = words(&world);
        assert_eq!(
            top(&world, &Live::default(), &w).text,
            w.t("status.neverUpdated")
        );
        assert!(!panel(&world, &Live::default(), &w).refresh_enabled);
    }

    // fix: what the real-data tour found: a place that needs SIX offers SIX's sign-in while SIX is signed out,
    // never nothing to do.
    // proof: mutation: only an expired SIX offers a sign-in (fails: SIX signed out, nothing saved).
    proptest::proptest! {
        #[test]
        fn fix_89e45cf20d_six_signed_out_always_offers_its_sign_in(
            edunex in 0usize..7, saved in proptest::bool::ANY, en in proptest::bool::ANY
        ) {
            let states = [
                SourceState::SignedOut, SourceState::Connecting, SourceState::Live, SourceState::Offline,
                SourceState::Expired, SourceState::Changed, SourceState::ActionNeeded,
            ];
            let mut world = ShellWorld::demo()
                .with_state(SourceId::Edunex, states[edunex])
                .with_state(SourceId::Six, SourceState::SignedOut);
            if !saved {
                world.student = None;
            }
            let w = Words::new(if en { Lang::En } else { Lang::Id }, world.now);
            let six = &panel(&world, &Live::default(), &w).rows[1];
            proptest::prop_assert_eq!(&six.fix, &Fix::SignIn { again: false });
            proptest::prop_assert_eq!(&six.fix_label, &w.ts("action.signInTo", "source", "SIX"));
        }
    }
}
