//! The Rust engine through every scenario of the differential harness (`test/differential/scenarios.ts`),
//! played exactly as the TS runner plays it, compared with the TS engine's goldens. Opt in (it starts the
//! pretend world in Node; copy `node_modules` in first, docs/rust/README.md):
//!
//!   EDUNEX_NODE_BIN=/home/pabs/tools/node22/bin \
//!   cargo test -p edunex-engine --test differential -- --ignored --nocapture --test-threads=1
//!
//! `DIFFERENTIAL_ONLY=first-sync,six-bills` plays only those. With every source ported, a scenario is
//! compared whole by `test/differential/compare.ts` (datasets, statuses, settings, actions, every request
//! and its millisecond). While a source isn't ported, its datasets, status, sign-in and requests are left
//! out, and so are the milliseconds (ITB's catalog shares SIX's line, so the rest lands at other moments
//! without it): every dataset's hash and every request's order must still match. Scenarios with the
//! Student's own actions (`act`) and the in-memory-only ones are skipped, as the README says.

#[path = "differential/runner.rs"]
mod runner;

use edunex_core::models::SourceId;
use runner::{Server, compare_partial, jiti, registered, repo_root, run_scenario};
use serde_json::Value;

#[test]
#[ignore = "starts the pretend world in Node"]
fn every_scenario_publishes_the_goldens() {
    let server = Server::start();
    let scenarios = server.control("scenarios", None);
    let only: Option<Vec<String>> = std::env::var("DIFFERENTIAL_ONLY")
        .ok()
        .map(|ids| ids.split(',').map(String::from).collect());
    let have = registered();
    let whole = [SourceId::Edunex, SourceId::Six, SourceId::Itb]
        .iter()
        .all(|s| have.contains(s));
    let golden = repo_root().join("test/differential/golden");
    let out = std::env::temp_dir().join(format!("edunex-differential-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let (mut ran, mut skipped, mut differ) = (0, Vec::new(), Vec::new());
    for scenario in scenarios.as_array().unwrap() {
        let id = scenario["id"].as_str().unwrap();
        if only.as_ref().is_some_and(|only| !only.iter().any(|o| o == id)) {
            continue;
        }
        if !scenario["inMemoryOnly"].is_null() || !scenario["act"].is_null() {
            skipped.push(id.to_string());
            continue;
        }
        let started = std::time::Instant::now();
        let dump = run_scenario(&server, scenario);
        ran += 1;
        let dump_file = out.join(format!("{id}.json"));
        std::fs::write(&dump_file, dump.to_string()).unwrap();
        let golden_file = golden.join(format!("{id}.json"));
        let requests_file = golden.join(format!("{id}.requests.json"));
        let (lines, timing): (Vec<String>, Vec<String>) = if whole {
            let output = jiti()
                .arg("test/differential/compare.ts")
                .args([&golden_file, &dump_file, &requests_file])
                .output()
                .expect("compare.ts");
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            (if output.status.success() { Vec::new() } else { vec![text] }, Vec::new())
        } else {
            let read = |path: &std::path::Path| -> Value {
                serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
            };
            compare_partial(&read(&golden_file), &read(&requests_file), &dump, &have)
        };
        eprintln!(
            "{id}: {} ({} ms){}",
            if lines.is_empty() { "same" } else { "differs" },
            started.elapsed().as_millis(),
            if timing.is_empty() { String::new() } else { format!(", but for the milliseconds: {}", timing.join("; ")) }
        );
        if !lines.is_empty() {
            differ.push(format!("{id} (dump: {})\n  {}", dump_file.display(), lines.join("\n  ")));
        }
    }
    eprintln!(
        "differential: {ran} scenarios ran through the Rust engine ({}; sources: {:?}), {} skipped (act or in memory only): {}",
        if whole { "compared whole" } else { "without the sources not ported yet, and without milliseconds" },
        have,
        skipped.len(),
        skipped.join(", ")
    );
    assert!(ran > 0, "no scenario ran");
    assert!(differ.is_empty(), "{} of {ran} differ:\n{}", differ.len(), differ.join("\n"));
}
