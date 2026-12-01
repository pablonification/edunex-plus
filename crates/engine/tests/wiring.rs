//! The engine with its alerts, phone and report wired in ([`Wiring`]), end to end against the pretend world
//! (`test/differential/serve.ts` on loopback, as the differential harness plays it): the first sync is
//! silent, a Task posted afterwards is one notice, and the history ("app.alerts") holds it. Opt in (it
//! starts the pretend world in Node; copy `node_modules` in first, docs/rust/README.md):
//!
//!   EDUNEX_NODE_BIN=/home/pabs/tools/node22/bin \
//!   cargo test -p edunex-engine --test wiring -- --ignored --nocapture

#[path = "differential/runner.rs"]
mod runner;

use edunex_core::models::{AlertHistory, AlertKind, ReportAbout, SourceId};
use edunex_engine::alerts::{AlertNotice, LocalZone, ZoneWall};
use edunex_engine::engine::wiring::{Wiring, WiringDeps};
use edunex_engine::store::{MemoryStorage, MemoryVault, Storage};
use edunex_engine::{Clock, Engine, EngineDeps};
use runner::{Server, World, first_read};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

const WIB: f64 = 7.0 * 3_600_000.0;

fn start(world: &World, notices: Arc<Mutex<Vec<AlertNotice>>>) -> (Engine, Arc<Wiring>) {
    let storage = Arc::new(MemoryStorage::default());
    let deps = EngineDeps::new(
        world.wire(),
        Arc::new(world.clock.clone()),
        storage.clone(),
        Arc::new(MemoryVault::default()),
    );
    let mut wiring = WiringDeps::new(LocalZone::fixed(WIB));
    wiring.notify = Arc::new(move |notice| notices.lock().unwrap().push(notice.clone()));
    let (engine, wiring) = Wiring::engine(deps, wiring);
    let first = storage.read("state.json").ok().flatten().is_none();
    engine.load();
    if first {
        engine
            .update_settings(json!({ "lang": "id" }).as_object().unwrap())
            .unwrap();
    }
    engine.start();
    (engine, wiring)
}

fn history(engine: &Engine) -> AlertHistory {
    serde_json::from_value(
        engine
            .store()
            .get_value("app.alerts")
            .unwrap_or(Value::Null),
    )
    .unwrap_or(AlertHistory {
        items: Vec::new(),
        read_at: 0.0,
    })
}

#[test]
#[ignore = "starts the pretend world in Node"]
fn a_task_posted_after_the_first_sync_is_one_notice_and_in_the_history() {
    let server = Server::start();
    let world = World::reset(&server, "task-posted");
    let notices = Arc::new(Mutex::new(Vec::new()));
    let (engine, wiring) = start(&world, notices.clone());

    first_read(&engine, &world, true, true, &mut Vec::new());
    world.clock.advance(60_000);
    wiring.idle();
    let after_first = notices.lock().unwrap().clone();
    assert!(
        after_first.iter().all(|n| n.kind != AlertKind::NewTask),
        "the first sync is silent about the Tasks already there: {after_first:?}"
    );
    let seen = after_first.len();

    server.control("change", Some(json!({ "now": world.clock.now() })));
    let e = engine.clone();
    world.until(move || e.refresh(Some(SourceId::Edunex)));
    // The group window (20 s) passes, and the burst goes out as one notice.
    world.clock.advance(30_000);
    wiring.idle();

    let new: Vec<AlertNotice> = notices.lock().unwrap()[seen..].to_vec();
    let tasks: Vec<&AlertNotice> = new
        .iter()
        .filter(|n| n.kind == AlertKind::NewTask)
        .collect();
    assert_eq!(tasks.len(), 1, "one notice for the new Task: {new:#?}");
    let notice = tasks[0];
    assert_eq!(notice.count, 1);
    assert_eq!(notice.source, SourceId::Edunex);

    let history = history(&engine);
    let item = history
        .items
        .iter()
        .find(|a| a.id == notice.id)
        .unwrap_or_else(|| panic!("{} in app.alerts: {history:#?}", notice.id));
    assert_eq!(item.kind, AlertKind::NewTask);
    assert_eq!(item.title, notice.title);
    let new_tasks = history
        .items
        .iter()
        .filter(|a| a.kind == AlertKind::NewTask)
        .count();
    assert_eq!(new_tasks, 1, "only the posted Task: {history:#?}");

    // The report is built from what's kept (nothing went wrong here).
    let report = wiring
        .report(&ReportAbout {
            source: None,
            datasets: None,
        })
        .expect("a report");
    assert!(report.problems.is_empty());
    engine.stop();
}

#[test]
#[ignore = "starts the pretend world in Node"]
fn a_page_that_changed_is_kept_for_the_report_and_forgotten_on_sign_out() {
    let server = Server::start();
    let world = World::reset(&server, "vendor-missing-field");
    let (engine, wiring) = start(&world, Arc::default());
    first_read(&engine, &world, true, false, &mut Vec::new());
    wiring.idle();
    let kept = wiring.kept().list(Some(SourceId::Edunex));
    assert!(
        kept.iter().any(|k| k.feed == "edunex.presence"),
        "Presence's page kept: {:?}",
        kept.iter().map(|k| &k.feed).collect::<Vec<_>>()
    );
    engine.sign_out(Some(SourceId::Edunex));
    wiring.idle();
    assert!(wiring.kept().list(Some(SourceId::Edunex)).is_empty());
    engine.stop();
}
