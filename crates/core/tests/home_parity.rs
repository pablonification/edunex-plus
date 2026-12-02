//! Beranda's reasoning in Rust against the TypeScript core's (`src/core/needs.ts`, `home-world.ts`), two ways:
//!
//! - **The TS tests' own calls.** `home_parity_setup.ts` notes every call the TS tests make to Beranda's reasoning
//!   (the world, and what it answered) while they run; each is worked out again here and must come out the same.
//! - **The pretend world.** `home_parity_scenarios.mjs` syncs the pretend Edunex, SIX and ITB with the real engine in
//!   each demo scenario and reasons about each snapshot at several moments of the week; here the same datasets go
//!   through `home_world::snapshot_home_world` and the reasoning, and every answer must be the same.
//!
//! The notes are made again when the TS sources or tests are newer (`HOME_PARITY_CALLS` / `HOME_PARITY_SCENARIOS`
//! point at notes already made). Without Node and the repo's `node_modules`, these tests say so and pass.

use edunex_core::course_colors::{resolve_course_colors, with_legacy};
use edunex_core::dates::Zone;
use edunex_core::home_world::{Datasets, snapshot_home_world, snapshot_term_courses};
use edunex_core::models::{Alert, CourseColors, SourceStatus};
use edunex_core::needs::{self, HomeWorld, json};
use serde_json::{Number, Value};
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
        .filter_map(|e| newest_in(&e.ok()?.path()))
        .max()
}

/// `out`, made again by `make` when any of `inputs` is newer; None without Node's packages.
fn noted(
    env: &str,
    name: &str,
    inputs: &[&str],
    make: impl FnOnce(&Path) -> bool,
) -> Option<PathBuf> {
    if let Ok(path) = std::env::var(env) {
        return Some(PathBuf::from(path));
    }
    let root = root();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let newest = inputs.iter().filter_map(|p| newest_in(&root.join(p))).max();
    let made = std::fs::metadata(&out).and_then(|m| m.modified()).ok();
    if made.is_some() && newest <= made {
        return Some(out);
    }
    if !root.join("node_modules/vitest").exists() {
        eprintln!("home_parity: no node_modules; Beranda isn't compared with TypeScript");
        return None;
    }
    let _ = std::fs::remove_file(&out);
    eprintln!("home_parity: noting what the TypeScript core says ({name}, minutes)…");
    if !make(&out) || !out.exists() {
        eprintln!("home_parity: node didn't finish; Beranda isn't compared with TypeScript");
        return None;
    }
    Some(out)
}

const INPUTS: [&str; 6] = [
    "src/core",
    "src/app",
    "test/engine",
    "test/pretend",
    "test/app",
    "crates/core/tests",
];

fn calls() -> Option<&'static Vec<Value>> {
    static CALLS: OnceLock<Option<Vec<Value>>> = OnceLock::new();
    CALLS
        .get_or_init(|| {
            let out = noted(
                "HOME_PARITY_CALLS",
                "home-parity-calls.jsonl",
                &INPUTS,
                |out| {
                    let npx = std::env::var("NPX").unwrap_or_else(|_| "npx".into());
                    Command::new(npx)
                        .args([
                            "vitest",
                            "run",
                            "--config",
                            "crates/core/tests/home_parity.vitest.mts",
                        ])
                        .env("HOME_PARITY_OUT", out)
                        .current_dir(root())
                        .status()
                        .is_ok()
                },
            )?;
            let text = std::fs::read_to_string(out).ok()?;
            Some(
                text.lines()
                    .filter_map(|l| serde_json::from_str(l).ok())
                    .collect(),
            )
        })
        .as_ref()
}

fn scenarios() -> Option<&'static Value> {
    static SCENARIOS: OnceLock<Option<Value>> = OnceLock::new();
    SCENARIOS
        .get_or_init(|| {
            let out = noted(
                "HOME_PARITY_SCENARIOS",
                "home-parity-scenarios.json",
                &INPUTS,
                |out| {
                    let node = std::env::var("NODE").unwrap_or_else(|_| "node".into());
                    Command::new(node)
                        .arg("crates/core/tests/home_parity_scenarios.mjs")
                        .arg(out)
                        .current_dir(root())
                        .status()
                        .is_ok_and(|s| s.success())
                },
            )?;
            serde_json::from_str(&std::fs::read_to_string(out).ok()?).ok()
        })
        .as_ref()
}

