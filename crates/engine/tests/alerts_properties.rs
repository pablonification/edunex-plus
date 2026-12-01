//! Properties of the alerts that hold whatever the data: never twice, the first sync silent, a burst grouped
//! into one notice per kind, urgent alerts alone, quiet hours never holding Presence back. The fix history has no
//! behavioural alert fix (`git log … | grep fix(alerts|presence|…)` finds only screen and report fixes; see the
//! hand-back), so these hold the center's own rules.

use edunex_core::models::{AlertKind, QuietHours, Route, Settings, SourceId};
use edunex_engine::alerts::center::{AlertCenter, GROUP_WINDOW, HEARTBEAT, Now};
use edunex_engine::alerts::phone::{phone_time, quiet_until, sequence_id};
use edunex_engine::alerts::{
    AlertDraft, DETECTORS, LocalZone, MemoryData, PlannedAlert, new_task_alert,
};
use edunex_engine::store::MemoryStorage;
use proptest::prelude::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::sync::Arc;

const HOUR: f64 = 3_600_000.0;
/// 2026-10-08T08:00:00+07:00
const T0: f64 = 1_791_334_800_000.0;

fn settings() -> Settings {
    serde_json::from_value(json!({
        "theme": "system", "lang": "id", "mutedAlerts": [], "closeToTray": true, "trayExplained": false,
        "deadlineReminders": [48, 24, 3], "classSoonAlerts": false, "phoneQuietHours": { "start": 22, "end": 6 },
        "attendanceTarget": 80, "attendanceTargets": {}, "needsAhead": 7, "openWith": {}, "autoUpdate": true,
        "firstScanDone": false
    }))
    .unwrap()
}

fn task(id: u32, due: f64, opens: Option<f64>) -> Value {
    json!({
        "id": id, "courseCode": "II4091", "courseId": 95326, "moduleId": null, "title": format!("Tugas {id}"),
        "status": "not_started", "opensAt": opens, "dueAt": due, "score": null, "module": null, "kind": "task",
        "instructions": "", "files": [], "fileRequired": false, "lateAllowed": false, "closed": false,
        "answer": null, "postedAt": null, "editedAt": null
    })
}

