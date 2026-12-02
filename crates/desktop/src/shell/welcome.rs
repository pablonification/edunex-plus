//! First run (and after signing out everything): connect Edunex and SIX, then read the semester
//! (src/app/shell/welcome.tsx). Three steps on a dark stage: the promise, connecting (the app between Edunex
//! and SIX, each linking to it as it connects; one big button that changes what it says, a quiet "Lewati SIX"
//! beside it once one is in), and reading (counts coming in until Beranda has what it shows). This works out
//! the words and states; the stage is `ui/shell/welcome.slint`.

use super::status::{Live, SignInStep, sign_in_note};
use super::world::{ShellWorld, Words, display_name};
use edunex_core::models::{SourceId, SourceState};
use edunex_core::strings::Var;
use edunex_desktop::data::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Hello,
    Connect,
    Reading,
}

impl Step {
    pub fn index(self) -> i32 {
        match self {
            Step::Hello => 0,
            Step::Connect => 1,
            Step::Reading => 2,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    pub name: String,
    /// Who is signed in, or what's going on.
    pub line: String,
    /// 0 faint, 1 muted, 2 warning.
    pub tone: i32,
    pub hint: String,
    pub connected: bool,
    /// Its logo connects it (while the big button is the other system's).
    pub connects: bool,
    pub said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Connect {
    pub title: String,
    pub lead: String,
    pub edunex: Tile,
    pub six: Tile,
    /// The big pill's words, and whether it's busy (waiting, bringing the other along).
    pub pill: String,
    pub pill_said: String,
    pub pill_busy: bool,
    /// Which system the pill connects; None: it moves on ("Lanjut").
    pub offer: Option<SourceId>,
    /// The quiet "Lewati SIX" beside it, while the other system is still apart.
    pub skip: Option<String>,
    pub waiting_hint: Option<String>,
    pub read_only: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub title: String,
    /// "5 mata kuliah", "12 tugas", "40 pertemuan": the number and its words.
    pub counts: Vec<(String, String)>,
    pub ready: bool,
    /// What's still coming in ("Edunex · Tugas"), or that it's done.
    pub status: String,
    /// 0..1: how much is in (the preview's focus).
    pub progress: f32,
    pub open: String,
}

fn connected(state: SourceState) -> bool {
    !matches!(state, SourceState::SignedOut | SourceState::Expired)
}

/// The step's words (`Connect` in welcome.tsx). `six_asked`: the Student pressed SIX's own button.
pub fn connect(world: &ShellWorld, live: &Live, w: &Words, six_asked: bool) -> Connect {
    let edunex = connected(world.status(SourceId::Edunex).state);
    let six = connected(world.status(SourceId::Six).state);
    let name = world.first_name();
    let any = edunex || six;
    let both = edunex && six;
    let waiting = [SourceId::Edunex, SourceId::Six].iter().any(|s| {
        live.signing_in.contains(s)
            && !connected(world.status(*s).state)
            && live.step(*s) != Some(SignInStep::Joining)
    });
    let offer = if !edunex {
        Some(SourceId::Edunex)
    } else if !six {
        Some(SourceId::Six)
    } else {
        None
    };
    let joining = offer.is_some_and(|o| any && live.step(o) == Some(SignInStep::Joining));
    let title = if any {
        match &name {
            Some(name) => w.ts("welcome.connectedTitle", "name", name),
            None => w.t("welcome.connectedTitlePlain"),
        }
    } else {
        w.t("welcome.connectTitle")
    };
    let lead = if both {
        w.t(if six_asked {
            "welcome.bothConnected"
        } else {
            "welcome.sixCameAlong"
        })
    } else if any && !joining {
        w.t(if edunex {
            "welcome.sixLater"
        } else {
            "welcome.edunexLater"
        })
    } else {
        w.t("welcome.connectLead")
    };
    let (pill, pill_said) = match offer {
        Some(o) => {
            let source = w.source(o);
            let said = w.ts("welcome.connectSource", "source", &source);
            let words = if waiting {
                w.t("welcome.waitingShort")
            } else if joining {
                w.ts("welcome.bringingAlong", "source", &source)
            } else {
                said.clone()
            };
            (words, said)
        }
        None => (w.t("welcome.continue"), w.t("welcome.continue")),
    };
    // The quiet pill names what it leaves out: never a bare "Lewati".
    let skip = (any && offer.is_some()).then(|| {
        w.ts(
            "welcome.skipSource",
            "source",
            &w.source(offer.unwrap_or(SourceId::Six)),
        )
    });
    Connect {
        title,
        lead,
        edunex: tile(world, live, w, SourceId::Edunex, false),
        six: tile(world, live, w, SourceId::Six, !any),
        pill,
        pill_said,
        pill_busy: waiting || joining,
        offer,
        skip,
        waiting_hint: waiting.then(|| w.t("welcome.waitingHint")),
        read_only: w.t("welcome.readOnly"),
    }
}

fn tile(world: &ShellWorld, live: &Live, w: &Words, source: SourceId, connects: bool) -> Tile {
    let status = world.status(source);
    let name = w.source(source);
    let is_in = connected(status.state);
    let who = match source {
        SourceId::Edunex => world
            .account
            .as_ref()
            .map(|a| super::world::facts(&[&display_name(&a.name), &a.nim])),
        _ => world
            .student
            .as_ref()
            .map(|s| s.program.clone().unwrap_or_else(|| s.nim.clone())),
    };
    let note = sign_in_note(source, live, w);
    let (line, tone, hint) = if is_in && who.is_some() {
        (who.unwrap_or_default(), 1, String::new())
    } else if status.state == SourceState::ActionNeeded {
        (w.t("status.action-needed"), 2, String::new())
    } else if is_in {
        (w.t("welcome.readingName"), 1, String::new())
    } else if status.state == SourceState::Connecting {
        (w.t("status.connecting"), 0, String::new())
    } else if let Some((step, text)) = note {
        let hint = if step == SignInStep::Slow {
            w.t("signIn.slowHint")
        } else {
            String::new()
        };
        (text, if step == SignInStep::Slow { 2 } else { 0 }, hint)
    } else {
        (w.t("welcome.notConnected"), 0, String::new())
    };
    Tile {
        said: w.ts("welcome.connectSource", "source", &name),
        name,
        line,
        tone,
        hint,
        connected: is_in,
        connects,
    }
}

const SCAN_EDUNEX: [&str; 7] = [
    "edunex.courses",
    "edunex.tasks",
    "edunex.outline",
    "edunex.materials",
    "edunex.presence",
    "edunex.announcements",
    "edunex.exams",
];
const SCAN_SIX: [&str; 3] = ["six.courses", "six.schedule", "six.transcript"];
const HOME_EDUNEX: [&str; 3] = ["edunex.courses", "edunex.tasks", "edunex.presence"];
const HOME_SIX: [&str; 2] = ["six.courses", "six.schedule"];

fn settled(snapshot: &Snapshot, world: &ShellWorld, source: SourceId, name: &str) -> bool {
    snapshot.dataset(name).is_some()
        || world
            .status(source)
            .changed_pages
            .as_ref()
            .is_some_and(|pages| pages.iter().any(|p| p.datasets.iter().any(|d| d == name)))
}

/// Beranda can speak without guessing (`homeReady`).
pub fn home_ready(snapshot: &Snapshot, world: &ShellWorld) -> bool {
    let signed_in: Vec<SourceId> = [SourceId::Edunex, SourceId::Six]
        .into_iter()
        .filter(|s| world.status(*s).state != SourceState::SignedOut)
        .collect();
    !signed_in.is_empty()
        && signed_in.iter().all(|s| {
            let parts: &[&str] = if *s == SourceId::Edunex {
                &HOME_EDUNEX
            } else {
                &HOME_SIX
            };
            let state = world.status(*s).state;
            parts.iter().all(|p| settled(snapshot, world, *s, p))
                || !matches!(state, SourceState::Connecting | SourceState::Live)
        })
}

/// The reading step (`Reading` in welcome.tsx); `patience`: it has waited long enough that "Buka" shows anyway.
pub fn reading(snapshot: &Snapshot, world: &ShellWorld, w: &Words) -> Reading {
    let ready = home_ready(snapshot, world);
    let signed_in: Vec<SourceId> = [SourceId::Edunex, SourceId::Six]
        .into_iter()
        .filter(|s| world.status(*s).state != SourceState::SignedOut)
        .collect();
    let parts: Vec<(SourceId, &str)> = signed_in
        .iter()
        .flat_map(|s| {
            let list: &[&str] = if *s == SourceId::Edunex {
                &SCAN_EDUNEX
            } else {
                &SCAN_SIX
            };
            list.iter().map(move |p| (*s, *p))
        })
        .collect();
    let missing: Vec<&(SourceId, &str)> = parts
        .iter()
        .filter(|(s, p)| !settled(snapshot, world, *s, p))
        .collect();
    let progress = if ready {
        1.0
    } else if parts.is_empty() {
        0.0
    } else {
        (parts.len() - missing.len()) as f32 / parts.len() as f32
    };
    let next = missing.iter().find(|(s, _)| {
        matches!(
            world.status(*s).state,
            SourceState::Connecting | SourceState::Live
        )
    });
    let courses = world.courses.len();
    let known =
        |code: &str| world.courses.is_empty() || world.courses.iter().any(|c| c.code == code);
    let tasks = snapshot
        .dataset("edunex.tasks")
        .and_then(|t| t.as_array())
        .map_or(0, |t| {
            t.iter()
                .filter(|t| known(t["courseCode"].as_str().unwrap_or("")))
                .count()
        });
    // The term's meetings: SIX's timetable for them, else Edunex's Presence sessions.
    let meetings = snapshot
        .dataset("six.schedule")
        .and_then(|s| s.as_array())
        .map(|s| {
            s.iter()
                .filter(|m| known(m["courseCode"].as_str().unwrap_or("")))
                .count()
        })
        .or_else(|| {
            snapshot
                .dataset("edunex.presence")
                .and_then(|p| p.as_object())
                .map(|p| {
                    p.iter()
                        .filter(|(c, _)| known(c))
                        .map(|(_, v)| v.as_array().map_or(0, Vec::len))
                        .sum()
                })
        })
        .unwrap_or(0);
    let count = |key: &str, n: usize| {
        (
            n.to_string(),
            w.tv(
                &format!("welcome.count.{key}"),
                &[("count", Var::Num(n as f64))],
            ),
        )
    };
    let title = if ready {
        match world.first_name() {
            Some(name) => w.ts("welcome.readyTitle", "name", &name),
            None => w.t("welcome.readyTitlePlain"),
        }
    } else {
        w.t("welcome.readingTitle")
    };
    let status = if ready {
        w.t("welcome.readingDone")
    } else {
        match next {
            Some((source, part)) => {
                super::world::facts(&[&w.source(*source), &w.t(&format!("scan.part.{part}"))])
            }
            None => w.t("welcome.readingWait"),
        }
    };
    Reading {
        title,
        counts: vec![
            count("courses", courses),
            count("tasks", tasks),
            count("meetings", meetings),
        ],
        ready,
        status,
        progress,
        open: w.t("welcome.open"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang;
    use proptest::prelude::*;

    fn first_run() -> ShellWorld {
        let mut world = ShellWorld::demo()
            .with_state(SourceId::Edunex, SourceState::SignedOut)
            .with_state(SourceId::Six, SourceState::SignedOut);
        world.account = None;
        world.student = None;
        world.settings.first_scan_done = false;
        world
    }

    #[test]
    fn before_anything_is_in_the_pill_connects_edunex_and_sixs_logo_connects_six() {
        let world = first_run();
        let w = Words::new(Lang::Id, world.now);
        let c = connect(&world, &Live::default(), &w, false);
        assert_eq!(c.title, w.t("welcome.connectTitle"));
        assert_eq!(c.offer, Some(SourceId::Edunex));
        assert_eq!(c.pill, w.ts("welcome.connectSource", "source", "Edunex"));
        assert!(c.skip.is_none());
        assert!(c.six.connects && !c.edunex.connects);
        assert_eq!(c.edunex.line, w.t("welcome.notConnected"));
    }

    #[test]
    fn while_the_window_is_open_it_waits_and_says_why() {
        let world = first_run();
        let w = Words::new(Lang::Id, world.now);
        let live = Live {
            signing_in: vec![SourceId::Edunex],
            ..Live::default()
        };
        let c = connect(&world, &live, &w, false);
        assert_eq!(c.pill, w.t("welcome.waitingShort"));
        assert!(c.pill_busy);
        assert_eq!(c.waiting_hint, Some(w.t("welcome.waitingHint")));
    }

    #[test]
    fn edunex_in_and_six_joining_brings_it_along() {
        let world = first_run().with_state(SourceId::Edunex, SourceState::Connecting);
        let w = Words::new(Lang::En, world.now);
        let live = Live {
            six_step: Some(SignInStep::Joining),
            ..Live::default()
        };
        let c = connect(&world, &live, &w, false);
        assert_eq!(c.pill, w.ts("welcome.bringingAlong", "source", "SIX"));
        assert_eq!(c.lead, w.t("welcome.connectLead"));
        assert_eq!(c.skip, Some(w.ts("welcome.skipSource", "source", "SIX")));
        assert_eq!(c.six.line, w.ts("signIn.joining", "source", "SIX"));
    }

    #[test]
    fn both_in_moves_on_and_names_the_student() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let c = connect(&world, &Live::default(), &w, false);
        assert_eq!(c.offer, None);
        assert_eq!(c.pill, w.t("welcome.continue"));
        assert_eq!(c.lead, w.t("welcome.sixCameAlong"));
        assert!(c.title.contains(&world.first_name().unwrap()));
        assert!(c.skip.is_none());
    }

    #[test]
    fn the_demo_has_read_everything_beranda_needs() {
        let snapshot = Snapshot::demo();
        let world = ShellWorld::from_snapshot(&snapshot);
        let w = Words::new(Lang::Id, world.now);
        let r = reading(&snapshot, &world, &w);
        assert!(r.ready);
        assert_eq!(r.progress, 1.0);
        assert_eq!(r.counts[0].0, world.courses.len().to_string());
        assert_eq!(r.status, w.t("welcome.readingDone"));
    }

    // fix(welcome): the quiet button says Skip SIX, so it's clear what pressing it leaves out (#242).
    // proof: mutation: the quiet pill's words leave the source out ("Lewati ").
    proptest! {
        #[test]
        fn fix_800e181205_the_quiet_button_names_what_it_skips(
            edunex in 0usize..7, six in 0usize..7, joining in any::<bool>(), en in any::<bool>()
        ) {
            let states = [
                SourceState::SignedOut, SourceState::Connecting, SourceState::Live, SourceState::Offline,
                SourceState::Expired, SourceState::Changed, SourceState::ActionNeeded,
            ];
            let world = first_run()
                .with_state(SourceId::Edunex, states[edunex])
                .with_state(SourceId::Six, states[six]);
            let w = Words::new(if en { Lang::En } else { Lang::Id }, world.now);
            let live = Live { six_step: joining.then_some(SignInStep::Joining), ..Live::default() };
            let c = connect(&world, &live, &w, false);
            if let Some(skip) = c.skip {
                let left_out = w.source(c.offer.expect("something left out"));
                prop_assert!(skip.ends_with(&left_out), "{}", skip);
                prop_assert!(skip.trim() != "Lewati" && skip.trim() != "Skip");
            }
        }
    }
}
