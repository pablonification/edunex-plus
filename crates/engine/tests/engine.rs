//! The engine (`src/engine.rs`, ported from `engine.ts`) with sources that read a world in memory, on the
//! step clock: saved data first, per-source status, sign-in and sign-out, refreshes, settings, and the
//! update check against a pretend GitHub. The behaviours of `test/engine/{edunex-session, six-session,
//! reachability, settings, start-due-only, updates}.test.ts` that are the engine's, not a source's.

use edunex_core::models::{SourceAsks, SourceId};
use edunex_engine::engine::{EngineDeps, SOURCE_IDS};
use edunex_engine::http::transport::{FailReason, NetworkError, Request, Response, Transport};
use edunex_engine::sources::source::{Feed, Source, SourceContext};
use edunex_engine::store::{MemoryStorage, MemoryVault, Storage, Vault};
use edunex_engine::sync::StepClock;
use edunex_engine::sync::scheduler::Priority;
use edunex_engine::{Engine, EngineError, ErrorKind, Event};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

const T0: i64 = 1_790_000_000_000;

/// What each feed answers now: a value for its dataset, or an error. Counts every run.
#[derive(Default)]
struct World {
    answers: Mutex<HashMap<String, Result<Value, EngineError>>>,
    runs: Mutex<Vec<(String, i64)>>,
    /// A feed that waits this long on the clock before it answers.
    slow: Mutex<HashMap<String, i64>>,
}

impl World {
    fn answer(&self, feed: &str, outcome: Result<Value, EngineError>) {
        self.answers.lock().unwrap().insert(feed.into(), outcome);
    }
    fn runs_of(&self, feed: &str) -> Vec<i64> {
        self.runs
            .lock()
            .unwrap()
            .iter()
            .filter(|(n, _)| n == feed)
            .map(|(_, at)| *at)
            .collect()
    }
}

struct FakeFeed {
    name: &'static str,
    dataset: &'static str,
    every: i64,
    priority: Priority,
    background: bool,
    shows: Option<&'static [&'static str]>,
    refresh_after: Option<i64>,
}

fn fake_feed(name: &'static str, dataset: &'static str, every: i64) -> FakeFeed {
    FakeFeed {
        name,
        dataset,
        every,
        priority: Priority::Soon,
        background: false,
        shows: None,
        refresh_after: None,
    }
}

struct FakeSource {
    id: SourceId,
    needs_session: bool,
    liveness: Option<&'static str>,
    feeds: Vec<FakeFeed>,
    world: Arc<World>,
}

impl Source for FakeSource {
    fn id(&self) -> SourceId {
        self.id
    }
    fn needs_session(&self) -> bool {
        self.needs_session
    }
    fn session_ok(&self, session: &Value) -> bool {
        session
            .get("token")
            .and_then(Value::as_str)
            .is_some_and(|t| !t.is_empty())
    }
    fn liveness(&self) -> Option<&'static str> {
        self.liveness
    }
    fn start(
        &self,
        context: Arc<dyn SourceContext>,
        _session: &Value,
        _resumed: bool,
    ) -> Result<(), EngineError> {
        for spec in &self.feeds {
            let (world, context2, name, dataset) =
                (self.world.clone(), context.clone(), spec.name, spec.dataset);
            let mut feed = Feed::new(name, spec.every, 0, move |_current, read| {
                let context = context2.for_read(read);
                let clock = context.clock();
                world.runs.lock().unwrap().push((name.into(), clock.now()));
                let slow = world.slow.lock().unwrap().get(name).copied();
                if let Some(ms) = slow {
                    clock.sleep(ms);
                }
                // Every read asks the network first: an answer proves the source can be reached.
                context
                    .transport()
                    .request(&Request::get(format!("https://{name}/")))
                    .map_err(|e| EngineError::unreachable(e.message))?;
                let outcome = world
                    .answers
                    .lock()
                    .unwrap()
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| Err(EngineError::new(ErrorKind::Failed, "no answer set")));
                context.set_value(dataset, outcome?, &[]).map(|_| ())
            });
            feed.priority = spec.priority;
            feed.background = spec.background;
            feed.shows = spec.shows;
            feed.refresh_after = spec.refresh_after;
            context.feed(feed);
        }
        Ok(())
    }
    fn action(
        &self,
        name: &str,
        _context: Arc<dyn SourceContext>,
        _session: &Value,
        input: &Value,
    ) -> Option<Result<Value, EngineError>> {
        (name == "echo").then(|| Ok(input.clone()))
    }
}

