//! Signing in to Edunex and SIX on one Microsoft sign-in (src/desktop/signin-both.ts), the app's side of it.
//! The sign-in window (the webview helper) signs in to the system the Student asked for and, right after,
//! tries the other one by itself on the same Microsoft session, hidden ("joining"); this decides what to ask
//! of it, hands each session to the engine, and keeps what a quiet try found only once the first is in.
//! A system the Student signed out of on purpose isn't tried. Pure: `shell::mod` carries out its [`Effect`]s.

use super::capture::System;
use super::status::SignInStep;
use super::world::ShellWorld;
use edunex_core::models::{SourceId, SourceState};
use serde_json::{Value, json};

/// What the coordinator asks for.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Open the sign-in window on `first`; `then` the other system, quietly, once Microsoft hands back.
    Open { first: System, then: Option<System> },
    /// The Student asked for the system being tried quietly: show its window when it needs them.
    Adopt(System),
    /// Stop the window: nothing it finds now is kept.
    Stop,
    /// Hand a session to the engine (`Engine::sign_in`).
    SignIn { source: SourceId, raw: Value },
    /// The other system connected by itself on the Student's sign-in (a toast).
    Joined(SourceId),
    /// A sign-in's step past the Student's part (None: back with the Student, or done).
    Step(SourceId, Option<SignInStep>),
    /// The Student's sign-in failed (a toast with the reason).
    Failed(SourceId),
}

/// What the window said (`launcher::SignInNews`).
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Step(System, Option<SignInStep>),
    Session(System, String),
    /// Closed by the Student, or a quiet try gave up.
    GaveUp(System),
    /// The system never gave a session it should have (SIX's cookie never showed).
    Failed(System),
    Closed,
}

pub fn source(system: System) -> SourceId {
    match system {
        System::Edunex => SourceId::Edunex,
        System::Six => SourceId::Six,
    }
}

fn raw(system: System, session: &str) -> Value {
    match system {
        System::Edunex => json!({ "token": session }),
        System::Six => json!({ "cookie": session }),
    }
}

/// Its session ended, or its data is still here, or nobody has used the app yet: not a system the Student
/// signed out of (`worthTrying`).
pub fn worth_trying(world: &ShellWorld, system: System) -> bool {
    let id = source(system);
    let status = world.status(id);
    if !matches!(status.state, SourceState::SignedOut | SourceState::Expired) {
        return false;
    }
    if status.state == SourceState::Expired {
        return true;
    }
    let saved = match system {
        System::Edunex => world.account.is_some(),
        System::Six => world.student.is_some(),
    };
    saved || !world.settings.first_scan_done
}

#[derive(Debug, Default)]
struct Run {
    first: Option<System>,
    /// The quiet one, until the Student asks for it.
    quiet: Option<System>,
    /// What the first's engine sign-in said: None while it's going.
    first_in: Option<bool>,
    /// A quiet try's session, waiting for the first to be in.
    waiting: Option<(System, String)>,
    /// The window is gone (a quiet session may still wait on the engine).
    closed: bool,
}

/// One sign-in window at a time.
#[derive(Debug, Default)]
pub struct Coordinator {
    run: Option<Run>,
}

