//! The Rust alerts against the TypeScript ones, on everything the TS tests made them do: `alerts_parity_setup.ts`
//! notes every detector call (its time, settings, change, each dataset it read), every alert center's ops and
//! what it did, and the phone channel's pure parts, while the TS tests run; here each is done again in Rust and
//! must come out the same. The notes are made again when the alerts' TypeScript or their tests are newer.
//! Without Node and the repo's `node_modules` these tests say so and pass: `alerts_*.rs` still hold the Rust
//! side to the TS tests' expectations.

use edunex_core::models::{
    AlertCheckIn, AlertKind, AlertText, Course, QuietHours, Route, Settings,
};
use edunex_core::{Lang, Wording};
use edunex_engine::alerts::center::{AlertCenter, Now};
use edunex_engine::alerts::phone::{self, PhoneAlert};
use edunex_engine::alerts::{
    AlertDraft, Change, Context, DETECTORS, Datasets, Detector, LocalZone, MemoryData,
    PlannedAlert, SIX_CLASS_START,
};
use edunex_engine::store::MemoryStorage;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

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

struct Notes {
    values: HashMap<String, Value>,
    lines: Vec<Value>,
}

impl Notes {
    fn value(&self, hash: &Value) -> Option<&Value> {
        hash.as_str().and_then(|h| self.values.get(h))
    }
}

/// What the TypeScript alerts did in their tests, noted again when they're newer than the last note.
fn notes() -> Option<&'static Notes> {
    static NOTES: OnceLock<Option<Notes>> = OnceLock::new();
    NOTES
        .get_or_init(|| {
            let root = root();
            let out = match std::env::var("ALERTS_PARITY_CALLS") {
                Ok(path) => PathBuf::from(path),
                Err(_) => Path::new(env!("CARGO_TARGET_TMPDIR")).join("alerts-parity.jsonl"),
            };
            let inputs = [
                "src/engine/alerts",
                "src/core",
                "test/engine",
                "test/mobile",
                "test/pretend",
                "crates/engine/tests/alerts_parity_setup.ts",
            ];
            let newest = inputs.iter().filter_map(|p| newest_in(&root.join(p))).max();
            let noted = std::fs::metadata(&out).and_then(|m| m.modified()).ok();
            let stale = std::env::var("ALERTS_PARITY_CALLS").is_err()
                && (noted.is_none() || newest > noted);
            if stale {
                if !root.join("node_modules/vitest").exists() {
                    eprintln!(
                        "alerts_parity: no node_modules; the alerts aren't compared with TypeScript"
                    );
                    return None;
                }
                let _ = std::fs::remove_file(&out);
                eprintln!("alerts_parity: noting what the TypeScript alerts do (several minutes)…");
                let npx = std::env::var("NPX").unwrap_or_else(|_| "npx".into());
                let ran = Command::new(npx)
                    .args([
                        "vitest",
                        "run",
                        "--config",
                        "crates/engine/tests/alerts_parity.vitest.mts",
                    ])
                    .env("ALERTS_PARITY_OUT", &out)
                    .current_dir(&root)
                    .stdout(std::process::Stdio::null())
                    .status();
                if !matches!(ran, Ok(status) if status.success()) {
                    eprintln!("alerts_parity: the TypeScript tests didn't run ({ran:?})");
                    return None;
                }
            }
            let text = std::fs::read_to_string(&out).ok()?;
            let mut values = HashMap::new();
            let mut lines = Vec::new();
            for line in text.lines() {
                let Ok(value) = serde_json::from_str::<Value>(line) else {
                    continue;
                };
                if value["t"] == "value" {
                    values.insert(
                        value["h"].as_str().unwrap_or("").to_string(),
                        value["v"].clone(),
                    );
                } else {
                    lines.push(value);
                }
            }
            Some(Notes { values, lines })
        })
        .as_ref()
}

/// JSON as the Rust side writes it (JS's numbers), read back.
fn plain<T: serde::Serialize>(value: &T) -> Value {
    serde_json::from_str(&edunex_core::json::to_string(value).unwrap()).unwrap()
}

/// JSON with every number as f64, for comparing what each side wrote.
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

fn detector(name: &str) -> Option<&'static Detector> {
    DETECTORS
        .iter()
        .chain(std::iter::once(&SIX_CLASS_START))
        .find(|d| d.name == name)
}

fn settings_of(notes: &Notes, hash: &Value) -> Settings {
    serde_json::from_value(notes.value(hash).cloned().unwrap_or(Value::Null))
        .expect("the noted settings read")
}

