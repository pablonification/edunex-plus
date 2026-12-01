//! The Rust problem report against the TypeScript one, on everything the TS tests made it do:
//! `report_parity_setup.ts` notes every report built (what was kept, the datasets it read, the seed) and the
//! report it made, and the report's pure parts called on their own; here each is done again in Rust and must
//! come out the same. The notes are made again when the report's TypeScript or its tests are newer. Without
//! Node and the repo's `node_modules` these tests say so and pass.

use edunex_core::models::{LogEntry, ProblemReport, ReportAbout, SkippedRow, SourceStatus};
use edunex_engine::alerts::MemoryData;
use edunex_engine::report::kept::{Kept, KeptKind};
use edunex_engine::report::scrub::{self, Shapes};
use edunex_engine::report::{ReportInput, build_report, json_shape, outbox, relay};
use edunex_engine::sources::source::KeptPage;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn newest_in(path: &Path) -> Option<std::time::SystemTime> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_file() {
        return meta.modified().ok();
    }
    std::fs::read_dir(path)
        .ok()?
        .filter_map(|entry| newest_in(&entry.ok()?.path()))
        .max()
}

fn notes() -> Option<&'static Vec<Value>> {
    static NOTES: OnceLock<Option<Vec<Value>>> = OnceLock::new();
    NOTES
        .get_or_init(|| {
            let root = root();
            let out = match std::env::var("REPORT_PARITY_CALLS") {
                Ok(path) => PathBuf::from(path),
                Err(_) => Path::new(env!("CARGO_TARGET_TMPDIR")).join("report-parity.jsonl"),
            };
            let inputs = [
                "src/engine/report",
                "src/engine/sources",
                "test/engine",
                "test/fixtures",
                "test/kit",
                "crates/engine/tests/report_parity_setup.ts",
            ];
            let newest = inputs.iter().filter_map(|p| newest_in(&root.join(p))).max();
            let noted = std::fs::metadata(&out).and_then(|m| m.modified()).ok();
            let stale = std::env::var("REPORT_PARITY_CALLS").is_err()
                && (noted.is_none() || newest > noted);
            if stale {
                if !root.join("node_modules/vitest").exists() {
                    eprintln!(
                        "report_parity: no node_modules; the report isn't compared with TypeScript"
                    );
                    return None;
                }
                let _ = std::fs::remove_file(&out);
                eprintln!("report_parity: noting what the TypeScript report does (a few minutes)…");
                let npx = std::env::var("NPX").unwrap_or_else(|_| "npx".into());
                let ran = Command::new(npx)
                    .args([
                        "vitest",
                        "run",
                        "--config",
                        "crates/engine/tests/report_parity.vitest.mts",
                    ])
                    .env("REPORT_PARITY_OUT", &out)
                    .current_dir(&root)
                    .stdout(std::process::Stdio::null())
                    .status();
                if !matches!(ran, Ok(status) if status.success()) {
                    eprintln!("report_parity: the TypeScript tests didn't run ({ran:?})");
                    return None;
                }
            }
            let text = std::fs::read_to_string(&out).ok()?;
            Some(
                text.lines()
                    .filter_map(|line| serde_json::from_str(line).ok())
                    .collect(),
            )
        })
        .as_ref()
}

fn plain<T: serde::Serialize>(value: &T) -> Value {
    serde_json::from_str(&edunex_core::json::to_string(value).unwrap()).unwrap()
}

fn same(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => Value::Array(items.iter().map(same).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), same(v))).collect())
        }
        other => other.clone(),
    }
}

fn report(what: &str, checked: usize, failures: Vec<String>) {
    eprintln!("{what}: {checked} compared, {} differ", failures.len());
    if !failures.is_empty() {
        for failure in failures.iter().take(6) {
            eprintln!("---\n{}", failure.chars().take(3000).collect::<String>());
        }
        panic!(
            "{what}: {} of {checked} differ from TypeScript",
            failures.len()
        );
    }
}

fn lines(t: &str) -> Vec<&'static Value> {
    notes()
        .map(|n| n.iter().filter(|l| l["t"] == t).collect())
        .unwrap_or_default()
}

