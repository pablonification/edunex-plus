//! The desktop's data layer (`src/data.rs`): the demo's saved data with no network, and the engine on a
//! folder of its own against the pretend world (`test/differential/serve.ts` on loopback, as the engine's
//! differential tests run it). The pretend-world test is opt in (it starts Node; copy `node_modules` in
//! first, docs/rust/README.md):
//!
//!   EDUNEX_NODE_BIN=/home/pabs/tools/node22/bin \
//!   cargo test -p edunex-desktop --test data -- --ignored --nocapture

#[path = "../../engine/tests/differential/runner.rs"]
#[allow(dead_code, unused_imports)]
mod runner;

use edunex_core::models::SourceId;
use edunex_desktop::data::{DataLayer, Options, Snapshot};
use edunex_desktop::notify::Recorded;
use edunex_engine::http::pretend::PretendWire;
use edunex_engine::http::transport::{
    FailReason, HttpTransport, NetworkError, Request, Response, Transport,
};
use edunex_engine::store::MemoryVault;
use edunex_engine::sync::{RealTimers, Timers};
use runner::{PRETEND_EDUNEX_TOKEN, Server};
use serde_json::json;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What Beranda draws from that Edunex and ITB's public pages fill (SIX reads 2 s a page; it's left out).
const BERANDA: [&str; 5] = [
    "edunex.account",
    "edunex.courses",
    "edunex.tasks",
    "edunex.presence",
    "itb.calendar",
];

fn options(dir: PathBuf, transport: Arc<dyn Transport>, vault: Arc<MemoryVault>) -> Options {
    let clock: Arc<dyn Timers> = Arc::new(RealTimers::new());
    Options {
        demo: false,
        dir: Some(dir),
        transport: Some(Arc::new(PretendWire::new(transport, clock.clone()))),
        vault: Some(vault),
        clock: Some(clock),
        notifier: Arc::new(Recorded::default()),
        version: "0.0.0-test".into(),
    }
}

fn listen() -> (edunex_desktop::data::Deliver, Receiver<Snapshot>) {
    let (send, receive) = channel();
    let send = Mutex::new(send);
    (
        Arc::new(move |snapshot| {
            let _ = send.lock().unwrap().send(snapshot);
        }),
        receive,
    )
}

fn has_all(snapshot: &Snapshot, names: &[&str]) -> bool {
    names.iter().all(|n| snapshot.dataset(n).is_some())
}

/// No answer from anywhere.
struct Unplugged;

impl Transport for Unplugged {
    fn request(&self, _: &Request) -> Result<Response, NetworkError> {
        Err(NetworkError::new(FailReason::Offline, "unplugged"))
    }
}

#[test]
fn the_demo_is_its_saved_data_at_its_moment_with_nothing_read() {
    let (deliver, receive) = listen();
    let mut options = Options::from_env(Arc::new(Recorded::default()));
    options.demo = true;
    let layer = DataLayer::start(options, deliver).expect("the demo");
    let snapshot = layer.snapshot();
    let demo = Snapshot::demo();
    assert!(layer.is_demo());
    assert_eq!(snapshot.now, demo.now, "the demo's clock, stopped");
    assert_eq!(
        snapshot.datasets.keys().collect::<Vec<_>>(),
        demo.datasets.keys().collect::<Vec<_>>()
    );
    for (name, value) in &demo.datasets {
        assert_eq!(snapshot.dataset(name), Some(value.as_ref()), "{name}");
    }
    assert_eq!(snapshot.statuses, demo.statuses);
    assert!(snapshot.derived.is_some());
    // No feeds: nothing more arrives.
    assert!(receive.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
#[ignore = "starts the pretend world in Node"]
fn berandas_datasets_arrive_from_the_pretend_world_and_are_there_first_next_time() {
    let server = Server::start();
    server.control("reset", Some(json!({ "scenario": "first-sync" })));
    let dir = std::env::temp_dir().join(format!("edunex-desktop-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let vault = Arc::new(MemoryVault::default());
    let (deliver, receive) = listen();
    let world: Arc<dyn Transport> = Arc::new(HttpTransport::pretend(&server.base()));
    let layer = DataLayer::start(options(dir.clone(), world, vault.clone()), deliver)
        .expect("the data layer");
    assert!(
        !has_all(&layer.snapshot(), &BERANDA[..4]),
        "nothing saved yet"
    );

    let engine = layer.engine().clone();
    std::thread::spawn(move || {
        engine
            .sign_in(
                SourceId::Edunex,
                &json!({ "token": PRETEND_EDUNEX_TOKEN }),
                None,
            )
            .expect("signed in to the pretend Edunex")
    });
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut last = None;
    while Instant::now() < deadline {
        match receive.recv_timeout(Duration::from_secs(1)) {
            Ok(snapshot) => {
                let done = has_all(&snapshot, &BERANDA);
                last = Some(snapshot);
                if done {
                    break;
                }
            }
            Err(_) => continue,
        }
    }
    let last = last.expect("a snapshot from the engine");
    assert!(
        has_all(&last, &BERANDA),
        "Beranda's datasets arrived: {:?}",
        last.datasets.keys().collect::<Vec<_>>()
    );
    let account = last.dataset("edunex.account").unwrap();
    assert!(account["name"].is_string(), "{account}");
    let edunex = last
        .statuses
        .iter()
        .find(|s| s["source"] == "edunex")
        .expect("Edunex's status");
    assert_eq!(edunex["state"], "live");
    // Times read as whole numbers, as the saved files have them.
    assert!(edunex["updatedAt"].is_i64(), "{edunex}");
    layer.stop();
    drop(layer);

    // Saved data first: the next start has them before it asks anything (and nothing answers).
    let (deliver, _receive) = listen();
    let again = DataLayer::start(options(dir.clone(), Arc::new(Unplugged), vault), deliver)
        .expect("the data layer again");
    let first = again.snapshot();
    for name in BERANDA {
        assert_eq!(first.dataset(name), last.dataset(name), "{name} saved");
    }
    again.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
