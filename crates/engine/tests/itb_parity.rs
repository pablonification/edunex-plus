//! The Rust ITB readers against the TypeScript ones: SIX's recorded public catalog pages
//! (`test/fixtures/pub`) parse into cheerio's tree, and every reader call the TypeScript ITB tests made
//! (`itb_parity_setup.ts`: the catalog's program list and pages, the calendar feed's text, an event's kind
//! and term) reads the same in Rust. Needs Node 22 and the repo's `node_modules`; without them these tests say
//! so and pass, and the other `itb_*` tests still hold the Rust side to the TS tests' expectations.

use edunex_engine::errors::EngineError;
use edunex_engine::html::{self, Data, Document, NodeId};
use edunex_engine::sources::itb::calendar::{kind_of, read_calendar, term_of};
use edunex_engine::sources::itb::catalog_pages::{read_program_list, read_program_page};
use edunex_engine::sources::itb::ics::parse_ics;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn trees() -> Option<&'static Value> {
    static TREES: OnceLock<Option<Value>> = OnceLock::new();
    TREES
        .get_or_init(|| {
            let root = root();
            if !root.join("node_modules/cheerio").exists() {
                eprintln!("itb_parity: no node_modules; the TypeScript side isn't compared");
                return None;
            }
            let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("itb-parity.json");
            let node = std::env::var("NODE").unwrap_or_else(|_| "node".into());
            let status = Command::new(node)
                .arg(root.join("crates/engine/tests/itb_parity.mjs"))
                .arg(&out)
                .current_dir(&root)
                .status();
            match status {
                Ok(status) if status.success() => {
                    Some(serde_json::from_str(&std::fs::read_to_string(&out).ok()?).ok()?)
                }
                other => {
                    eprintln!("itb_parity: node didn't run ({other:?}); the TypeScript side isn't compared");
                    None
                }
            }
        })
        .as_ref()
}

fn serialize(doc: &Document, id: NodeId, out: &mut String) {
    for child in doc.node(id).child_nodes() {
        match doc.data(child.id()) {
            Data::Element { name, attrs } => {
                out.push('<');
                out.push_str(name);
                for (key, value) in attrs {
                    out.push(' ');
                    out.push_str(key);
                    out.push('=');
                    edunex_core::json::write_string(out, value);
                }
                out.push('>');
                serialize(doc, child.id(), out);
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            Data::Text(text) => edunex_core::json::write_string(out, text),
            Data::Comment(text) => {
                out.push_str("<!--");
                edunex_core::json::write_string(out, text);
                out.push_str("-->");
            }
            Data::Other | Data::Document => out.push_str("<!>"),
        }
    }
}

#[test]
fn every_recorded_catalog_page_reads_into_cheerios_tree() {
    let Some(trees) = trees() else { return };
    let trees = trees["trees"].as_object().expect("trees");
    assert_eq!(trees.len(), 4, "the list and three program pages");
    for (file, expected) in trees {
        let page = std::fs::read_to_string(root().join("test/fixtures/pub").join(file)).unwrap();
        let mut ours = String::new();
        serialize(&html::parse(&page), 0, &mut ours);
        assert!(
            ours == expected.as_str().unwrap(),
            "{file}: the trees differ"
        );
    }
}

/// Every ITB reader call the TypeScript tests made, noted again when ITB's TypeScript, its tests or its
/// recordings are newer than the last note.
fn calls() -> Option<&'static Vec<Value>> {
    static CALLS: OnceLock<Option<Vec<Value>>> = OnceLock::new();
    CALLS
        .get_or_init(|| {
            let root = root();
            let out = match std::env::var("ITB_PARITY_CALLS") {
                Ok(path) => PathBuf::from(path),
                Err(_) => Path::new(env!("CARGO_TARGET_TMPDIR")).join("itb-parity-calls.jsonl"),
            };
            let inputs = [
                "src/engine/sources/itb",
                "src/engine/http",
                "test/engine",
                "test/pretend/itb.ts",
                "test/fixtures/pub",
                "test/fixtures/itb",
                "crates/engine/tests/itb_parity_setup.ts",
            ];
            let newest = inputs.iter().filter_map(|p| newest_in(&root.join(p))).max();
            let noted = std::fs::metadata(&out).and_then(|m| m.modified()).ok();
            let stale =
                std::env::var("ITB_PARITY_CALLS").is_err() && (noted.is_none() || newest > noted);
            if stale {
                if !root.join("node_modules/vitest").exists() {
                    eprintln!(
                        "itb_parity: no node_modules; the readers aren't compared with TypeScript"
                    );
                    return None;
                }
                let _ = std::fs::remove_file(&out);
                eprintln!("itb_parity: noting the TypeScript readers' calls (a minute or two)…");
                let npx = std::env::var("NPX").unwrap_or_else(|_| "npx".into());
                let ran = Command::new(npx)
                    .args([
                        "vitest",
                        "run",
                        "--config",
                        "crates/engine/tests/itb_parity.vitest.mts",
                    ])
                    .env("ITB_PARITY_OUT", &out)
                    .current_dir(&root)
                    .stdout(std::process::Stdio::null())
                    .status();
                if !matches!(ran, Ok(status) if status.success()) {
                    eprintln!("itb_parity: the TypeScript tests didn't run ({ran:?})");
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

fn verdict(result: Result<Value, EngineError>) -> Value {
    match result {
        Ok(value) => json!({ "ok": value }),
        Err(error) => json!({ "error": format!("{:?}: {}", error.kind, error.message) }),
    }
}

fn value<T: serde::Serialize>(value: T) -> Value {
    serde_json::to_value(value).unwrap()
}

/// What the Rust reader makes of the noted call, shaped as TypeScript's.
fn read_again(reader: &str, text: &str, args: &[Value]) -> Value {
    match reader {
        "programList" => verdict(read_program_list(text).map(value)),
        "programPage" => verdict(read_program_page(text).map(value)),
        "ics" => match parse_ics(text) {
            Ok(events) => json!({ "ok": events.into_iter().map(|e| json!({
                "uid": e.uid, "summary": e.summary, "start": e.start, "end": e.end, "allDay": e.all_day,
            })).collect::<Vec<_>>() }),
            // IcsError is a plain Error in TypeScript: no kind.
            Err(error) => json!({ "error": format!("throw: {error}") }),
        },
        "calendar" => verdict(read_calendar(text, args[0].as_f64().unwrap()).map(value)),
        "kind" => json!({ "ok": value(kind_of(text)) }),
        "term" => json!({ "ok": term_of(text) }),
        other => panic!("a reader this test doesn't know: {other}"),
    }
}

/// Numbers as numbers, whatever their JSON spelling (4 and 4.0).
fn normalise(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(items) => Value::Array(items.iter().map(normalise).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), normalise(v))).collect())
        }
        other => other.clone(),
    }
}

