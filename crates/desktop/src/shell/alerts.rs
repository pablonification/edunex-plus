//! The bell in the top bar (src/app/shell/alerts.tsx): the one history of everything the app noticed. What the
//! engine raised (`app.alerts`) joined with what the data itself shows changed (`alertFeed`), newest first,
//! grouped Hari ini / Kemarin / Minggu ini / Sebelumnya. Opening it clears the badge; the dots stay until
//! "Tandai semua dibaca". Nothing is ever marked in Edunex.

use super::world::{ShellWorld, Words};
use edunex_core::models::{Alert, AlertKind, AlertText, AlertTextVarsValue, SourceId, SourceState};
use edunex_engine::alerts::translate_text;
use std::collections::{BTreeMap, HashSet};

/// The bell: its name for a screen reader and the count on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bell {
    pub label: String,
    /// "" with nothing unread; "99+" past 99.
    pub badge: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlertRow {
    pub id: String,
    /// The kind's icon file under `icons/shell/` (`KIND_ICON`).
    pub icon: &'static str,
    /// About time running out: amber.
    pub pressing: bool,
    pub course: Option<String>,
    pub title: String,
    pub body: String,
    pub when: String,
    pub unread: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlertGroup {
    pub label: String,
    pub rows: Vec<AlertRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlertsPanel {
    pub title: String,
    pub mark_all: Option<String>,
    pub groups: Vec<AlertGroup>,
    pub empty_title: String,
    pub empty_hint: String,
    pub footnote: String,
    pub settings: String,
}

pub fn kind_icon(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::NewTask => "list-checks",
        AlertKind::NewMaterial => "file-text",
        AlertKind::Deadline => "clock",
        AlertKind::PresenceOpen | AlertKind::PresenceClosing => "hand",
        AlertKind::TaskEdited => "pen-line",
        AlertKind::TaskHandedBack => "handed-back",
        AlertKind::TaskComment => "chat",
        AlertKind::ScheduleChanged | AlertKind::Academic => "calendar-clock",
        AlertKind::Meeting => "megaphone",
        AlertKind::AttendanceRisk => "alert-triangle",
        AlertKind::Exam => "graduation-cap",
        AlertKind::Grade => "star",
        AlertKind::Krs => "shield-check",
        AlertKind::Bill => "wallet",
        AlertKind::ClassSoon => "map-pin",
    }
}

fn pressing(kind: AlertKind) -> bool {
    matches!(
        kind,
        AlertKind::Deadline
            | AlertKind::PresenceOpen
            | AlertKind::PresenceClosing
            | AlertKind::AttendanceRisk
    )
}

/// What's unread on the bell: raised after it was last opened.
pub fn unread_count(world: &ShellWorld) -> usize {
    let Some(history) = &world.alerts else {
        return 0;
    };
    history
        .items
        .iter()
        .filter(|a| a.at > history.read_at)
        .count()
}

pub fn bell(world: &ShellWorld, w: &Words) -> Bell {
    let unread = unread_count(world);
    Bell {
        label: if unread > 0 {
            w.tv(
                "alerts.open",
                &[("count", edunex_core::strings::Var::Num(unread as f64))],
            )
        } else {
            w.t("alerts.title")
        },
        badge: match unread {
            0 => String::new(),
            n if n > 99 => "99+".into(),
            n => n.to_string(),
        },
    }
}

/// `alertFeed`: what was raised, then what the data shows (only once it's happened), newest first, each once.
pub fn feed(world: &ShellWorld) -> Vec<Alert> {
    let history = world
        .alerts
        .as_ref()
        .map(|h| h.items.as_slice())
        .unwrap_or(&[]);
    let mut seen = HashSet::new();
    let mut out: Vec<Alert> = Vec::new();
    let raised = history.iter().map(|a| (a, true));
    let derived = world.changes.iter().map(|a| (a, a.at <= world.now));
    for (item, due) in raised.chain(derived) {
        if !due || !seen.insert(item.id.clone()) {
            continue;
        }
        out.push(item.clone());
    }
    out.sort_by(|a, b| {
        b.at.partial_cmp(&a.at)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// A grade alert's words with no grade in them (src/core/hide-grades.ts `withoutGrades`).
fn without_grades(alert: &Alert) -> (AlertText, Option<AlertText>) {
    let key = alert.title.key.as_str();
    if key != "alert.grade.new" && key != "alert.grade.changed" {
        return (alert.title.clone(), alert.body.clone());
    }
    let course = alert
        .title
        .vars
        .as_ref()
        .and_then(|v| v.get("course").cloned())
        .unwrap_or(AlertTextVarsValue::Str(String::new()));
    let title = AlertText {
        key: if key == "alert.grade.new" {
            "mobile.alert.grade.new".into()
        } else {
            "mobile.alert.grade.changed".into()
        },
        vars: Some(BTreeMap::from([("course".to_string(), course)])),
    };
    let body = alert
        .body
        .as_ref()
        .and_then(|b| b.vars.as_ref()?.get("name").cloned())
        .map(|name| AlertText {
            key: "alert.plain".into(),
            vars: Some(BTreeMap::from([("title".to_string(), name)])),
        });
    (title, body)
}

/// The panel; `read_at`: what counted as read when it opened, so new ones stay marked while it's open.
pub fn panel(world: &ShellWorld, w: &Words, read_at: f64) -> AlertsPanel {
    let items = feed(world);
    let raised: HashSet<&str> = world
        .alerts
        .iter()
        .flat_map(|h| h.items.iter().map(|a| a.id.as_str()))
        .collect();
    let hidden = world.settings.hide_grades == Some(true);
    let six_out = world.status(SourceId::Six).state == SourceState::SignedOut;
    let period = |at: f64| -> usize {
        let ago = -w.f.day_offset(at);
        if ago <= 0.0 {
            0
        } else if ago == 1.0 {
            1
        } else if ago < 7.0 {
            2
        } else {
            3
        }
    };
    let labels = ["today", "yesterday", "week", "earlier"];
    let mut groups: Vec<AlertGroup> = labels
        .iter()
        .map(|p| AlertGroup {
            label: w.t(&format!("alerts.period.{p}")),
            rows: Vec::new(),
        })
        .collect();
    let mut any_unread = false;
    for item in &items {
        let at = period(item.at);
        let unread = raised.contains(item.id.as_str()) && item.at > read_at;
        any_unread |= unread;
        let (title, body) = if hidden {
            without_grades(item)
        } else {
            (item.title.clone(), item.body.clone())
        };
        let course = match item.title.vars.as_ref().and_then(|v| v.get("course")) {
            Some(AlertTextVarsValue::Str(code)) => Some(code.clone()),
            _ => None,
        };
        groups[at].rows.push(AlertRow {
            id: item.id.clone(),
            icon: kind_icon(item.kind),
            pressing: pressing(item.kind),
            course,
            title: translate_text(w.lang, &title),
            body: body.map(|b| translate_text(w.lang, &b)).unwrap_or_default(),
            when: if at <= 1 {
                w.f.time(item.at)
            } else {
                format!("{} {}", w.f.weekday_short(item.at), w.f.day_month(item.at))
            },
            unread,
        });
    }
    groups.retain(|g| !g.rows.is_empty());
    AlertsPanel {
        title: w.t("alerts.title"),
        mark_all: any_unread.then(|| w.t("alerts.markAllRead")),
        groups,
        empty_title: w.t("alerts.empty"),
        empty_hint: w.t(if six_out {
            "alerts.emptyHintEdunex"
        } else {
            "alerts.emptyHint"
        }),
        footnote: w.t(if six_out {
            "alerts.footnoteEdunex"
        } else {
            "alerts.footnote"
        }),
        settings: w.t("alerts.settings"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang;
    use edunex_core::models::{AlertHistory, Route};

    fn alert(id: &str, at: f64, kind: AlertKind, key: &str, course: &str) -> Alert {
        Alert {
            id: id.into(),
            kind,
            source: SourceId::Edunex,
            at,
            title: AlertText {
                key: key.into(),
                vars: Some(BTreeMap::from([(
                    "course".to_string(),
                    AlertTextVarsValue::Str(course.into()),
                )])),
            },
            body: None,
            target: Route::Tasks { show: None },
            check_in: None,
        }
    }

    #[test]
    fn the_demo_shows_what_its_data_changed_none_unread() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        assert_eq!(bell(&world, &w).badge, "");
        assert_eq!(bell(&world, &w).label, "Notifikasi");
        let panel = panel(&world, &w, 0.0);
        let rows: Vec<&AlertRow> = panel.groups.iter().flat_map(|g| &g.rows).collect();
        assert_eq!(rows.len(), 3, "{panel:#?}");
        assert!(rows.iter().all(|r| !r.unread));
        assert!(panel.mark_all.is_none());
        assert_eq!(panel.groups[0].label, "Hari ini");
        assert_eq!(rows[0].icon, "calendar-clock");
        assert_eq!(rows[0].course.as_deref(), Some("PL3002"));
    }

    #[test]
    fn raised_after_the_last_look_is_unread_on_the_bell_and_in_the_panel() {
        let mut world = ShellWorld::demo();
        let now = world.now;
        world.alerts = Some(AlertHistory {
            items: vec![
                alert(
                    "a",
                    now - 60_000.0,
                    AlertKind::NewTask,
                    "alert.newTask",
                    "II4091",
                ),
                alert(
                    "b",
                    now - 9.0 * 86_400_000.0,
                    AlertKind::Deadline,
                    "alert.newTask",
                    "PL3002",
                ),
            ],
            read_at: now - 3_600_000.0,
        });
        let w = Words::new(Lang::En, world.now);
        let bell = bell(&world, &w);
        assert_eq!(bell.badge, "1");
        assert_eq!(bell.label, "Notifications, 1 unread");
        let panel = panel(&world, &w, now - 3_600_000.0);
        assert_eq!(panel.mark_all.as_deref(), Some("Mark all read"));
        let a = panel.groups[0]
            .rows
            .iter()
            .find(|r| r.id == "a")
            .expect("a, today");
        assert!(a.unread);
        let earlier = panel.groups.last().unwrap();
        assert_eq!(earlier.label, "Earlier");
        assert!(
            earlier
                .rows
                .iter()
                .any(|r| r.id == "b" && r.pressing && !r.unread)
        );
        // Marked read now: nothing unread.
        assert!(super::panel(&world, &w, now).mark_all.is_none());
    }

    #[test]
    fn a_hundred_unread_says_99_plus() {
        let mut world = ShellWorld::demo();
        let now = world.now;
        world.alerts = Some(AlertHistory {
            items: (0..120)
                .map(|i| {
                    alert(
                        &i.to_string(),
                        now - i as f64,
                        AlertKind::NewTask,
                        "alert.newTask",
                        "X",
                    )
                })
                .collect(),
            read_at: 0.0,
        });
        assert_eq!(bell(&world, &Words::new(Lang::Id, now)).badge, "99+");
    }

    #[test]
    fn nothing_yet_says_so_and_without_six_says_where_it_comes_from() {
        let mut world = ShellWorld::demo().with_state(SourceId::Six, SourceState::SignedOut);
        world.changes.clear();
        let w = Words::new(Lang::Id, world.now);
        let panel = panel(&world, &w, 0.0);
        assert!(panel.groups.is_empty());
        assert_eq!(panel.empty_hint, w.t("alerts.emptyHintEdunex"));
        assert_eq!(panel.footnote, w.t("alerts.footnoteEdunex"));
    }

    #[test]
    fn a_change_not_yet_happened_waits() {
        let mut world = ShellWorld::demo();
        world.changes = vec![alert(
            "later",
            world.now + 60_000.0,
            AlertKind::Meeting,
            "alert.newTask",
            "X",
        )];
        assert!(feed(&world).is_empty());
    }
}