/// Prints the first differences, and fails when there are any.
fn report(what: &str, checked: usize, failures: Vec<String>) {
    eprintln!("{what}: {checked} compared, {} differ", failures.len());
    if !failures.is_empty() {
        for failure in failures.iter().take(8) {
            eprintln!("---\n{failure}");
        }
        panic!(
            "{what}: {} of {checked} differ from TypeScript",
            failures.len()
        );
    }
}

#[test]
fn every_detector_call_proposes_what_typescript_did() {
    let Some(notes) = notes() else { return };
    let zone = LocalZone::default();
    let mut checked = 0;
    let mut failures = Vec::new();
    for line in notes.lines.iter().filter(|l| l["t"] == "detector") {
        let name = line["detector"].as_str().unwrap();
        let Some(detector) = detector(name) else {
            // A test's own detector: TS only.
            continue;
        };
        if line["out"].get("error").is_some() {
            continue;
        }
        let mut data = MemoryData::default();
        for (dataset, hash) in line["gets"].as_object().unwrap() {
            if let Some(value) = notes.value(hash) {
                data.values.insert(dataset.clone(), value.clone());
            }
        }
        for (dataset, at) in line["fetched"].as_object().unwrap() {
            if let Some(at) = at.as_f64() {
                data.fetched.insert(dataset.clone(), at);
            }
        }
        let settings = settings_of(notes, &line["settings"]);
        let datasets = Datasets::new(&data);
        let ctx = Context {
            now: line["now"].as_f64().unwrap(),
            data: &datasets,
            settings: &settings,
            zone: &zone,
        };
        let ours = if line["fn"] == "changed" {
            let change = &line["change"];
            let previous = notes.value(&change["previous"]).cloned();
            let next = notes.value(&change["next"]).cloned().unwrap_or(Value::Null);
            let change = Change {
                name: change["name"].as_str().unwrap(),
                previous: previous.as_ref(),
                next: &next,
            };
            plain(&(detector.changed.unwrap())(&change, &ctx))
        } else {
            plain(&(detector.plan.unwrap())(&ctx))
        };
        checked += 1;
        if same(&ours) != same(&line["out"]) {
            failures.push(format!(
                "{name}.{} at {}:\n  ts:   {}\n  rust: {}",
                line["fn"].as_str().unwrap(),
                line["now"],
                line["out"],
                ours
            ));
        }
    }
    assert!(
        checked > 100,
        "the TS tests' detector calls were noted ({checked})"
    );
    report("detector calls", checked, failures);
}

#[test]
fn new_task_alerts_read_as_typescript_wrote_them() {
    let Some(notes) = notes() else { return };
    let zone = LocalZone::default();
    let mut checked = 0;
    let mut failures = Vec::new();
    for line in notes.lines.iter().filter(|l| l["t"] == "newTaskAlert") {
        // A test's own half-built Task (only the fields it needs) isn't one the engine could hold.
        let Ok(task) = serde_json::from_value(notes.value(&line["task"]).cloned().unwrap()) else {
            continue;
        };
        let ours = plain(&edunex_engine::alerts::new_task_alert(
            &zone,
            &task,
            line["now"].as_f64().unwrap(),
        ));
        checked += 1;
        if same(&ours) != same(&line["out"]) {
            failures.push(format!("ts:   {}\nrust: {}", line["out"], ours));
        }
    }
    report("newTaskAlert", checked, failures);
}

/// An alert as the phone's pure functions take it: a notice or a planned alert, as JSON.
struct Loose {
    id: String,
    kind: AlertKind,
    title: AlertText,
    body: Option<AlertText>,
    target: Route,
    check_in: Option<AlertCheckIn>,
    urgent: bool,
}

impl Loose {
    fn read(value: &Value) -> Self {
        Self {
            id: value["id"].as_str().unwrap_or("").into(),
            kind: serde_json::from_value(value["kind"].clone()).unwrap_or(AlertKind::NewTask),
            title: serde_json::from_value(value["title"].clone()).unwrap_or(AlertText {
                key: String::new(),
                vars: None,
            }),
            body: serde_json::from_value(value["body"].clone()).unwrap_or(None),
            target: serde_json::from_value(value["target"].clone()).unwrap_or(Route::Home {}),
            check_in: serde_json::from_value(value["checkIn"].clone()).unwrap_or(None),
            urgent: value["urgent"] == true,
        }
    }
    fn alert(&self) -> PhoneAlert<'_> {
        PhoneAlert {
            id: &self.id,
            kind: self.kind,
            title: &self.title,
            body: self.body.as_ref(),
            target: &self.target,
            check_in: self.check_in.as_ref(),
            urgent: self.urgent,
        }
    }
}