/// A pretend GitHub (answers the releases API with what it's given, and counts the asks), and the
/// sources' world: no answer at all for a feed whose outcome is "unreachable", an empty 200 otherwise.
#[derive(Default)]
struct GitHub {
    answer: Mutex<Option<(u16, String)>>,
    asks: Mutex<Vec<String>>,
    world: Mutex<Option<Arc<World>>>,
}

impl Transport for GitHub {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        if let Some(feed) = request
            .url
            .strip_prefix("https://")
            .and_then(|r| r.strip_suffix('/'))
            && let Some(world) = self.world.lock().unwrap().clone()
        {
            let unreachable =
                matches!(world.answers.lock().unwrap().get(feed), Some(Err(e)) if e.unreachable);
            if unreachable {
                return Err(NetworkError::new(FailReason::Offline, "no answer"));
            }
            return Ok(Response {
                status: 200,
                headers: BTreeMap::new(),
                body: String::new(),
                url: request.url.clone(),
            });
        }
        self.asks.lock().unwrap().push(request.url.clone());
        match self.answer.lock().unwrap().clone() {
            Some((status, body)) => Ok(Response {
                status,
                headers: BTreeMap::new(),
                body,
                url: request.url.clone(),
            }),
            None => Err(NetworkError::new(FailReason::Offline, "offline")),
        }
    }
}

struct Rig {
    clock: StepClock,
    world: Arc<World>,
    storage: Arc<MemoryStorage>,
    vault: Arc<MemoryVault>,
    github: Arc<GitHub>,
    events: Arc<Mutex<Vec<Event>>>,
}

impl Rig {
    fn new() -> Self {
        let world = Arc::new(World::default());
        world.answer("edunex.me", Ok(json!({ "name": "Ada", "nim": "18223901" })));
        world.answer("edunex.announcements", Ok(json!([])));
        world.answer("itb.calendar", Ok(json!({ "checkedAt": 0, "events": [] })));
        let github = Arc::new(GitHub::default());
        *github.world.lock().unwrap() = Some(world.clone());
        Self {
            clock: StepClock::new(T0),
            world,
            storage: Arc::default(),
            vault: Arc::default(),
            github,
            events: Arc::default(),
        }
    }

    fn sources(&self) -> Vec<Arc<dyn Source>> {
        let mut announcements =
            fake_feed("edunex.announcements", "edunex.announcements", 30 * 60_000);
        announcements.refresh_after = Some(60 * 60_000);
        let mut me = fake_feed("edunex.me", "edunex.account", 5 * 60_000);
        me.priority = Priority::Now;
        let mut calendar = fake_feed("itb.calendar", "itb.calendar", 24 * 3_600_000);
        calendar.background = true;
        vec![
            Arc::new(FakeSource {
                id: SourceId::Edunex,
                needs_session: true,
                liveness: Some("edunex.me"),
                feeds: vec![me, announcements],
                world: self.world.clone(),
            }),
            Arc::new(FakeSource {
                id: SourceId::Itb,
                needs_session: false,
                liveness: None,
                feeds: vec![calendar],
                world: self.world.clone(),
            }),
        ]
    }

    fn engine_with(&self, tweak: impl FnOnce(&mut EngineDeps)) -> Engine {
        let mut deps = EngineDeps::new(
            self.github.clone(),
            Arc::new(self.clock.clone()),
            self.storage.clone(),
            self.vault.clone(),
        );
        deps.sources = self.sources();
        let events = self.events.clone();
        deps.emit = Box::new(move |event| events.lock().unwrap().push(event.clone()));
        tweak(&mut deps);
        let engine = Engine::new(deps);
        let first = self.storage.read("state.json").unwrap().is_none();
        engine.load();
        if first {
            let patch = json!({ "lang": "id" });
            engine.update_settings(patch.as_object().unwrap()).unwrap();
        }
        engine.start();
        engine
    }

    fn engine(&self) -> Engine {
        self.engine_with(|_| {})
    }

