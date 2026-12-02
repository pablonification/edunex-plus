//! The sync bench on the Rust engine (`bench/sync/README.md`, "Plugging in other engines"): the same world
//! (`test/differential/serve.ts`, in its own process), the same spans as `bench/sync/run.ts`, the engine's
//! own CPU only. Release build, one run not counted, then the median of five:
//!
//!   EDUNEX_NODE_BIN=/home/pabs/tools/node22/bin cargo bench -p edunex-engine --bench sync [-- --runs 5]
//!
//! The engine's CPU is the process's (`getrusage(RUSAGE_SELF)`, which counts threads that have ended)
//! less the thread driving the test clock and less the clock's own settling on the engine's threads
//! (`StepClock::settle_cpu_ns`): what's left is the engine's parsing, checking, diffing, hashing, saving to
//! the in-memory disk, its threads and the HTTP client. Only the sources ported so far read, so the TS
//! figure to put it next to is `crates/engine/benches/sync-subset.ts` with the same `--sources`.

#[path = "../tests/differential/runner.rs"]
mod runner;

use edunex_engine::Clock;
use edunex_engine::engine::source_name;
use edunex_engine::sync::scheduler::{MEASURE_RUNS, RUN_CPU_NS};
use edunex_engine::sync::step_clock::thread_cpu_ns;
use runner::{HTTP_CPU_NS, Options, Server, World, first_read, registered, start_engine};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

const MINUTE: i64 = 60_000;
/// Long enough for a start's every feed to have read (SIX's 7 record pages and its timetable, 2 s apart).
const SETTLE_MS: i64 = 90_000;

fn process_cpu_ns() -> u64 {
    // SAFETY: getrusage only writes the struct it's given.
    let usage = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        libc::getrusage(libc::RUSAGE_SELF, &mut usage);
        usage
    };
    let ns = |t: libc::timeval| t.tv_sec as u64 * 1_000_000_000 + t.tv_usec as u64 * 1_000;
    ns(usage.ru_utime) + ns(usage.ru_stime)
}

/// Measures the engine's CPU (ms) over `work`, done on this (the driving) thread.
fn engine_cpu_ms(world: &World, work: impl FnOnce()) -> f64 {
    let (process, driver, settling) = (
        process_cpu_ns(),
        thread_cpu_ns(),
        world.clock.settle_cpu_ns(),
    );
    work();
    let process = process_cpu_ns() - process;
    let driver = thread_cpu_ns() - driver;
    let settling = world.clock.settle_cpu_ns() - settling;
    process.saturating_sub(driver).saturating_sub(settling) as f64 / 1e6
}

struct Run {
    first: f64,
    /// Of the first read: the feeds' runs (parsing, reading, storing, the HTTP client), and of those the HTTP client.
    first_runs: f64,
    first_http: f64,
    warm: f64,
    phone: f64,
    requests: usize,
    warm_requests: usize,
    wall_ms: u128,
}

fn once(server: &Server) -> Run {
    let started = std::time::Instant::now();
    let world = World::reset(server, "first-sync");
    let (storage, vault) = (Arc::default(), Arc::default());
    // Load and setting up are the same for both engines; the read is what's measured.
    let first = start_engine(
        &world,
        &Options::default(),
        Arc::clone(&storage),
        Arc::clone(&vault),
    );
    let (runs_before, http_before) = (RUN_CPU_NS.load(Relaxed), HTTP_CPU_NS.load(Relaxed));
    let first_cpu = engine_cpu_ms(&world, || {
        first_read(&first, &world, true, true, &mut Vec::new())
    });
    let first_runs = (RUN_CPU_NS.load(Relaxed) - runs_before) as f64 / 1e6;
    let first_http = (HTTP_CPU_NS.load(Relaxed) - http_before) as f64 / 1e6;
    let first_log = world.log();
    let requests = first_log.len();
    // SYNC_BENCH_DUMP=<dir>: each run's first-read requests, to put next to the golden's.
    if let Ok(dir) = std::env::var("SYNC_BENCH_DUMP") {
        let at = |r: &serde_json::Value| r["at"].as_i64().unwrap_or(0) - world.t0;
        let lines: Vec<String> = first_log
            .iter()
            .map(|r| format!("{} {} {} {}", at(r), r["method"], r["url"], r["status"]))
            .collect();
        static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let file = format!("{dir}/first-read-{}.txt", RUN.fetch_add(1, Relaxed));
        let _ = std::fs::write(file, lines.join("\n"));
    }
    first.stop();

    world.clock.advance(5 * MINUTE);
    let mut warm = None;
    let warm_cpu = engine_cpu_ms(&world, || {
        warm = Some(start_engine(
            &world,
            &Options::default(),
            Arc::clone(&storage),
            Arc::clone(&vault),
        ));
        world.clock.advance(SETTLE_MS);
    });
    warm.expect("started").stop();
    let warm_requests = world.log().len() - requests;

    world.clock.advance(5 * MINUTE);
    let phone_options = Options {
        start_due_only: true,
        quick_refresh: true,
        ..Options::default()
    };
    let mut phone = None;
    let phone_cpu = engine_cpu_ms(&world, || {
        phone = Some(start_engine(
            &world,
            &phone_options,
            Arc::clone(&storage),
            Arc::clone(&vault),
        ));
        world.clock.advance(SETTLE_MS);
    });
    phone.expect("started").stop();
    let _ = world.clock.now();
    Run {
        first: first_cpu,
        first_runs,
        first_http,
        warm: warm_cpu,
        phone: phone_cpu,
        requests,
        warm_requests,
        wall_ms: started.elapsed().as_millis(),
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    (values[values.len() / 2] * 10.0).round() / 10.0
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let runs = args
        .iter()
        .position(|a| a == "--runs")
        .and_then(|at| args.get(at + 1)?.parse().ok())
        .unwrap_or(5usize);
    MEASURE_RUNS.store(true, Relaxed);
    let server = Server::start();
    // One run first that isn't counted, as TS's (caches warm, the world's recordings read).
    once(&server);
    let results: Vec<Run> = (0..runs).map(|_| once(&server)).collect();
    let pick = |f: fn(&Run) -> f64| median(results.iter().map(f).collect());
    let sources: Vec<&str> = registered().into_iter().map(source_name).collect();
    println!(
        "{}",
        serde_json::json!({
            "engine": "rust",
            "profile": if cfg!(debug_assertions) { "debug" } else { "release" },
            "sources": sources,
            "firstReadCpuMs": pick(|r| r.first),
            "warmStartCpuMs": pick(|r| r.warm),
            "warmStartPhoneCpuMs": pick(|r| r.phone),
            "requests": pick(|r| r.requests as f64),
            "warmRequests": pick(|r| r.warm_requests as f64),
            "wallMsPerRun": pick(|r| r.wall_ms as f64),
            "firstReadFeedRunsCpuMs": pick(|r| r.first_runs),
            "firstReadHttpClientCpuMs": pick(|r| r.first_http),
            "runs": runs,
        })
    );
}