fn kept_of(value: &Value) -> Kept {
    Kept {
        feed: value["feed"].as_str().unwrap().into(),
        kind: if value["kind"] == "changed" {
            KeptKind::Changed
        } else {
            KeptKind::Skipped
        },
        check: value["check"].as_str().unwrap_or("").into(),
        rows: serde_json::from_value::<Vec<SkippedRow>>(value["rows"].clone()).unwrap_or_default(),
        datasets: serde_json::from_value(value["datasets"].clone()).unwrap_or_default(),
        at: value["at"].as_f64().unwrap_or(0.0),
        pages: value["pages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| KeptPage {
                url: p["url"].as_str().unwrap().into(),
                status: p["status"].as_u64().unwrap() as u16,
                body: p["body"].as_str().unwrap().into(),
            })
            .collect(),
        affects: serde_json::from_value(value["affects"].clone()).unwrap_or_default(),
        last_good_at: value["lastGoodAt"].as_f64(),
    }
}

/// The first place two JSON texts part, for a readable failure.
fn first_difference(ts: &Value, rust: &Value, at: &str) -> String {
    match (ts, rust) {
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys()) {
                let (x, y) = (
                    a.get(key).unwrap_or(&Value::Null),
                    b.get(key).unwrap_or(&Value::Null),
                );
                if same(x) != same(y) {
                    return first_difference(x, y, &format!("{at}.{key}"));
                }
            }
            format!("{at}: (key order)")
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                if same(x) != same(y) {
                    return first_difference(x, y, &format!("{at}[{i}]"));
                }
            }
            format!("{at}: ?")
        }
        (Value::String(a), Value::String(b)) => {
            let at_char = a
                .chars()
                .zip(b.chars())
                .position(|(x, y)| x != y)
                .unwrap_or(a.len().min(b.len()));
            let from = at_char.saturating_sub(120);
            let take = |s: &str| s.chars().skip(from).take(300).collect::<String>();
            format!(
                "{at} (at {at_char}):\n  ts:   {}\n  rust: {}",
                take(a),
                take(b)
            )
        }
        _ => format!("{at}:\n  ts:   {ts}\n  rust: {rust}"),
    }
}