/// Every number as a double (JSON from TS and from serde write 3 and 3.0 apart); `nulls`: null as absent.
fn plain(value: &Value, nulls: bool) -> Value {
    match value {
        Value::Number(n) => n
            .as_f64()
            .and_then(Number::from_f64)
            .map_or(Value::Null, Value::Number),
        Value::Array(items) => Value::Array(items.iter().map(|v| plain(v, nulls)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, v)| !(nulls && v.is_null()))
                .map(|(k, v)| (k.clone(), plain(v, nulls)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Where two values differ, as paths ("$.classes[0].moved: null ≠ {…}").
fn differences(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                differences(
                    &format!("{path}.{key}"),
                    x.get(key).unwrap_or(&Value::Null),
                    y.get(key).unwrap_or(&Value::Null),
                    out,
                );
                if x.contains_key(key) != y.contains_key(key)
                    && out
                        .last()
                        .is_none_or(|l| !l.starts_with(&format!("{path}.{key}")))
                {
                    out.push(format!("{path}.{key}: present in only one"));
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (a, b)) in x.iter().zip(y).enumerate() {
                differences(&format!("{path}[{i}]"), a, b, out);
            }
        }
        _ if a != b => {
            let short = |v: &Value| {
                let s = v.to_string();
                if s.len() > 160 {
                    format!("{}…", &s[..160])
                } else {
                    s
                }
            };
            out.push(format!("{path}: rust {} ≠ ts {}", short(a), short(b)));
        }
        _ => {}
    }
}

fn compare(what: &str, rust: &Value, ts: &Value, nulls: bool, failures: &mut Vec<String>) {
    let (rust, ts) = (plain(rust, nulls), plain(ts, nulls));
    if rust != ts {
        let mut diffs = Vec::new();
        differences("$", &rust, &ts, &mut diffs);
        failures.push(format!(
            "{what}:\n    {}",
            diffs.into_iter().take(8).collect::<Vec<_>>().join("\n    ")
        ));
    }
}

fn needs_json(needs: &[needs::Need]) -> Value {
    Value::Array(needs.iter().map(json::need).collect())
}

/// A few TS tests build a calendar event or a KRS by hand, leaving out fields the engine always writes (an event's
/// id, whether it's all day; the KRS's advisor and SKS): filled with their empty values, which nothing here reads.
fn filled(world: &Value) -> Value {
    let mut world = world.clone();
    // `get_mut`, never `world["calendar"]` on a world without one: indexing would add it as null.
    let events = world
        .get_mut("calendar")
        .and_then(|c| c.get_mut("events"))
        .and_then(Value::as_array_mut);
    for event in events.into_iter().flatten() {
        for (key, empty) in [("id", Value::from("")), ("allDay", Value::from(false))] {
            if event.get(key).is_none() {
                event[key] = empty;
            }
        }
    }
    if let Some(krs) = world.get_mut("krs").and_then(Value::as_object_mut) {
        for key in ["advisor", "maxSks", "ukt", "sks", "change"] {
            krs.entry(key).or_insert(Value::Null);
        }
    }
    world
}

/// What Rust answers for one noted call.
fn answer(call: &Value) -> Result<Value, String> {
    let mut world: HomeWorld =
        serde_json::from_value(filled(&call["world"])).map_err(|e| format!("world: {e}"))?;
    world.zone = Zone::wib();
    let context = needs::home_context(world);
    let card = || needs::now_card(&context);
    let history = || -> Result<Vec<Alert>, String> {
        serde_json::from_value(call["history"].clone()).map_err(|e| format!("history: {e}"))
    };
    Ok(match call["fn"].as_str().unwrap_or_default() {
        "health" => json::health_map(&context),
        "nowCard" => card().as_ref().map_or(Value::Null, json::now_card),
        "todayPlan" => json::today_plan(&needs::today_plan(&context)),
        "needsRange" => json::needs_range(&needs::needs_range(&context)),
        "needsYou" => needs_json(&needs::needs_you(&context, &needs::PROVIDERS)),
        "attention" => {
            let card = if call["card"] == "own" { card() } else { None };
            needs_json(&needs::attention(
                &context,
                card.as_ref(),
                &needs::today_plan(&context),
            ))
        }
        "attentionWithToday" => {
            let card = if call["card"] == "own" { card() } else { None };
            needs_json(&needs::attention_with_today(&context, card.as_ref()))
        }
        // TS gives drafts here, not yet ranked: no `rank` to compare.
        "dueItems" => drafts_json(&needs::due_items(&context, &needs::today_plan(&context))),
        "recentChanges" => {
            serde_json::to_value(needs::recent_changes(&context, &history()?)).unwrap_or_default()
        }
        "alertFeed" => {
            serde_json::to_value(needs::alert_feed(&context, &history()?)).unwrap_or_default()
        }
        other => return Err(format!("unknown call {other}")),
    })
}

#[test]
fn beranda_answers_as_the_ts_tests_saw_it() {
    let Some(calls) = calls() else { return };
    let mut failures = Vec::new();
    let mut unread = Vec::new();
    let mut by_fn = std::collections::BTreeMap::<String, usize>::new();
    for (i, call) in calls.iter().enumerate() {
        let name = call["fn"].as_str().unwrap_or_default();
        match answer(call) {
            Ok(rust) => {
                *by_fn.entry(name.to_string()).or_default() += 1;
                compare(
                    &format!("call {i} {name}"),
                    &rust,
                    &call["result"],
                    false,
                    &mut failures,
                );
            }
            Err(why) => unread.push(format!("call {i} {name}: {why}")),
        }
    }
    eprintln!(
        "home_parity: {} calls compared {by_fn:?}; {} not readable",
        calls.len() - unread.len(),
        unread.len()
    );
    assert!(
        unread.is_empty(),
        "calls Rust couldn't read:\n{}",
        unread
            .iter()
            .take(10)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
    assert!(!calls.is_empty(), "the TS tests made no calls");
    assert!(
        failures.is_empty(),
        "{} of {} calls differ:\n{}",
        failures.len(),
        calls.len(),
        failures
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn beranda_reasons_as_ts_does_on_the_pretend_world() {
    let Some(all) = scenarios() else { return };
    let mut failures = Vec::new();
    let mut compared = 0;
    for scenario in all["scenarios"].as_array().into_iter().flatten() {
        let name = scenario["name"].as_str().unwrap_or_default();
        let sets = scenario["datasets"].as_array().cloned().unwrap_or_default();
        let value = |n: &str| sets.iter().find(|d| d["name"] == n).map(|d| &d["value"]);
        let statuses: Vec<SourceStatus> =
            serde_json::from_value(scenario["statuses"].clone()).expect("statuses");
        let read_at = sets
            .iter()
            .find(|d| d["name"] == "six.courses")
            .and_then(|d| d["fetchedAt"].as_f64());
        let data = Datasets {
            value: &value,
            statuses: &statuses,
            settings: &scenario["settings"],
            six_courses_read_at: read_at.unwrap_or(0.0),
        };
        let courses = snapshot_term_courses(&data);
        let courses_json = courses.as_ref().map_or(Value::Null, |c| {
            Value::Array(c.iter().map(|c| c.to_json()).collect())
        });
        compare(
            &format!("{name} termCourses"),
            &courses_json,
            &scenario["termCourses"],
            false,
            &mut failures,
        );
        let codes: Vec<String> = courses.iter().flatten().map(|c| c.code.clone()).collect();
        let saved: Option<CourseColors> =
            value("local.courseColors").and_then(|v| serde_json::from_value(v.clone()).ok());
        let colors = resolve_course_colors(&codes, Some(&with_legacy(&codes, saved.as_ref())));
        let colors_json: serde_json::Map<String, Value> = colors
            .colors
            .iter()
            .map(|(c, v)| (c.clone(), Value::from(v.id)))
            .collect();
        compare(
            &format!("{name} courseColors"),
            &Value::Object(colors_json),
            &scenario["courseColors"],
            false,
            &mut failures,
        );
        for moment in scenario["moments"].as_array().into_iter().flatten() {
            let now = moment["now"].as_f64().expect("now");
            let at = format!("{name} @{now}");
            let world = snapshot_home_world(&data, now, Zone::wib());
            let Some(world) = world else {
                if !moment["world"].is_null() {
                    failures.push(format!("{at}: Rust has no world, TS has one"));
                }
                continue;
            };
            compare(
                &format!("{at} world"),
                &serde_json::to_value(&world).unwrap_or_default(),
                &moment["world"],
                true,
                &mut failures,
            );
            let context = needs::home_context(world);
            let card = needs::now_card(&context);
            let plan = needs::today_plan(&context);
            compare(
                &format!("{at} health"),
                &json::health_map(&context),
                &moment["health"],
                false,
                &mut failures,
            );
            compare(
                &format!("{at} nowCard"),
                &card.as_ref().map_or(Value::Null, json::now_card),
                &moment["nowCard"],
                false,
                &mut failures,
            );
            compare(
                &format!("{at} todayPlan"),
                &json::today_plan(&plan),
                &moment["todayPlan"],
                false,
                &mut failures,
            );
            compare(
                &format!("{at} attention"),
                &needs_json(&needs::attention(&context, card.as_ref(), &plan)),
                &moment["attention"],
                false,
                &mut failures,
            );
            compare(
                &format!("{at} dueItems"),
                &drafts_json(&needs::due_items(&context, &plan)),
                &moment["dueItems"],
                false,
                &mut failures,
            );
            compare(
                &format!("{at} needsRange"),
                &json::needs_range(&needs::needs_range(&context)),
                &moment["needsRange"],
                false,
                &mut failures,
            );
            compare(
                &format!("{at} changes"),
                &serde_json::to_value(needs::recent_changes(&context, &[])).unwrap_or_default(),
                &moment["changes"],
                false,
                &mut failures,
            );
            compared += 1;
        }
    }
    eprintln!("home_parity: {compared} moments of the pretend world compared");
    assert!(compared > 0, "no scenario was compared");
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Needs as TS's drafts are (`NeedDraft`): the same, without the rank they get once ranked.
fn drafts_json(needs: &[needs::Need]) -> Value {
    let mut out = needs_json(needs);
    if let Value::Array(items) = &mut out {
        for item in items {
            if let Value::Object(map) = item {
                map.remove("rank");
            }
        }
    }
    out
}