fn message_json(message: &phone::Message) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("sequence_id".into(), json!(message.sequence_id));
    if let Some(title) = &message.title {
        out.insert("title".into(), json!(title));
    }
    out.insert("message".into(), json!(message.message));
    out.insert("priority".into(), json!(message.priority));
    if let Some(click) = &message.click {
        out.insert("click".into(), json!(click));
    }
    Value::Object(out)
}

#[test]
fn the_phones_messages_and_times_are_typescripts() {
    let Some(notes) = notes() else { return };
    let zone = LocalZone::default();
    let mut checked = 0;
    let mut failures = Vec::new();
    for line in notes.lines.iter().filter(|l| l["t"] == "phone") {
        let args: Vec<Value> = line["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| notes.value(h).cloned().unwrap_or(Value::Null))
            .collect();
        let quiet =
            |v: &Value| serde_json::from_value::<Option<QuietHours>>(v.clone()).unwrap_or(None);
        let ours = match line["fn"].as_str().unwrap() {
            "phoneMessage" => {
                let alert = Loose::read(&args[0]);
                let lang: Lang = serde_json::from_value(args[1].clone()).unwrap();
                let courses: Vec<Course> =
                    serde_json::from_value(args[2]["courses"].clone()).unwrap_or_default();
                let ahead = args[2]["ahead"] == true;
                message_json(&phone::phone_message(
                    &alert.alert(),
                    lang,
                    Wording::Desktop,
                    ahead,
                    &courses,
                ))
            }
            "phoneTime" => {
                let alert = Loose::read(&args[0]);
                let planned = PlannedAlert {
                    draft: AlertDraft {
                        id: alert.id.clone(),
                        kind: alert.kind,
                        source: edunex_core::models::SourceId::Edunex,
                        title: alert.title.clone(),
                        body: alert.body.clone(),
                        target: alert.target.clone(),
                        check_in: None,
                        urgent: alert.urgent.then_some(true),
                    },
                    at: args[0]["at"].as_f64().unwrap(),
                    until: args[0]["until"].as_f64().unwrap(),
                };
                json!(phone::phone_time(&zone, &planned, quiet(&args[1]).as_ref()))
            }
            "quietUntil" => json!(phone::quiet_until(
                &zone,
                args[0].as_f64().unwrap(),
                quiet(&args[1]).as_ref()
            )),
            "sequenceId" => json!(phone::sequence_id(args[0].as_str().unwrap())),
            "clickUrl" => {
                let target: Route = serde_json::from_value(args[0].clone()).unwrap();
                let courses: Vec<Course> =
                    serde_json::from_value(args[1].clone()).unwrap_or_default();
                json!(phone::click_url(&target, &courses))
            }
            _ => continue,
        };
        checked += 1;
        if same(&ours) != same(&line["out"]) {
            failures.push(format!(
                "{}({:?}):\n  ts:   {}\n  rust: {}",
                line["fn"], line["args"], line["out"], ours
            ));
        }
    }
    report("phone", checked, failures);
}

/// One alert center's noted life, done again in Rust.
#[test]
fn every_alert_center_raises_what_typescript_did() {
    let Some(notes) = notes() else { return };
    let mut traces: Vec<(String, Vec<&Value>)> = Vec::new();
    for line in notes
        .lines
        .iter()
        .filter(|l| matches!(l["t"].as_str(), Some("center" | "op" | "out")))
    {
        let trace = line["trace"].as_str().unwrap().to_string();
        match traces.iter_mut().find(|(t, _)| *t == trace) {
            Some((_, lines)) => lines.push(line),
            None => traces.push((trace, vec![line])),
        }
    }
    let mut checked = 0;
    let mut failures = Vec::new();
    'traces: for (trace, lines) in &traces {
        let Some(names) = lines
            .iter()
            .find(|l| l["t"] == "center")
            .map(|l| l["detectors"].clone())
        else {
            continue;
        };
        let mut detectors = Vec::new();
        for name in names.as_array().unwrap() {
            match detector(name.as_str().unwrap()) {
                Some(d) => detectors.push(d),
                None => continue 'traces,
            }
        }
        let storage = Arc::new(MemoryStorage::default());
        let mut center = AlertCenter::new(detectors, storage.clone(), LocalZone::default());
        let mut data = MemoryData::default();
        let mut settings: Option<Settings> = None;
        let mut loaded = false;
        let (mut ours, mut theirs) = (Vec::<Value>::new(), Vec::<Value>::new());
        let (mut our_upcoming, mut their_upcoming) = (None::<Value>, None::<Value>);
        let (mut our_history, mut their_history) = (None::<Value>, None::<Value>);
        for line in lines {
            match line["t"].as_str().unwrap() {
                "out" => match line["kind"].as_str().unwrap() {
                    "notice" => theirs.push(line["value"].clone()),
                    "upcoming" => their_upcoming = notes.value(&line["value"]).cloned(),
                    "set" => their_history = notes.value(&line["value"]).cloned(),
                    "remove" => their_history = None,
                    _ => {}
                },
                "op" => {
                    for (name, hash) in line["data"].as_object().unwrap() {
                        // The history is the center's own: TS writes it later, from a queue; Rust's effects are applied at once.
                        if name == "app.alerts" && loaded {
                            continue;
                        }
                        match notes.value(hash) {
                            Some(value) => data.values.insert(name.clone(), value.clone()),
                            None => data.values.remove(name),
                        };
                    }
                    for (name, at) in line["fetched"].as_object().unwrap() {
                        match at.as_f64() {
                            Some(at) => data.fetched.insert(name.clone(), at),
                            None => data.fetched.remove(name),
                        };
                    }
                    if line.get("settings").is_some() {
                        settings = Some(settings_of(notes, &line["settings"]));
                    }
                    let settings = settings
                        .clone()
                        .expect("settings are noted with the first op");
                    let at = Now {
                        data: &data,
                        settings: &settings,
                        now: line["now"].as_f64().unwrap(),
                    };
                    let effects = match line["op"].as_str().unwrap() {
                        "load" => {
                            if let Some(ledger) = line["ledger"].as_str() {
                                use edunex_engine::store::Storage;
                                storage.write("alerts/seen.json", ledger).unwrap();
                            }
                            center.load(&data);
                            loaded = true;
                            continue;
                        }
                        "start" => center.start(&at),
                        "stop" => {
                            center.stop();
                            continue;
                        }
                        "planNow" => center.plan_now(&at),
                        "flushNow" => center.flush_now(at.now),
                        "observe" => {
                            let value = notes.value(&line["value"]).cloned().unwrap_or(Value::Null);
                            center.observe(line["name"].as_str().unwrap(), &value, &at)
                        }
                        "removed" => {
                            center.observe_removed(line["name"].as_str().unwrap());
                            continue;
                        }
                        "touched" => {
                            center.touched(line["name"].as_str().unwrap());
                            continue;
                        }
                        "markRead" => center.mark_read(&at),
                        "reset" => center.reset(),
                        "timer" => center.tick(&at),
                        other => panic!("an op this test doesn't know: {other}"),
                    };
                    if effects.remove_history {
                        data.values.remove("app.alerts");
                        our_history = None;
                    }
                    if let Some(history) = &effects.history {
                        let value = plain(history);
                        data.values.insert("app.alerts".into(), value.clone());
                        our_history = Some(value);
                    }
                    ours.extend(effects.notices.iter().map(plain));
                    if let Some(upcoming) = &effects.upcoming {
                        our_upcoming = Some(plain(upcoming));
                    }
                }
                _ => {}
            }
        }
        checked += 1;
        let differs =
            |a: &Option<Value>, b: &Option<Value>| a.as_ref().map(same) != b.as_ref().map(same);
        let our_notices = Value::Array(ours);
        let their_notices = Value::Array(theirs);
        if same(&our_notices) != same(&their_notices) {
            failures.push(format!(
                "{trace}: notices\n  ts:   {their_notices}\n  rust: {our_notices}"
            ));
        } else if differs(&our_upcoming, &their_upcoming) {
            failures.push(format!(
                "{trace}: the last plan handed on\n  ts:   {}\n  rust: {}",
                their_upcoming.unwrap_or_default(),
                our_upcoming.unwrap_or_default()
            ));
        } else if differs(&our_history, &their_history) {
            failures.push(format!(
                "{trace}: the history\n  ts:   {}\n  rust: {}",
                their_history.unwrap_or_default(),
                our_history.unwrap_or_default()
            ));
        }
    }
    assert!(checked > 10, "alert centers were noted ({checked})");
    report("alert centers", checked, failures);
}