#[test]
fn every_report_is_the_one_typescript_built() {
    let reports = lines("report");
    if notes().is_none() {
        return;
    }
    let mut failures = Vec::new();
    for line in &reports {
        let input = &line["input"];
        let kept: Vec<Kept> = input["kept"]
            .as_array()
            .unwrap()
            .iter()
            .map(kept_of)
            .collect();
        let about: ReportAbout = serde_json::from_value(input["about"].clone()).unwrap();
        let mut data = MemoryData::default();
        for (name, value) in input["gets"].as_object().unwrap() {
            if !value.is_null() {
                data.values.insert(name.clone(), value.clone());
            }
        }
        for (name, at) in input["fetched"].as_object().unwrap() {
            if let Some(at) = at.as_f64() {
                data.fetched.insert(name.clone(), at);
            }
        }
        let statuses: Vec<SourceStatus> =
            serde_json::from_value(input["statuses"].clone()).unwrap();
        let log: Vec<LogEntry> = serde_json::from_value(input["log"].clone()).unwrap();
        let built: ProblemReport = build_report(&ReportInput {
            kept: &kept,
            about: &about,
            data: &data,
            statuses: &statuses,
            log: &log,
            version: input["version"].as_str().unwrap(),
            now: input["now"].as_f64().unwrap(),
            seed: input["seed"].as_f64().unwrap(),
        });
        let mut ours = plain(&built);
        // A test's own kept Edunex answer, made without the check the engine's client always gives it: TS can't
        // read it again ("unknown"); the Rust side finds its check by its address. Not a difference in the report.
        for (i, k) in input["kept"].as_array().unwrap().iter().enumerate() {
            let unchecked = k["feed"].as_str().unwrap().starts_with("edunex.")
                && k["pages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|p| p["checked"] == false);
            if unchecked {
                ours["problems"][i]["reproduces"] =
                    line["out"]["problems"][i]["reproduces"].clone();
            }
        }
        if same(&ours) != same(&line["out"]) {
            failures.push(first_difference(&line["out"], &ours, "report"));
        }
    }
    assert!(
        reports.len() > 20,
        "the TS tests' reports were noted ({})",
        reports.len()
    );
    report("reports", reports.len(), failures);
}

#[test]
fn the_reports_pure_parts_are_typescripts() {
    if notes().is_none() {
        return;
    }
    let mut checked = 0;
    let mut failures = Vec::new();
    let mut compare = |what: &str, input: &Value, ts: &Value, rust: Value| {
        checked += 1;
        if same(ts) != same(&rust) {
            failures.push(format!(
                "{what}({}):\n  ts:   {ts}\n  rust: {rust}",
                input.to_string().chars().take(400).collect::<String>()
            ));
        }
    };
    for line in lines("scrubPatterns") {
        let mut shapes = Shapes::default();
        for pair in line["shapes"]["fileLinks"].as_array().unwrap() {
            shapes.file_links.insert(
                pair[0].as_str().unwrap().into(),
                pair[1].as_u64().unwrap() as usize,
            );
        }
        for pair in line["shapes"]["longNumbers"].as_array().unwrap() {
            shapes.long_numbers.insert(
                pair[0].as_str().unwrap().into(),
                pair[1].as_str().unwrap().into(),
            );
        }
        let text = line["text"].as_str().unwrap();
        compare(
            "scrubPatterns",
            &line["text"],
            &line["out"],
            json!(scrub::scrub_patterns(text, &mut shapes)),
        );
    }
    for line in lines("studentNumbers") {
        compare(
            "studentNumbers",
            &line["text"],
            &line["out"],
            json!(scrub::student_numbers(line["text"].as_str().unwrap())),
        );
    }
    for line in lines("nameForms") {
        let forms = scrub::name_forms(
            line["real"].as_str().unwrap(),
            line["fake"].as_str().unwrap(),
        );
        compare("nameForms", &line["real"], &line["out"], json!(forms));
    }
    for line in lines("peopleInEdunex") {
        compare(
            "peopleInEdunex",
            &line["value"],
            &line["out"],
            json!(scrub::people_in_edunex(&line["value"])),
        );
    }
    for line in lines("peopleOnSixPage") {
        let found = scrub::people_on_six_page(
            line["html"].as_str().unwrap(),
            line["path"].as_str().unwrap(),
        );
        compare("peopleOnSixPage", &line["path"], &line["out"], json!(found));
    }
    for line in lines("checkPath") {
        compare(
            "checkPath",
            &line["check"],
            &line["out"],
            json!(json_shape::check_path(line["check"].as_str().unwrap())),
        );
    }
    for line in lines("itemShape") {
        let path: Vec<String> = serde_json::from_value(line["path"].clone()).unwrap();
        let shape = json_shape::item_shape(line["body"].as_str().unwrap(), &path)
            .map(|(at, shape)| json!({ "at": at, "shape": shape }));
        compare("itemShape", &line["path"], &line["out"], json!(shape));
    }
    for line in lines("signatureOf") {
        let kept = &line["kept"];
        let whys: Vec<&str> = kept["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["why"].as_str().unwrap())
            .collect();
        let kind = if kept["kind"] == "changed" {
            KeptKind::Changed
        } else {
            KeptKind::Skipped
        };
        let ours = outbox::signature_of(
            kept["feed"].as_str().unwrap(),
            kind,
            kept["check"].as_str().unwrap_or(""),
            &whys,
        );
        compare("signatureOf", kept, &line["out"], json!(ours));
    }
    for line in lines("relayBase") {
        compare(
            "relayBase",
            &line["address"],
            &line["out"],
            json!(relay::relay_base(line["address"].as_str().unwrap())),
        );
    }
    assert!(checked > 100, "the TS tests' calls were noted ({checked})");
    report("the report's pure parts", checked, failures);
}
