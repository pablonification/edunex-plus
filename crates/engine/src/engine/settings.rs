//! The Student's choices (`Settings` and `DEFAULT_SETTINGS` in `src/core/models/base.ts`, `loadSettings` in
//! `engine.ts`): each field checked as zod checks it, so settings saved by any version load, one field that
//! no longer fits falling back to its default alone.

use edunex_core::models::Settings;
use serde_json::{Map, Value, json};

/// `DEFAULT_SETTINGS`, as JSON in its field order.
pub fn default_json() -> Map<String, Value> {
    let Value::Object(map) = json!({
        "theme": "system",
        "lang": "en",
        "mutedAlerts": [],
        "closeToTray": true,
        "trayExplained": false,
        "deadlineReminders": [48, 24, 3],
        "classSoonAlerts": false,
        "phoneQuietHours": { "start": 22, "end": 6 },
        "attendanceTarget": 80,
        "attendanceTargets": {},
        "budgetExplained": false,
        "needsAhead": 7,
        "hideGrades": false,
        "openWith": {},
        "autoUpdate": true,
        "firstScanDone": false,
        "guideDone": false,
        "reportSending": "ask",
        "reportAsked": false,
        "usageData": true,
    }) else {
        unreachable!()
    };
    map
}

pub fn defaults() -> Settings {
    serde_json::from_value(Value::Object(default_json())).expect("the defaults fit")
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn whole_in(value: &Value, min: i64, max: i64) -> bool {
    value
        .as_f64()
        .is_some_and(|n| n.fract() == 0.0 && n >= min as f64 && n <= max as f64)
}

fn one_of(value: &Value, allowed: &[f64]) -> bool {
    value.as_f64().is_some_and(|n| allowed.contains(&n))
}

/// A field's value as zod's Settings schema keeps it (unknown keys of an object dropped), or None when it
/// doesn't fit. `optional`: may be left out (it's then None as well, and the caller keeps the default).
fn field(key: &str, value: &Value) -> Option<Value> {
    let ok = match key {
        "theme" => matches!(value.as_str(), Some("system" | "light" | "dark")),
        "lang" => matches!(value.as_str(), Some("id" | "en")),
        "mutedAlerts" => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        "closeToTray" | "trayExplained" | "classSoonAlerts" | "autoUpdate" | "firstScanDone"
        | "budgetExplained" | "hideGrades" | "guideDone" | "reportAsked" | "usageData" => {
            value.is_boolean()
        }
        "deadlineReminders" => value
            .as_array()
            .is_some_and(|items| items.iter().all(|i| one_of(i, &[48.0, 24.0, 3.0, 1.0]))),
        "phoneQuietHours" => {
            if value.is_null() {
                return Some(Value::Null);
            }
            let (Some(start), Some(end)) = (value.get("start"), value.get("end")) else {
                return None;
            };
            if !whole_in(start, 0, 23) || !whole_in(end, 0, 23) || start.as_f64() == end.as_f64() {
                return None;
            }
            return Some(json!({ "start": as_whole(start), "end": as_whole(end) }));
        }
        "attendanceTarget" => whole_in(value, 50, 100),
        "attendanceTargets" => value.as_object().is_some_and(|targets| {
            targets
                .iter()
                .all(|(code, t)| (1..=32).contains(&utf16_len(code)) && whole_in(t, 50, 100))
        }),
        "needsAhead" => one_of(value, &[3.0, 7.0, 14.0]),
        "openWith" => value.as_object().is_some_and(|apps| {
            apps.iter().all(|(ext, app)| {
                utf16_len(ext) <= 16 && app.as_str().is_some_and(|a| utf16_len(a) <= 1000)
            })
        }),
        "reportSending" => matches!(value.as_str(), Some("auto" | "ask" | "never")),
        _ => false,
    };
    ok.then(|| as_whole(value))
}

/// Whole numbers as integers at any depth (a hand-edited `80.0` is still 80), as JS has no other kind.
fn as_whole(value: &Value) -> Value {
    match value {
        Value::Number(n)
            if !n.is_i64()
                && n.as_f64()
                    .is_some_and(|f| f.fract() == 0.0 && f.abs() < 9e15) =>
        {
            Value::from(n.as_f64().unwrap_or_default() as i64)
        }
        Value::Array(items) => Value::Array(items.iter().map(as_whole).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), as_whole(v))).collect())
        }
        other => other.clone(),
    }
}

fn to_settings(map: Map<String, Value>) -> Settings {
    serde_json::from_value(Value::Object(map)).expect("every field checked")
}

/// `loadSettings`: settings saved by any version. Saved before the guide, a Student whose first-run scan was
/// done already knows the app, so it isn't offered.
pub fn load(saved: &Value) -> Settings {
    let empty = Map::new();
    let fields = saved.as_object().unwrap_or(&empty);
    let mut out = default_json();
    out.insert(
        "guideDone".into(),
        Value::Bool(fields.get("firstScanDone") == Some(&Value::Bool(true))),
    );
    for (key, default) in out.iter_mut() {
        if let Some(value) = fields.get(key).and_then(|v| field(key, v)) {
            *default = value;
        }
    }
    to_settings(out)
}

