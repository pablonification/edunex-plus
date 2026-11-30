//! The Rust models read and write the very JSON the TypeScript engine saves (samples written by
//! `crates/core/gen/samples.mjs` from the demo's pretend world), and `models.rs` is current.

use edunex_core::json::stringify_sorted;
use edunex_core::models::{self, datasets};
use serde_json::Value;
use std::path::Path;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap()
}

fn samples() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/samples")
}

#[test]
fn every_dataset_round_trips_unchanged() {
    let mut failures = Vec::new();
    for name in datasets::NAMES {
        let path = samples().join(format!("datasets/{name}.json"));
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("no sample for {name}"));
        let input: Value = serde_json::from_str(&text).unwrap();
        match datasets::round_trip(name, &input).expect("a known dataset") {
            Ok(output) if stringify_sorted(&output) == stringify_sorted(&input) => {}
            Ok(output) => failures.push(format!("{name}: {}", first_difference(&input, &output))),
            Err(error) => failures.push(format!("{name}: doesn't read: {error}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_wrong_shape_is_refused() {
    let tasks: Value = serde_json::from_str(
        &std::fs::read_to_string(samples().join("datasets/edunex.tasks.json")).unwrap(),
    )
    .unwrap();
    let mut broken = tasks.clone();
    broken[0]["status"] = "lost".into();
    assert!(datasets::check("edunex.tasks", &tasks).unwrap().is_ok());
    assert!(datasets::check("edunex.tasks", &broken).unwrap().is_err());
    let mut missing = tasks;
    missing[0].as_object_mut().unwrap().remove("title");
    assert!(datasets::check("edunex.tasks", &missing).unwrap().is_err());
    assert!(datasets::check("edunex.nothing", &Value::Null).is_none());
}

#[test]
fn optional_is_left_out_and_nullable_is_null() {
    // TaskAnswer.note is `.nullable().optional()`: absent, null and a value each come back as they were.
    for answer in [
        r#"{"id":1,"sent":false,"text":null,"files":[],"createdAt":null,"updatedAt":null,"sentAt":null,"reviewedAt":null}"#,
        r#"{"id":1,"sent":false,"text":null,"files":[],"createdAt":null,"updatedAt":null,"sentAt":null,"reviewedAt":null,"note":null}"#,
        r#"{"id":1,"sent":false,"text":null,"files":[],"createdAt":null,"updatedAt":null,"sentAt":null,"reviewedAt":null,"note":"<p>ok</p>"}"#,
    ] {
        let read: models::TaskAnswer = serde_json::from_str(answer).unwrap();
        assert_eq!(edunex_core::json::to_string(&read).unwrap(), answer);
    }
}

#[test]
fn bridge_types_round_trip() {
    let bridge: Value =
        serde_json::from_str(&std::fs::read_to_string(samples().join("bridge.json")).unwrap())
            .unwrap();
    for status in bridge["statuses"].as_array().unwrap() {
        let read: models::SourceStatus = serde_json::from_value(status.clone()).unwrap();
        assert_eq!(
            stringify_sorted(&serde_json::to_value(read).unwrap()),
            stringify_sorted(status)
        );
    }
    for settings in bridge["settings"].as_array().unwrap() {
        let read: models::Settings = serde_json::from_value(settings.clone()).unwrap();
        assert_eq!(
            stringify_sorted(&serde_json::to_value(read).unwrap()),
            stringify_sorted(settings)
        );
    }
    for error in bridge["errors"].as_array().unwrap() {
        let read: models::BridgeError = serde_json::from_value(error.clone()).unwrap();
        assert_eq!(&serde_json::to_value(read).unwrap(), error);
    }
}

#[test]
fn models_rs_is_current() {
    let generated = include_str!("../src/models.rs");
    let line = generated
        .lines()
        .find_map(|l| l.strip_prefix("// sources: "))
        .expect("models.rs says its sources");
    let now = edunex_core::fingerprint::fingerprint(
        repo_root(),
        &edunex_core::fingerprint::model_sources(repo_root()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        line, now,
        "src/core/models changed since crates/core/src/models.rs was written: run `node crates/core/gen/models.mjs`"
    );
}

/// Where two JSON values first differ, as a path, for a readable failure.
fn first_difference(a: &Value, b: &Value) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys()) {
                match (x.get(key), y.get(key)) {
                    (Some(p), Some(q)) if p == q => {}
                    (Some(p), Some(q)) => return format!(".{key}{}", first_difference(p, q)),
                    (p, q) => return format!(".{key}: {p:?} vs {q:?}"),
                }
            }
            String::new()
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                if stringify_sorted(p) != stringify_sorted(q) {
                    return format!("[{i}]{}", first_difference(p, q));
                }
            }
            String::new()
        }
        _ => format!(": {} vs {}", stringify_sorted(a), stringify_sorted(b)),
    }
}