#[test]
fn every_itb_reader_reads_what_the_typescript_tests_gave_it_the_same_way() {
    let Some(calls) = calls() else { return };
    let mut texts = std::collections::HashMap::new();
    for call in calls {
        if let (Some(page), Some(html)) = (call["page"].as_str(), call["html"].as_str()) {
            texts.insert(page.to_string(), html.to_string());
        }
    }
    let mut by_reader: std::collections::BTreeMap<String, usize> = Default::default();
    let mut differ = Vec::new();
    for call in calls {
        let reader = call["reader"].as_str().unwrap();
        let page = call["page"].as_str().unwrap();
        let args = call["args"].as_array().cloned().unwrap_or_default();
        let text = texts
            .get(page)
            .expect("each text noted with its first call");
        *by_reader.entry(reader.to_string()).or_default() += 1;
        let expected = match (call.get("ok"), call.get("error")) {
            (Some(ok), _) => json!({ "ok": ok }),
            (_, Some(error)) => json!({ "error": error }),
            _ => json!({ "ok": null }),
        };
        let ours = read_again(reader, text, &args);
        if normalise(&ours) != normalise(&expected) {
            let cut = |v: &Value| v.to_string().chars().take(1500).collect::<String>();
            differ.push(format!(
                "{reader} {page}\n   rust: {}\n     ts: {}",
                cut(&ours),
                cut(&expected)
            ));
        }
    }
    eprintln!("itb_parity: compared {by_reader:?}");
    for reader in [
        "programList",
        "programPage",
        "ics",
        "calendar",
        "kind",
        "term",
    ] {
        assert!(
            by_reader.contains_key(reader),
            "{reader} was compared: {by_reader:?}"
        );
    }
    assert!(
        differ.is_empty(),
        "{} of the TypeScript readers' calls read otherwise:\n{}",
        differ.len(),
        differ
            .iter()
            .take(6)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