/// `Settings.parse({ ...settings, ...patch })`: the whole patch applies, or nothing does (a field that
/// doesn't fit says which).
pub fn apply(current: &Settings, patch: &Map<String, Value>) -> Result<Settings, String> {
    let Value::Object(mut out) = serde_json::to_value(current).expect("settings") else {
        unreachable!()
    };
    for (key, value) in patch {
        if !default_json().contains_key(key) {
            continue;
        }
        let kept = field(key, value).ok_or_else(|| format!("{key} doesn't fit"))?;
        out.insert(key.clone(), kept);
    }
    Ok(to_settings(out))
}

/// `reportSendingOf`: "ask" until the Student says otherwise.
pub fn report_sending(settings: &Settings) -> edunex_core::models::ReportSending {
    settings
        .report_sending
        .unwrap_or(edunex_core::models::ReportSending::Ask)
}

/// `usageDataOf`: on until the Student turns it off.
pub fn usage_data(settings: &Settings) -> bool {
    settings.usage_data.unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json_of(settings: &Settings) -> Value {
        serde_json::to_value(settings).unwrap()
    }

    #[test]
    fn saved_before_newer_fields_they_take_their_defaults() {
        let loaded = json_of(&load(&json!({ "theme": "dark", "lang": "id" })));
        assert_eq!(loaded["theme"], "dark");
        assert_eq!(loaded["attendanceTargets"], json!({}));
        assert_eq!(loaded["deadlineReminders"], json!([48, 24, 3]));
        assert_eq!(loaded["classSoonAlerts"], false);
        assert_eq!(loaded["needsAhead"], 7);
        assert_eq!(loaded["phoneQuietHours"], json!({ "start": 22, "end": 6 }));
    }

    #[test]
    fn one_value_that_doesnt_fit_falls_back_alone() {
        let loaded = json_of(&load(&json!({
            "theme": "dark", "lang": "id", "attendanceTarget": 120, "deadlineReminders": [48, 5],
            "needsAhead": 14, "phoneQuietHours": { "start": 3, "end": 3 }, "attendanceTargets": { "PL3002": 75 },
        })));
        assert_eq!(loaded["theme"], "dark");
        assert_eq!(loaded["attendanceTarget"], 80);
        assert_eq!(loaded["deadlineReminders"], json!([48, 24, 3]));
        assert_eq!(loaded["needsAhead"], 14);
        assert_eq!(loaded["phoneQuietHours"], json!({ "start": 22, "end": 6 }));
        assert_eq!(loaded["attendanceTargets"], json!({ "PL3002": 75 }));
        let off = json_of(&load(
            &json!({ "phoneQuietHours": null, "deadlineReminders": [] }),
        ));
        assert_eq!(off["phoneQuietHours"], Value::Null);
        assert_eq!(off["deadlineReminders"], json!([]));
    }

    #[test]
    fn saved_before_the_guide_a_student_past_the_first_scan_isnt_offered_it() {
        assert_eq!(
            json_of(&load(&json!({ "firstScanDone": true })))["guideDone"],
            true
        );
        assert_eq!(
            json_of(&load(&json!({ "firstScanDone": false })))["guideDone"],
            false
        );
        assert_eq!(
            json_of(&load(&json!({ "firstScanDone": true, "guideDone": false })))["guideDone"],
            false
        );
    }

    #[test]
    fn a_patch_that_doesnt_fit_is_refused_whole() {
        let current = defaults();
        let patch = json!({ "attendanceTarget": 40, "theme": "dark" });
        assert!(apply(&current, patch.as_object().unwrap()).is_err());
        let patch = json!({ "attendanceTarget": 75, "lang": "id", "nonsense": 1 });
        let next = json_of(&apply(&current, patch.as_object().unwrap()).unwrap());
        assert_eq!(next["attendanceTarget"], 75);
        assert!(next.get("nonsense").is_none());
    }

    #[test]
    fn the_defaults_are_ts_defaults_as_json() {
        assert_eq!(
            edunex_core::json::to_string(&defaults()).unwrap(),
            r#"{"theme":"system","lang":"en","mutedAlerts":[],"closeToTray":true,"trayExplained":false,"deadlineReminders":[48,24,3],"classSoonAlerts":false,"phoneQuietHours":{"start":22,"end":6},"attendanceTarget":80,"attendanceTargets":{},"budgetExplained":false,"needsAhead":7,"hideGrades":false,"openWith":{},"autoUpdate":true,"firstScanDone":false,"guideDone":false,"reportSending":"ask","reportAsked":false,"usageData":true}"#
        );
    }
}