    /// Runs `work` on a thread of its own while the clock moves a second at a time, as the TS runner does.
    fn until<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static) -> T {
        let handle = std::thread::spawn(work);
        for _ in 0..600 {
            self.clock.advance(1_000);
            if handle.is_finished() {
                return handle.join().unwrap();
            }
        }
        panic!("still waiting after ten minutes");
    }

    fn sign_in(&self, engine: &Engine) -> Result<(), EngineError> {
        let engine = engine.clone();
        self.until(move || engine.sign_in(SourceId::Edunex, &json!({ "token": "t" }), None))
    }
}

fn status_json(engine: &Engine, source: SourceId) -> Value {
    let status = engine
        .statuses()
        .into_iter()
        .find(|s| s.source == source)
        .unwrap();
    serde_json::to_value(status).unwrap()
}

fn dataset(engine: &Engine, name: &str) -> Option<Value> {
    engine.store().get_value(name)
}

#[test]
fn a_first_start_is_signed_out_with_itb_connecting_and_publishes_ts_json() {
    let rig = Rig::new();
    let engine = rig.engine();
    let snapshot = engine.snapshot();
    let statuses: Vec<Value> = snapshot
        .statuses
        .iter()
        .map(|s| serde_json::to_value(s).unwrap())
        .collect();
    assert_eq!(
        statuses,
        [
            json!({ "source": "edunex", "state": "signed-out", "updatedAt": null, "detail": null }),
            json!({ "source": "six", "state": "signed-out", "updatedAt": null, "detail": null }),
            json!({ "source": "itb", "state": "connecting", "updatedAt": null, "detail": null }),
        ]
    );
    assert_eq!(snapshot.settings.lang, edunex_core::models::Lang::Id);
    rig.clock.advance(1_000);
    assert_eq!(status_json(&engine, SourceId::Itb)["state"], "live");
    assert_eq!(
        status_json(&engine, SourceId::Itb)["updatedAt"].as_f64(),
        Some(T0 as f64)
    );
    let text = edunex_core::json::to_string(&engine.snapshot()).unwrap();
    assert!(text.starts_with(r#"{"version":"2.0.0-test","datasets":[{"name":"itb.calendar","value":{"checkedAt":0,"events":[]},"fetchedAt":"#));
    assert_eq!(SOURCE_IDS.len(), 3);
    engine.stop();
}

#[test]
fn signing_in_keeps_the_session_in_the_vault_only_and_reads_every_feed() {
    let rig = Rig::new();
    let engine = rig.engine();
    let accepted = Arc::new(Mutex::new(false));
    let said = accepted.clone();
    let e = engine.clone();
    rig.until(move || {
        e.sign_in(
            SourceId::Edunex,
            &json!({ "token": "t" }),
            Some(&|| *said.lock().unwrap() = true),
        )
    })
    .unwrap();
    assert!(*accepted.lock().unwrap());
    assert_eq!(
        dataset(&engine, "edunex.account"),
        Some(json!({ "name": "Ada", "nim": "18223901" }))
    );
    assert_eq!(dataset(&engine, "edunex.announcements"), Some(json!([])));
    assert_eq!(status_json(&engine, SourceId::Edunex)["state"], "live");
    let saved: Value =
        serde_json::from_str(&rig.vault.get("edunex.session").unwrap().unwrap()).unwrap();
    assert_eq!(saved, json!({ "token": "t", "savedAt": T0 }));
    for (key, text) in rig.storage.files.lock().unwrap().iter() {
        assert!(!text.contains("\"token\""), "{key} holds the session");
    }
    assert!(matches!(
        engine.sign_in(SourceId::Edunex, &json!({ "nope": 1 }), None),
        Err(EngineError {
            kind: ErrorKind::Rejected,
            ..
        })
    ));
    assert!(matches!(
        engine.sign_in(SourceId::Itb, &json!({ "token": "t" }), None),
        Err(EngineError {
            kind: ErrorKind::Rejected,
            ..
        })
    ));
    engine.stop();
}

#[test]
fn restarting_shows_saved_data_at_once_then_says_offline() {
    let rig = Rig::new();
    let engine = rig.engine();
    rig.sign_in(&engine).unwrap();
    engine.stop();
    rig.clock.advance(60_000);
    rig.world.answer(
        "edunex.me",
        Err(EngineError::unreachable("Edunex is unreachable")),
    );
    let again = rig.engine();
    // Saved data first: before the clock moves, nothing has been asked and everything shows.
    assert_eq!(
        dataset(&again, "edunex.account"),
        Some(json!({ "name": "Ada", "nim": "18223901" }))
    );
    assert_eq!(status_json(&again, SourceId::Edunex)["state"], "connecting");
    assert_eq!(rig.world.runs_of("edunex.me").len(), 1);
    rig.clock.advance(1_000);
    let status = status_json(&again, SourceId::Edunex);
    assert_eq!(status["state"], "offline");
    assert_eq!(status["detail"], "no answer");
    assert_eq!(
        dataset(&again, "edunex.account"),
        Some(json!({ "name": "Ada", "nim": "18223901" }))
    );
    again.stop();
}

#[test]
fn back_online_one_answer_is_enough() {
    let rig = Rig::new();
    let engine = rig.engine();
    rig.sign_in(&engine).unwrap();
    for feed in ["edunex.me", "edunex.announcements"] {
        rig.world
            .answer(feed, Err(EngineError::unreachable("no answer")));
    }
    let e = engine.clone();
    rig.until(move || e.refresh(Some(SourceId::Edunex)));
    assert_eq!(status_json(&engine, SourceId::Edunex)["state"], "offline");
    // The liveness check answers; the announcements take their time: connected again before they're in.
    rig.world
        .answer("edunex.me", Ok(json!({ "name": "Ada", "nim": "18223901" })));
    rig.world
        .slow
        .lock()
        .unwrap()
        .insert("edunex.announcements".into(), 10 * 60_000);
    let e = engine.clone();
    let refresh = std::thread::spawn(move || e.refresh(Some(SourceId::Edunex)));
    rig.clock.advance(1_000);
    assert_eq!(status_json(&engine, SourceId::Edunex)["state"], "live");
    rig.clock.advance(10 * 60_000);
    refresh.join().unwrap();
    engine.stop();
}

#[test]
fn an_ended_session_expires_that_source_only_and_keeps_its_data() {
    let rig = Rig::new();
    let engine = rig.engine();
    rig.sign_in(&engine).unwrap();
    rig.world.answer(
        "edunex.announcements",
        Err(EngineError::new(ErrorKind::Unauthorized, "401")),
    );
    let e = engine.clone();
    rig.until(move || e.refresh(None));
    // A refusal on another feed only asks the liveness check, which still answers.
    assert_eq!(status_json(&engine, SourceId::Edunex)["state"], "live");
    rig.world.answer(
        "edunex.me",
        Err(EngineError::new(ErrorKind::Unauthorized, "401")),
    );
    let e = engine.clone();
    rig.until(move || e.refresh(None));
    assert_eq!(status_json(&engine, SourceId::Edunex)["state"], "expired");
    assert_eq!(rig.vault.get("edunex.session").unwrap(), None);
    assert!(dataset(&engine, "edunex.account").is_some());
    assert_eq!(status_json(&engine, SourceId::Itb)["state"], "live");
    engine.stop();
}

#[test]
fn a_vendor_change_says_changed_and_a_page_that_shows_it_says_so_on_its_screens() {
    let rig = Rig::new();
    let engine = rig.engine();
    rig.sign_in(&engine).unwrap();
    rig.world.answer(
        "edunex.announcements",
        Err(EngineError::new(
            ErrorKind::VendorChanged,
            "Edunex announcements: id is a string",
        )),
    );
    let e = engine.clone();
    rig.until(move || e.refresh(None));
    let status = status_json(&engine, SourceId::Edunex);
    assert_eq!(status["state"], "changed");
    assert_eq!(status["detail"], "Edunex announcements: id is a string");
    rig.world.answer(
        "edunex.me",
        Err(EngineError::action_needed(
            SourceAsks::Datainduk,
            "update your data first",
        )),
    );
    let e = engine.clone();
    rig.until(move || e.refresh(None));
    let status = status_json(&engine, SourceId::Edunex);
    assert_eq!(status["state"], "action-needed");
    assert_eq!(status["asks"], "datainduk");
    engine.stop();
}

#[test]
fn signing_out_of_everything_wipes_every_dataset_session_and_first_run_choice() {
    let rig = Rig::new();
    let engine = rig.engine();
    rig.sign_in(&engine).unwrap();
    engine
        .set_local("local.owner", json!({ "nim": "18223901" }))
        .unwrap();
    let patch = json!({ "firstScanDone": true, "guideDone": true, "attendanceTargets": { "PL3002": 75 }, "theme": "dark" });
    engine.update_settings(patch.as_object().unwrap()).unwrap();
    engine.sign_out(None);
    let names: Vec<String> = engine
        .snapshot()
        .datasets
        .iter()
        .map(|d| d.name.clone())
        .collect();
    assert_eq!(names, ["itb.calendar"]);
    assert_eq!(rig.vault.get("edunex.session").unwrap(), None);
    assert!(
        rig.storage
            .read("datasets/edunex.account.json")
            .unwrap()
            .is_none()
    );
    assert_eq!(
        status_json(&engine, SourceId::Edunex),
        json!({ "source": "edunex", "state": "signed-out", "updatedAt": null, "detail": null })
    );
    let settings = serde_json::to_value(engine.settings()).unwrap();
    assert_eq!(settings["firstScanDone"], false);
    assert_eq!(settings["guideDone"], false);
    assert_eq!(settings["attendanceTargets"], json!({}));
    assert_eq!(settings["theme"], "dark", "the Student's own look stays");
    // Nothing reads Edunex any more.
    let runs = rig.world.runs_of("edunex.me").len();
    rig.clock.advance(60 * 60_000);
    assert_eq!(rig.world.runs_of("edunex.me").len(), runs);
    engine.stop();
}

#[test]
fn signing_out_while_a_read_is_still_running_never_brings_the_data_back() {
    let rig = Rig::new();
    let engine = rig.engine();
    rig.sign_in(&engine).unwrap();
    rig.world
        .slow
        .lock()
        .unwrap()
        .insert("edunex.announcements".into(), 10_000);
    rig.world.answer(
        "edunex.announcements",
        Ok(json!([{ "id": 1, "courseId": 2, "text": "x", "author": null, "postedAt": null }])),
    );
    let e = engine.clone();
    let refresh = std::thread::spawn(move || e.refresh(None));
    rig.clock.advance(2_000);
    engine.sign_out(Some(SourceId::Edunex));
    rig.clock.advance(20_000);
    refresh.join().unwrap();
    assert_eq!(dataset(&engine, "edunex.announcements"), None);
    assert_eq!(
        status_json(&engine, SourceId::Edunex)["state"],
        "signed-out"
    );
    engine.stop();
}

#[test]
fn a_damaged_saved_session_counts_as_signed_out() {
    let rig = Rig::new();
    rig.vault.set("edunex.session", "{not json").unwrap();
    let engine = rig.engine();
    assert_eq!(
        status_json(&engine, SourceId::Edunex)["state"],
        "signed-out"
    );
    engine.stop();
}

#[test]
fn settings_are_remembered_across_restarts_and_a_bad_one_is_refused() {
    let rig = Rig::new();
    let engine = rig.engine();
    let patch = json!({ "theme": "dark", "attendanceTarget": 75 });
    engine.update_settings(patch.as_object().unwrap()).unwrap();
    let patch = json!({ "attendanceTarget": 101 });
    assert!(engine.update_settings(patch.as_object().unwrap()).is_err());
    engine.stop();
    let again = rig.engine();
    let settings = serde_json::to_value(again.settings()).unwrap();
    assert_eq!(
        (
            settings["theme"].clone(),
            settings["attendanceTarget"].clone(),
            settings["lang"].clone()
        ),
        (json!("dark"), json!(75), json!("id"))
    );
    assert!(
        rig.events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, Event::Settings { .. }))
    );
    again.stop();
}