impl Coordinator {
    /// A sign-in window is open.
    #[cfg_attr(not(test), allow(dead_code))] // The app asks the window itself; the tests ask this.
    pub fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| !r.closed)
    }

    /// The Student pressed "Masuk ke …" / "Hubungkan …" for `system`.
    pub fn start(&mut self, system: System, world: &ShellWorld) -> Vec<Effect> {
        if let Some(run) = self.run.as_mut().filter(|r| !r.closed) {
            // The one the app is trying by itself: it's theirs now.
            if run.quiet == Some(system) {
                run.quiet = None;
                return vec![Effect::Step(source(system), None), Effect::Adopt(system)];
            }
            // Already open: the same window.
            return Vec::new();
        }
        let other = system.other();
        let then = worth_trying(world, other).then_some(other);
        self.run = Some(Run {
            first: Some(system),
            quiet: then,
            ..Run::default()
        });
        vec![Effect::Open {
            first: system,
            then,
        }]
    }

    /// The Student signed out meanwhile: the app's own tries stop, and nothing they find is kept.
    pub fn stop(&mut self) -> Vec<Effect> {
        match self.run.take() {
            Some(run) => {
                let mut out = if run.closed {
                    Vec::new()
                } else {
                    vec![Effect::Stop]
                };
                for system in [run.first, run.quiet].into_iter().flatten() {
                    out.push(Effect::Step(source(system), None));
                }
                out
            }
            None => Vec::new(),
        }
    }

    /// What the window said.
    pub fn news(&mut self, news: News) -> Vec<Effect> {
        let Some(run) = self.run.as_mut().filter(|r| !r.closed) else {
            // A late word from a window already stopped: ignored.
            return Vec::new();
        };
        match news {
            News::Step(system, step) => {
                // A quiet try says only that it's joining.
                if run.quiet == Some(system) && step.is_some() && step != Some(SignInStep::Joining)
                {
                    return Vec::new();
                }
                vec![Effect::Step(source(system), step)]
            }
            News::Session(system, session) => {
                if run.first == Some(system) {
                    vec![
                        Effect::Step(source(system), None),
                        Effect::SignIn {
                            source: source(system),
                            raw: raw(system, &session),
                        },
                    ]
                } else if run.quiet == Some(system) {
                    match run.first_in {
                        Some(true) => {
                            run.quiet = None;
                            vec![
                                Effect::Step(source(system), None),
                                Effect::SignIn {
                                    source: source(system),
                                    raw: raw(system, &session),
                                },
                                Effect::Joined(source(system)),
                            ]
                        }
                        // The one it rode on didn't end up in: nothing found is kept.
                        Some(false) => vec![Effect::Step(source(system), None)],
                        None => {
                            run.waiting = Some((system, session));
                            Vec::new()
                        }
                    }
                } else {
                    // The Student took the quiet one over: it's theirs to keep.
                    vec![
                        Effect::Step(source(system), None),
                        Effect::SignIn {
                            source: source(system),
                            raw: raw(system, &session),
                        },
                    ]
                }
            }
            News::GaveUp(system) => {
                if run.quiet == Some(system) {
                    run.quiet = None;
                }
                vec![Effect::Step(source(system), None)]
            }
            News::Failed(system) => {
                let quiet = run.quiet == Some(system);
                let mut out = vec![Effect::Step(source(system), None)];
                if !quiet {
                    out.push(Effect::Failed(source(system)));
                }
                out
            }
            News::Closed => {
                let mut out = Vec::new();
                for system in [run.first, run.quiet].into_iter().flatten() {
                    if run.waiting.as_ref().is_some_and(|(w, _)| *w == system) {
                        continue;
                    }
                    out.push(Effect::Step(source(system), None));
                }
                // A quiet session still waiting on the first stays until the engine answers.
                if run.waiting.is_some() && run.first_in.is_none() {
                    run.closed = true;
                } else {
                    self.run = None;
                }
                out
            }
        }
    }

    /// The engine has taken `system`'s session (`accepted`: it answered whose session this is and it held).
    pub fn signed_in(&mut self, id: SourceId, accepted: bool) -> Vec<Effect> {
        let Some(run) = &mut self.run else {
            return Vec::new();
        };
        if run.first.map(source) != Some(id) {
            return Vec::new();
        }
        run.first_in = Some(accepted);
        let mut out = Vec::new();
        if let Some((system, session)) = run.waiting.take() {
            if accepted {
                out.push(Effect::SignIn {
                    source: source(system),
                    raw: raw(system, &session),
                });
                out.push(Effect::Joined(source(system)));
            }
            out.push(Effect::Step(source(system), None));
            run.quiet = None;
        }
        if run.closed {
            self.run = None;
        }
        if !accepted {
            out.push(Effect::Failed(id));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn nobody() -> ShellWorld {
        let mut world = ShellWorld::demo()
            .with_state(SourceId::Edunex, SourceState::SignedOut)
            .with_state(SourceId::Six, SourceState::SignedOut);
        world.account = None;
        world.student = None;
        world.settings.first_scan_done = false;
        world
    }

    fn sign_ins(effects: &[Effect]) -> Vec<SourceId> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::SignIn { source, .. } => Some(*source),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn first_run_one_press_signs_in_to_both() {
        let mut c = Coordinator::default();
        let world = nobody();
        assert_eq!(
            c.start(System::Edunex, &world),
            [Effect::Open {
                first: System::Edunex,
                then: Some(System::Six)
            }]
        );
        assert_eq!(
            c.news(News::Step(System::Edunex, Some(SignInStep::Finishing))),
            [Effect::Step(SourceId::Edunex, Some(SignInStep::Finishing))]
        );
        let first = c.news(News::Session(System::Edunex, "a.b.c".into()));
        assert_eq!(sign_ins(&first), [SourceId::Edunex]);
        assert!(first.contains(&Effect::SignIn {
            source: SourceId::Edunex,
            raw: json!({ "token": "a.b.c" })
        }));
        assert_eq!(
            c.news(News::Step(System::Six, Some(SignInStep::Joining))),
            [Effect::Step(SourceId::Six, Some(SignInStep::Joining))]
        );
        // SIX's session arrives before Edunex is in: it waits.
        assert!(
            c.news(News::Session(System::Six, "khongguan=x".into()))
                .is_empty()
        );
        let after = c.signed_in(SourceId::Edunex, true);
        assert_eq!(sign_ins(&after), [SourceId::Six]);
        assert!(after.contains(&Effect::Joined(SourceId::Six)));
    }

    #[test]
    fn a_system_signed_out_of_on_purpose_isnt_tried() {
        let world = ShellWorld::demo().with_state(SourceId::Six, SourceState::SignedOut);
        let mut world = world;
        world.student = None;
        let mut c = Coordinator::default();
        assert_eq!(
            c.start(System::Six, &world),
            [Effect::Open {
                first: System::Six,
                then: None
            }]
        );
        let mut c = Coordinator::default();
        let world = world.with_state(SourceId::Edunex, SourceState::Live);
        assert_eq!(
            c.start(System::Edunex, &world),
            [Effect::Open {
                first: System::Edunex,
                then: None
            }]
        );
    }

    #[test]
    fn pressing_the_one_being_tried_quietly_adopts_it() {
        let mut c = Coordinator::default();
        c.start(System::Edunex, &nobody());
        assert_eq!(
            c.start(System::Six, &nobody()),
            [
                Effect::Step(SourceId::Six, None),
                Effect::Adopt(System::Six)
            ]
        );
        // Theirs now: kept even before Edunex is in.
        assert_eq!(
            sign_ins(&c.news(News::Session(System::Six, "khongguan=y".into()))),
            [SourceId::Six]
        );
    }

    #[test]
    fn a_failed_first_keeps_nothing_the_quiet_try_found() {
        let mut c = Coordinator::default();
        c.start(System::Edunex, &nobody());
        c.news(News::Session(System::Edunex, "a.b.c".into()));
        c.news(News::Session(System::Six, "khongguan=x".into()));
        let after = c.signed_in(SourceId::Edunex, false);
        assert!(sign_ins(&after).is_empty());
        assert!(after.contains(&Effect::Failed(SourceId::Edunex)));
    }

    #[derive(Clone, Debug)]
    enum Event {
        Start(bool),
        Stop,
        Session(bool),
        GaveUp(bool),
        Closed,
        Accepted(bool),
    }

    fn system(edunex: bool) -> System {
        if edunex { System::Edunex } else { System::Six }
    }

    fn event() -> impl Strategy<Value = Event> {
        prop_oneof![
            any::<bool>().prop_map(Event::Start),
            Just(Event::Stop),
            any::<bool>().prop_map(Event::Session),
            any::<bool>().prop_map(Event::GaveUp),
            Just(Event::Closed),
            any::<bool>().prop_map(Event::Accepted),
        ]
    }

    // fix(welcome): one press connects Edunex and SIX (#240): from a first run, pressing either system opens one
    // window that signs in to it and then the other, and both sessions reach the engine once the first is in.
    // proof: mutation: Coordinator::start never asks for the other system (fails: edunex_first = false).
    proptest! {
        #[test]
        fn fix_da3a3b26cb_one_press_connects_both(edunex_first in any::<bool>(), six_early in any::<bool>()) {
            let first = system(edunex_first);
            let mut c = Coordinator::default();
            let opened = c.start(first, &nobody());
            prop_assert_eq!(opened, vec![Effect::Open { first, then: Some(first.other()) }]);
            let mut signed = sign_ins(&c.news(News::Session(first, "a.b.c".into())));
            if six_early {
                signed.extend(sign_ins(&c.news(News::Session(first.other(), "x".into()))));
                signed.extend(sign_ins(&c.signed_in(source(first), true)));
            } else {
                signed.extend(sign_ins(&c.signed_in(source(first), true)));
                signed.extend(sign_ins(&c.news(News::Session(first.other(), "x".into()))));
            }
            prop_assert_eq!(signed, vec![source(first), source(first.other())]);
        }
    }

    // fix: capture loop died / fix(auth): own capture polling / cancel capture reads on shutdown: never two
    // windows at once, a second start while one is open opens nothing, after a stop a start opens again, and
    // nothing a stopped window says afterwards reaches the engine.
    // proof: mutation: Coordinator::stop keeps its run, so a stopped window's late session still reaches the engine.
    proptest! {
        #[test]
        fn fix_a83a9a0898_4b0e0d9251_d6e46c6da6_one_window_and_nothing_after_stop(events in proptest::collection::vec(event(), 1..40)) {
            let mut c = Coordinator::default();
            let world = nobody();
            let mut open = false;
            for e in events {
                let out = match e {
                    Event::Start(edunex) => {
                        let out = c.start(system(edunex), &world);
                        let opens = out.iter().filter(|e| matches!(e, Effect::Open { .. })).count();
                        prop_assert_eq!(opens, usize::from(!open), "one window at a time");
                        open = true;
                        out
                    }
                    Event::Stop => {
                        let out = c.stop();
                        prop_assert_eq!(out.first() == Some(&Effect::Stop), open);
                        open = false;
                        out
                    }
                    Event::Session(edunex) => c.news(News::Session(system(edunex), "s".into())),
                    Event::GaveUp(edunex) => c.news(News::GaveUp(system(edunex))),
                    Event::Closed => {
                        let out = c.news(News::Closed);
                        open = c.running() && open;
                        out
                    }
                    Event::Accepted(ok) => c.signed_in(SourceId::Edunex, ok),
                };
                if !c.running() {
                    open = false;
                }
                if matches!(e, Event::Stop) {
                    prop_assert!(sign_ins(&out).is_empty());
                    // Anything said now is ignored.
                    prop_assert!(c.news(News::Session(System::Edunex, "late".into())).is_empty());
                    prop_assert!(c.signed_in(SourceId::Edunex, true).is_empty());
                }
            }
        }
    }
}
