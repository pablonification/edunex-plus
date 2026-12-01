//! The Rust SIX engine against the TypeScript one, on SIX's recorded pages (`test/fixtures/six`): the same
//! tree from each page, and the same reading of it. `six_parity.mjs` says what TypeScript makes of them; it
//! runs once per test binary, with Node 22 and the repo's `node_modules`. Without them (a machine with no
//! Node), these tests say so and pass: the other `six_*` tests still hold the Rust side to the TS tests'
//! expectations.

use edunex_engine::html::{self, Data, Document, NodeId};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// What the TypeScript engine says, or None where Node or the packages aren't there.
fn corpus() -> Option<&'static Value> {
    static CORPUS: OnceLock<Option<Value>> = OnceLock::new();
    CORPUS
        .get_or_init(|| {
            let root = root();
            if !root.join("node_modules/cheerio").exists() {
                eprintln!("six_parity: no node_modules; the TypeScript side isn't compared");
                return None;
            }
            let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("six-parity.json");
            let node = std::env::var("NODE").unwrap_or_else(|_| "node".into());
            let status = Command::new(node)
                .arg(root.join("crates/engine/tests/six_parity.mjs"))
                .arg(&out)
                .current_dir(&root)
                .status();
            match status {
                Ok(status) if status.success() => {
                    Some(serde_json::from_str(&std::fs::read_to_string(&out).ok()?).ok()?)
                }
                other => {
                    eprintln!("six_parity: node didn't run ({other:?}); the TypeScript side isn't compared");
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
fn every_recorded_page_reads_into_cheerios_tree() {
    let Some(corpus) = corpus() else { return };
    let trees = corpus["trees"].as_object().expect("trees");
    assert!(trees.len() >= 20, "the SIX recordings are there");
    for (file, expected) in trees {
        let page = std::fs::read_to_string(root().join("test/fixtures/six").join(file)).unwrap();
        let mut ours = String::new();
        serialize(&html::parse(&page), 0, &mut ours);
        let expected = expected.as_str().unwrap();
        if ours != expected {
            let at = ours
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(ours.len().min(expected.len()));
            let from = at.saturating_sub(200);
            panic!(
                "{file}: the trees part at byte {at}\n ours: {}\n   ts: {}",
                &ours[from..(at + 200).min(ours.len())],
                &expected[from..(at + 200).min(expected.len())]
            );
        }
    }
}

// ------------------------------------------------------------------ the readers, call by call

use edunex_engine::errors::EngineError;
use edunex_engine::sources::six::check_in::shows_check_in;
use edunex_engine::sources::six::readers::{
    bills, curriculum, krs, progress, syllabus, transcript,
};
use edunex_engine::sources::six::status::{read_nim, read_status_page};
use edunex_engine::sources::six::timetable::read_timetable;
use edunex_engine::sources::skipped::Skipped;
use serde_json::json;

/// Every SIX reader call the TypeScript tests made, as `six_parity_setup.ts` noted them (JSON lines), made
/// again when SIX's TypeScript, its tests or its pages are newer than the last note.
fn calls() -> Option<&'static Vec<Value>> {
    static CALLS: OnceLock<Option<Vec<Value>>> = OnceLock::new();
    CALLS
        .get_or_init(|| {
            let root = root();
            let out = match std::env::var("SIX_PARITY_CALLS") {
                Ok(path) => PathBuf::from(path),
                Err(_) => Path::new(env!("CARGO_TARGET_TMPDIR")).join("six-parity-calls.jsonl"),
            };
            let inputs = [
                "src/engine/sources/six",
                "src/engine/sources/skipped.ts",
                "test/engine",
                "test/pretend/six.ts",
                "test/fixtures/six",
                "crates/engine/tests/six_parity_setup.ts",
            ];
            let newest = inputs.iter().filter_map(|p| newest_in(&root.join(p))).max();
            let noted = std::fs::metadata(&out).and_then(|m| m.modified()).ok();
            let stale =
                std::env::var("SIX_PARITY_CALLS").is_err() && (noted.is_none() || newest > noted);
            if stale {
                if !root.join("node_modules/vitest").exists() {
                    eprintln!(
                        "six_parity: no node_modules; the readers aren't compared with TypeScript"
                    );
                    return None;
                }
                let _ = std::fs::remove_file(&out);
                eprintln!("six_parity: noting the TypeScript readers' calls (a few minutes)…");
                let npx = std::env::var("NPX").unwrap_or_else(|_| "npx".into());
                let ran = Command::new(npx)
                    .args([
                        "vitest",
                        "run",
                        "--config",
                        "crates/engine/tests/six_parity.vitest.mts",
                    ])
                    .env("SIX_PARITY_OUT", &out)
                    .current_dir(&root)
                    .stdout(std::process::Stdio::null())
                    .status();
                if !matches!(ran, Ok(status) if status.success()) {
                    eprintln!("six_parity: the TypeScript tests didn't run ({ran:?})");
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

/// What the Rust reader makes of the noted call, shaped as TypeScript's: (outcome, rows left out).
fn read_again(reader: &str, html: &str, args: &[Value]) -> (Value, Value) {
    let skipped = Skipped::new();
    let s = &skipped;
    let arg = |i: usize| args.get(i).cloned().unwrap_or(Value::Null);
    let outcome = match reader {
        "nim" => verdict(read_nim(html).map(Value::from)),
        "status" => verdict(read_status_page(html, arg(0).as_str().unwrap_or("")).map(|page| {
            let (courses, changed) = match page.courses {
                Ok(courses) => (value(courses), Value::Null),
                Err(error) => (Value::Null, Value::from(error.message)),
            };
            json!({ "student": value(page.student), "skipped": value(page.skipped), "courses": courses, "tableChanged": changed })
        })),
        "timetable" => verdict(read_timetable(html, arg(0).as_str().unwrap_or(""), s).map(|page| {
            json!({ "month": page.month, "months": page.months, "sessions": value(page.sessions), "unread": value(page.unread) })
        })),
        "checkIn" => json!({ "ok": shows_check_in(html) }),
        "transcript" => {
            let ipk = arg(0).as_object().map(|ipk| transcript::SixIpk {
                value: ipk.get("value").and_then(Value::as_f64),
                sks: ipk.get("sks").and_then(Value::as_f64),
            });
            verdict(transcript::read_transcript(html, ipk, s).map(value))
        }
        "progress" => verdict(progress::read_progress(html, s).map(|(progress, ipk)| {
            json!({ "progress": value(progress), "ipk": ipk.map(|i| json!({ "value": i.value, "sks": i.sks })) })
        })),
        "krs" => verdict(krs::read_krs(html, s).map(value)),
        "bills" => verdict(bills::read_bills(html, s).map(value)),
        "curriculumList" => verdict(curriculum::read_curriculum_list(html, s).map(|list| {
            Value::Array(
                list.into_iter()
                    .map(|e| {
                        json!({
                            "id": e.id, "name": e.name, "year": e.year,
                            "program": { "code": e.code, "name": e.program, "faculty": e.faculty },
                            "graduationSks": e.graduation_sks, "semesters": e.semesters, "active": e.active,
                            "structurePath": e.structure_path,
                        })
                    })
                    .collect(),
            )
        })),
        "curriculumStructure" => verdict(curriculum::read_curriculum_structure(html, s).map(|c| {
            json!({ "name": c.name, "required": value(c.required), "specializations": value(c.specializations), "minors": value(c.minors), "catalog": value(c.catalog) })
        })),
        "schemes" => verdict(curriculum::read_schemes(html, s).map(value)),
        "syllabus" => verdict(syllabus::read_syllabus(html, arg(0).as_str().unwrap_or("")).map(value)),
        other => panic!("a reader this test doesn't know: {other}"),
    };
    (outcome, value(skipped.rows()))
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
fn every_reader_reads_every_page_the_typescript_tests_gave_it_the_same_way() {
    let Some(calls) = calls() else { return };
    let mut pages: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for call in calls {
        if let (Some(page), Some(html)) = (call["page"].as_str(), call["html"].as_str()) {
            pages.insert(page.to_string(), html.to_string());
        }
    }
    let mut seen = std::collections::HashSet::new();
    let mut differ = Vec::new();
    let mut by_reader: std::collections::BTreeMap<String, usize> = Default::default();
    for call in calls {
        let reader = call["reader"].as_str().unwrap();
        let page = call["page"].as_str().unwrap();
        let args = call["args"].as_array().cloned().unwrap_or_default();
        if !seen.insert(format!("{reader}|{page}|{args:?}")) {
            continue;
        }
        let html = pages
            .get(page)
            .expect("each page noted with its first call");
        *by_reader.entry(reader.to_string()).or_default() += 1;
        let expected = match (call.get("ok"), call.get("error")) {
            (Some(ok), _) => json!({ "ok": ok }),
            (_, Some(error)) => json!({ "error": error }),
            _ => json!({ "ok": null }),
        };
        let (outcome, rows) = read_again(reader, html, &args);
        let ts_rows = call["skipped"].clone();
        if normalise(&outcome) != normalise(&expected) || normalise(&rows) != normalise(&ts_rows) {
            differ.push(format!(
                "{reader} {page} {args:?}\n   rust: {}\n     ts: {}\n   rust rows: {}\n     ts rows: {}",
                truncate(&outcome.to_string()),
                truncate(&expected.to_string()),
                truncate(&rows.to_string()),
                truncate(&ts_rows.to_string())
            ));
        }
    }
    eprintln!("six_parity: compared {by_reader:?}");
    assert!(
        by_reader.len() >= 10,
        "every reader was compared: {by_reader:?}"
    );
    assert!(
        differ.is_empty(),
        "{} of the TypeScript readers' calls read otherwise:\n{}",
        differ.len(),
        differ
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

fn truncate(text: &str) -> String {
    if text.len() <= 1200 {
        return text.to_string();
    }
    let mut end = 1200;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &text[..end])
}