#[test]
fn a_refresh_skips_background_feeds_and_on_the_phone_what_read_well_lately() {
    let rig = Rig::new();
    let engine = rig.engine_with(|deps| deps.quick_refresh = true);
    rig.sign_in(&engine).unwrap();
    let (calendar, announcements) = (
        rig.world.runs_of("itb.calendar").len(),
        rig.world.runs_of("edunex.announcements").len(),
    );
    let e = engine.clone();
    rig.until(move || e.refresh(None));
    assert_eq!(rig.world.runs_of("itb.calendar").len(), calendar);
    assert_eq!(
        rig.world.runs_of("edunex.announcements").len(),
        announcements
    );
    assert_eq!(rig.world.runs_of("edunex.me").len(), 2);
    engine.stop();
}

#[test]
fn a_phones_start_reads_the_sign_in_check_and_only_what_is_due() {
    let rig = Rig::new();
    let engine = rig.engine_with(|deps| deps.start_due_only = true);
    rig.sign_in(&engine).unwrap();
    engine.stop();
    rig.clock.advance(5 * 60_000);
    let before = rig.world.runs.lock().unwrap().len();
    let again = rig.engine_with(|deps| deps.start_due_only = true);
    rig.clock.advance(1_000);
    let ran: Vec<String> = rig.world.runs.lock().unwrap()[before..]
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    assert_eq!(ran, ["edunex.me"]);
    again.stop();
    // A day later, everything is due.
    rig.clock.advance(24 * 3_600_000);
    let before = rig.world.runs.lock().unwrap().len();
    let third = rig.engine_with(|deps| deps.start_due_only = true);
    rig.clock.advance(1_000);
    let mut ran: Vec<String> = rig.world.runs.lock().unwrap()[before..]
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    ran.sort();
    assert_eq!(ran, ["edunex.announcements", "edunex.me", "itb.calendar"]);
    third.stop();
}

