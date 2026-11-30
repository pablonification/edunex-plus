//! `translate()` says what the TypeScript one says, and `strings.json` is current.

use edunex_core::strings::{Lang, Var, sources_fingerprint, translate};
use serde_json::Value;
use std::path::Path;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crates/core sits two below the root")
}

#[test]
fn says_what_typescript_says_for_the_samples() {
    // Written by scripts/rust/strings.mjs from src/core/strings.ts' own translate().
    let samples: Vec<Value> = serde_json::from_str(include_str!("samples/strings.json")).unwrap();
    assert!(samples.len() > 1000);
    let mut wrong = Vec::new();
    for sample in &samples {
        let lang = if sample["lang"] == "id" {
            Lang::Id
        } else {
            Lang::En
        };
        let key = sample["key"].as_str().unwrap();
        let owned: Vec<(String, Var)> = sample["vars"]
            .as_object()
            .map(|vars| {
                vars.iter()
                    .map(|(name, v)| {
                        let var = match v {
                            Value::Number(n) => Var::Num(n.as_f64().unwrap()),
                            other => Var::Str(other.as_str().unwrap().to_string()),
                        };
                        (name.clone(), var)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let vars: Vec<(&str, Var)> = owned.iter().map(|(n, v)| (n.as_str(), v.clone())).collect();
        let text = translate(lang, key, &vars);
        if text != sample["text"].as_str().unwrap() {
            wrong.push(format!(
                "{key} {lang:?} {:?}: {text:?} != {:?}",
                sample["vars"], sample["text"]
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ, first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(5)]
    );
}

#[test]
fn strings_json_is_current() {
    let now = sources_fingerprint(repo_root()).expect("src/core/strings is readable");
    assert_eq!(
        edunex_core::strings::STRINGS_SOURCES.trim(),
        now,
        "src/core/strings changed since crates/core/strings.json was written: run `node scripts/rust/strings.mjs`"
    );
}