/// A center over these datasets, started, its first sync taken in.
fn started(data: &mut MemoryData, tasks: Vec<Value>, now: f64) -> AlertCenter {
    let mut center = AlertCenter::new(
        DETECTORS.iter().collect(),
        Arc::new(MemoryStorage::default()),
        LocalZone::default(),
    );
    let s = settings();
    data.values
        .insert("edunex.tasks".into(), Value::Array(tasks.clone()));
    center.load(data);
    center.start(&Now {
        data,
        settings: &s,
        now,
    });
    center
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Whatever arrives, and however often the same Tasks come back, no alert id is shown twice; the Tasks there
    /// at the first sync are never shown at all.
    #[test]
    fn nothing_alerts_twice_and_the_first_sync_is_silent(
        first in prop::collection::btree_set(1u32..60, 0..8),
        later in prop::collection::vec(prop::collection::btree_set(1u32..60, 0..10), 1..6),
    ) {
        let s = settings();
        let mut data = MemoryData::default();
        let due = T0 + 30.0 * HOUR;
        let tasks = |ids: &std::collections::BTreeSet<u32>| ids.iter().map(|id| task(*id, due, None)).collect::<Vec<_>>();
        // Signed in: the store's first value of the Tasks arrives after the center started (the baseline).
        let mut center = started(&mut data, vec![], T0);
        data.values.remove("edunex.tasks");
        center.observe_removed("edunex.tasks");
        let mut shown: Vec<String> = Vec::new();
        let mut now = T0;
        let baseline = Value::Array(tasks(&first));
        data.values.insert("edunex.tasks".into(), baseline.clone());
        let effects = center.observe("edunex.tasks", &baseline, &Now { data: &data, settings: &s, now });
        shown.extend(effects.notices.iter().flat_map(|n| n.ids.clone()));
        for ids in &later {
            now += 10.0 * 60_000.0;
            let value = Value::Array(tasks(ids));
            data.values.insert("edunex.tasks".into(), value.clone());
            let effects = center.observe("edunex.tasks", &value, &Now { data: &data, settings: &s, now });
            shown.extend(effects.notices.iter().flat_map(|n| n.ids.clone()));
            now += GROUP_WINDOW;
            let effects = center.tick(&Now { data: &data, settings: &s, now });
            shown.extend(effects.notices.iter().flat_map(|n| n.ids.clone()));
        }
        let unique: HashSet<&String> = shown.iter().collect();
        prop_assert_eq!(unique.len(), shown.len(), "shown twice: {:?}", shown);
        for id in &first {
            let first_id = format!("task.new:{id}");
            prop_assert!(!shown.contains(&first_id), "{} was shown", first_id);
        }
    }

    /// A burst of new Tasks within the group window is one notice per kind, covering them all.
    #[test]
    fn a_burst_is_one_notice(n in 2u32..12) {
        let s = settings();
        let mut data = MemoryData::default();
        let mut center = started(&mut data, vec![], T0);
        let due = T0 + 100.0 * HOUR;
        let value = Value::Array((1..=n).map(|id| task(id, due, None)).collect());
        data.values.insert("edunex.tasks".into(), value.clone());
        let now = T0 + 60_000.0;
        let quiet = center.observe("edunex.tasks", &value, &Now { data: &data, settings: &s, now });
        prop_assert!(quiet.notices.is_empty());
        // In the history at once; on screen once the group window ends.
        prop_assert_eq!(quiet.history.unwrap().items.len(), n as usize);
        let effects = center.tick(&Now { data: &data, settings: &s, now: now + GROUP_WINDOW });
        prop_assert_eq!(effects.notices.len(), 1);
        prop_assert_eq!(effects.notices[0].count, n as usize);
        prop_assert_eq!(&effects.notices[0].target, &Route::Tasks { show: None });
    }

    /// A Task whose whole window is 12 hours or less is told at once, alone; a longer one waits to be grouped.
    #[test]
    fn a_short_window_task_is_urgent_to_the_millisecond(window in 1.0f64..(24.0 * HOUR), opens_later in 0.0f64..HOUR) {
        let now = T0;
        let opens = now + opens_later;
        let t: edunex_core::models::Task = serde_json::from_value(task(7, opens + window, Some(opens))).unwrap();
        let alert = new_task_alert(&LocalZone::default(), &t, now);
        prop_assert_eq!(alert.is_urgent(), window <= 12.0 * HOUR);
    }

    /// Quiet hours never hold back Presence, a class about to start, or anything urgent; what they move, they
    /// move to when they end, and only while it still matters then.
    #[test]
    fn quiet_hours_hold_only_what_can_wait(at in 0.0f64..(48.0 * HOUR), until_after in 1.0f64..(24.0 * HOUR), kind in 0usize..4, urgent in any::<bool>()) {
        let zone = LocalZone::default();
        let quiet = QuietHours { start: 22, end: 6 };
        let kinds = [AlertKind::PresenceOpen, AlertKind::ClassSoon, AlertKind::Deadline, AlertKind::NewTask];
        let at = T0 + at;
        let planned = PlannedAlert {
            draft: AlertDraft {
                id: "x".into(), kind: kinds[kind], source: SourceId::Edunex,
                title: edunex_core::models::AlertText { key: "alert.plain".into(), vars: None }, body: None,
                target: Route::Home {}, check_in: None, urgent: urgent.then_some(true),
            },
            at,
            until: at + until_after,
        };
        let when = phone_time(&zone, &planned, Some(&quiet));
        if urgent || kind < 2 {
            prop_assert_eq!(when, at);
        } else if when != at {
            prop_assert_eq!(Some(when), quiet_until(&zone, at, Some(&quiet)));
            prop_assert!(when < planned.until);
        }
    }

    /// A booking's sequence id is one ntfy takes, and the same for the same alert.
    #[test]
    fn sequence_ids_are_ntfys_names(id in ".{0,200}") {
        let seq = sequence_id(&id);
        prop_assert_eq!(seq.len(), 25);
        prop_assert!(seq.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        prop_assert_eq!(seq, sequence_id(&id));
    }
}

#[test]
fn the_heartbeat_keeps_the_plan_checked() {
    let mut data = MemoryData::default();
    let center = started(&mut data, vec![], T0);
    assert_eq!(center.next_wake(), Some(T0 + HEARTBEAT));
}