#[test]
fn actions_go_to_their_source_with_its_session() {
    let rig = Rig::new();
    let engine = rig.engine();
    assert!(matches!(
        engine.act(SourceId::Edunex, "echo", &json!(1)),
        Err(EngineError {
            kind: ErrorKind::Unauthorized,
            ..
        })
    ));
    rig.sign_in(&engine).unwrap();
    assert_eq!(
        engine
            .act(SourceId::Edunex, "echo", &json!({ "a": 1 }))
            .unwrap(),
        json!({ "a": 1 })
    );
    assert!(matches!(
        engine.act(SourceId::Edunex, "nope", &json!(1)),
        Err(EngineError {
            kind: ErrorKind::Rejected,
            ..
        })
    ));
    let lines: Vec<String> = engine
        .log()
        .entries()
        .iter()
        .map(|e| format!("{} {}", e.area, e.message))
        .collect();
    assert!(lines.contains(&"edunex.echo ok".to_string()), "{lines:?}");
    engine.stop();
}

#[test]
fn the_update_check_tells_about_a_newer_release_a_minute_after_start_asking_as_the_app() {
    let rig = Rig::new();
    *rig.github.answer.lock().unwrap() = Some((
        200,
        json!({ "tag_name": "v2.1.0", "draft": false, "prerelease": false, "assets": [] })
            .to_string(),
    ));
    let full = |deps: &mut EngineDeps| {
        deps.check_for_updates = true;
        deps.version = "2.0.0".into();
    };
    let engine = rig.engine_with(full);
    rig.clock.advance(59_000);
    assert!(rig.github.asks.lock().unwrap().is_empty());
    rig.clock.advance(1_000);
    assert_eq!(
        *rig.github.asks.lock().unwrap(),
        ["https://api.github.com/repos/pablonification/edunex-plus/releases/latest"]
    );
    assert_eq!(
        dataset(&engine, "app.update"),
        Some(
            json!({ "version": "2.1.0", "url": "https://github.com/pablonification/edunex-plus/releases/tag/v2.1.0" })
        )
    );
    // Once a day, also across restarts.
    engine.stop();
    rig.clock.advance(60 * 60_000);
    let again = rig.engine_with(full);
    rig.clock.advance(2 * 60 * 60_000);
    assert_eq!(rig.github.asks.lock().unwrap().len(), 1);
    *rig.github.answer.lock().unwrap() = Some((404, String::new()));
    assert_eq!(
        again.check_for_updates(),
        edunex_core::models::UpdateCheckResult::Latest
    );
    assert_eq!(dataset(&again, "app.update"), None);
    *rig.github.answer.lock().unwrap() = None;
    assert_eq!(
        again.check_for_updates(),
        edunex_core::models::UpdateCheckResult::Unknown
    );
    again.stop();
    let off = rig.engine();
    assert_eq!(
        off.check_for_updates(),
        edunex_core::models::UpdateCheckResult::Off
    );
    off.stop();
}
