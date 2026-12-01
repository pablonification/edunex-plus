//! Beranda's view model against Electron's own window on the demo (both languages), and against the states in
//! docs/scenarios.md: nothing read yet, offline, SIX changed its page, signed out of SIX, Edunex's Tasks not read.

use super::view::{self, Beranda, Go, Now, Pip};
use crate::vm::{self, Lang};
use edunex_core::dates::Zone;
use edunex_desktop::data::{Snapshot, js_numbers};
use serde_json::{Value, json};
use std::sync::Arc;

const HOUR: i64 = 3_600_000;

/// The demo's snapshot with `edit` made to its JSON (datasets by name in `datasets`, statuses, settings).
fn data(edit: impl FnOnce(&mut Value)) -> vm::Data {
    data_of(edit)
}

fn data_of(edit: impl FnOnce(&mut Value)) -> vm::Data {
    let mut demo: Value = serde_json::from_str(vm::SNAPSHOT).expect("the demo is JSON");
    edit(&mut demo);
    let snapshot = Snapshot {
        datasets: demo["datasets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| {
                Some((
                    d["name"].as_str()?.to_string(),
                    Arc::new(js_numbers(d["value"].clone())),
                ))
            })
            .collect(),
        statuses: demo["statuses"].as_array().cloned().unwrap_or_default(),
        settings: demo["settings"].clone(),
        now: demo["now"].as_i64().unwrap_or_default(),
        derived: None,
    };
    vm::Data::with_zone(snapshot, Zone::wib())
}

fn drop_datasets(demo: &mut Value, keep: impl Fn(&str) -> bool) {
    let all = demo["datasets"].as_array().cloned().unwrap_or_default();
    demo["datasets"] = Value::Array(
        all.into_iter()
            .filter(|d| keep(d["name"].as_str().unwrap_or_default()))
            .collect(),
    );
}

fn set_state(demo: &mut Value, source: &str, state: &str) {
    for status in demo["statuses"].as_array_mut().into_iter().flatten() {
        if status["source"] == source {
            status["state"] = json!(state);
        }
    }
}

fn card(b: &Beranda) -> &view::Card {
    match &b.now {
        Now::Card(card) => card,
        other => panic!("no card: {other:?}"),
    }
}

fn texts(b: &Beranda) -> Vec<(String, String, Vec<String>)> {
    b.today
        .iter()
        .map(|r| {
            (
                r.start.clone(),
                r.code.clone().unwrap_or_default(),
                r.statuses.iter().map(|s| s.status.text.clone()).collect(),
            )
        })
        .collect()
}

#[test]
fn beranda_says_what_electron_says_in_indonesian() {
    let data = vm::Data::load();
    let b = view::beranda(&data, Lang::Id);
    assert_eq!(b.greeting, "Selamat pagi, Dimas");
    assert_eq!(b.exam_week.as_deref(), Some("UTS 4 hari lagi"));
    let card = card(&b);
    assert_eq!(
        (card.start.as_deref(), card.end.as_deref()),
        (Some("08:00"), Some("10:00"))
    );
    assert_eq!(card.eyebrow, "Sedang berlangsung");
    assert!(card.live && card.raised);
    assert_eq!(card.title, "Ekonomi dan Inovasi dalam Perencanaan");
    assert_eq!(card.room.as_deref(), Some("R.SG PWK LT.6"));
    assert_eq!(card.statuses[0].status.text, "Jam berubah");
    let steps: Vec<_> = card
        .steps
        .iter()
        .map(|s| {
            let button = s.button.as_ref().expect("a button");
            (
                s.label.as_str(),
                s.status.as_deref().unwrap_or(""),
                button.text.as_str(),
                button.style,
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            (
                "Tandai Hadir",
                "belum muncul",
                "Buka di SIX",
                view::ButtonStyle::Secondary
            ),
            (
                "Isi Presensi",
                "tutup 09:30",
                "Catat di Edunex",
                view::ButtonStyle::Primary
            )
        ]
    );
    assert_eq!(
        texts(&b),
        [
            (
                "11:00".into(),
                "DK4073".into(),
                vec!["Wajib hadir".to_string()]
            ),
            (
                "15:00".into(),
                "PL3032".into(),
                vec!["Bentrok".into(), "Wajib hadir".into()]
            ),
            (
                "16:00".into(),
                "KU5014".into(),
                vec!["Tak bisa capai 80%".into(), "Bentrok".into()]
            )
        ]
    );
    assert_eq!(b.tomorrow_title, "Besok");
    assert_eq!(b.tomorrow[0].statuses[0].status.text, "Hanya di Edunex");
    assert!(b.tomorrow[0].video);
    let need = &b.needs[0];
    assert_eq!(need.title, "UTS Komunikasi Pemasaran");
    let meta: Vec<_> = need.meta.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(meta, ["Kam, 15 Okt", "11:00", "TVST C"]);
    assert_eq!(need.when.as_deref(), Some("dalam 7 hari"));
    let changes: Vec<_> = b
        .changes
        .iter()
        .map(|c| (c.title.as_str(), c.when.as_str()))
        .collect();
    assert_eq!(changes, [("Materi baru · II4091", "Sen, 5 Okt")]);
    let words: Vec<_> = b
        .courses
        .iter()
        .map(|c| c.budget.as_ref().map_or("", |b| b.word.as_str()))
        .collect();
    assert_eq!(
        words,
        ["habis", "sisa 2×", "lewat batas 1×", "sisa 1×", "habis"]
    );
    assert_eq!(
        b.courses[2].budget.as_ref().unwrap().pips,
        [Pip::Used, Pip::Used, Pip::Used, Pip::Over]
    );
    assert_eq!(b.courses_count, Some(5));
    assert_eq!(b.budget_label.as_deref(), Some("Jatah absen"));
}

#[test]
fn beranda_says_what_electron_says_in_english() {
    let data = vm::Data::load();
    let b = view::beranda(&data, Lang::En);
    assert_eq!(b.greeting, "Good morning, Dimas");
    assert_eq!(b.exam_week.as_deref(), Some("UTS in 4 days"));
    assert_eq!(b.needs[0].title, "Komunikasi Pemasaran UTS");
    assert_eq!(b.needs[0].meta[0].0, "Thu, 15 Oct");
    assert_eq!(b.needs[0].when.as_deref(), Some("in 7 days"));
    assert_eq!(b.today[2].statuses[0].status.text, "Can't reach 80%");
    assert_eq!(b.changes[0].when, "Mon, 5 Oct");
    let words: Vec<_> = b
        .courses
        .iter()
        .map(|c| c.budget.as_ref().map_or("", |b| b.word.as_str()))
        .collect();
    assert_eq!(
        words,
        [
            "none left",
            "2 left",
            "1 over the limit",
            "1 left",
            "none left"
        ]
    );
    assert_eq!(data.shell(Lang::En).status_text, "Updated 1 minute ago");
}

#[test]
fn the_sidebar_counts_as_electron_does_from_the_datasets() {
    let shell = vm::Data::load().shell(Lang::Id);
    let badges: Vec<_> = shell
        .nav
        .iter()
        .map(|n| n.badge.as_ref().map(|b| (b.text.as_str(), b.warning)))
        .collect();
    assert_eq!(
        badges,
        [
            None,
            Some(("7", false)),
            None,
            Some(("1", true)),
            None,
            Some(("1", false))
        ]
    );
}

#[test]
fn the_card_moves_on_through_the_day() {
    let demo = vm::Data::load();
    // Between the class on now and the next one: the next one, in how long.
    let b = view::beranda(&demo.at(demo.now + 2 * HOUR), Lang::Id);
    let card = card(&b);
    assert_eq!(card.title, "Komunikasi Pemasaran");
    assert!(card.eyebrow.starts_with("Berikutnya"), "{}", card.eyebrow);
    assert!(!card.live);
    // Past classes are quieter and say what SIX's count did, or that they're done.
    let past = b.today.iter().find(|r| r.past).expect("a class over");
    assert_eq!(
        past.trailing.as_ref().map(|t| t.text.as_str()),
        Some("Selesai")
    );
}

#[test]
fn offline_the_live_marks_go_grey() {
    let data = data(|demo| {
        set_state(demo, "six", "offline");
        set_state(demo, "edunex", "offline");
    });
    let b = view::beranda(&data, Lang::Id);
    let card = card(&b);
    assert!(
        card.live && !card.fresh,
        "the dot goes grey and the words with it"
    );
}

#[test]
fn six_changed_its_timetable_page_is_said_under_the_greeting() {
    let data = data(|demo| {
        for status in demo["statuses"].as_array_mut().into_iter().flatten() {
            if status["source"] == "six" {
                status["changedPages"] =
                    json!([{ "datasets": ["six.schedule"], "detail": "table" }]);
            }
        }
    });
    let b = view::beranda(&data, Lang::Id);
    assert!(b.page_note.is_some());
}

#[test]
fn signed_out_of_six_hari_ini_says_where_classes_come_from() {
    let data = data(|demo| {
        drop_datasets(demo, |name| !name.starts_with("six."));
        set_state(demo, "six", "signed-out");
    });
    let b = view::beranda(&data, Lang::Id);
    // No timetable: the card is the Edunex Presence window open now, alone, said as a just-in-case.
    let card = card(&b);
    assert_eq!(card.eyebrow, "Presensi sedang dibuka");
    assert!(card.start.is_none() && card.window_for.is_some());
    assert_eq!(card.steps.len(), 1);
    assert_eq!(
        card.steps[0].button.as_ref().map(|b| b.style),
        Some(view::ButtonStyle::Secondary)
    );
    let (text, action) = b.no_six.clone().expect("the way in");
    assert!(!text.is_empty());
    assert_eq!(action.as_deref(), Some("Masuk ke SIX"));
    assert!(
        b.today_empty.is_none(),
        "never 'no classes' without a timetable"
    );
    // Courses come from Edunex alone: no absence bars, so no "Jatah absen" over them.
    assert!(b.budget_label.is_none());
    assert!(b.courses.iter().all(|c| c.budget.is_none()));
}

#[test]
fn nothing_read_yet_waits_and_never_says_nothing_is_due() {
    let data = data_of(|demo| {
        drop_datasets(demo, |_| false);
        for source in ["edunex", "six"] {
            set_state(demo, source, "connecting");
        }
    });
    let b = view::beranda(&data, Lang::Id);
    let empty = data;
    let _ = empty;
    assert!(b.loading);
    assert!(b.needs.is_empty() && b.needs_empty.is_none());
    assert!(
        b.courses_empty.is_none(),
        "still connecting: skeletons, not 'unavailable'"
    );
    let expired = data_of(|demo| {
        drop_datasets(demo, |_| false);
        for source in ["edunex", "six"] {
            set_state(demo, source, "expired");
        }
    });
    let b = view::beranda(&expired, Lang::Id);
    assert_eq!(
        b.courses_empty.as_deref(),
        Some(
            vm::Data::load()
                .t(Lang::Id, "home.coursesUnavailable", &[])
                .as_str()
        )
    );
}

#[test]
fn before_edunex_s_tasks_arrive_the_list_waits() {
    let data = data(|demo| drop_datasets(demo, |name| name != "edunex.tasks"));
    let b = view::beranda(&data, Lang::Id);
    assert!(b.needs_loading);
    assert!(b.needs_empty.is_none());
}

#[test]
fn rows_go_where_electron_s_go() {
    let data = vm::Data::load();
    let b = view::beranda(&data, Lang::Id);
    // A class on Edunex opens its course page's meetings; the exam opens its page.
    assert_eq!(
        super::pressed(&b, "today", 0),
        Go::Route {
            screen: "course".into(),
            key: "DK4073".into(),
            tab: "meetings".into()
        }
    );
    assert_eq!(
        super::pressed(&b, "need", 0),
        Go::Route {
            screen: "exam".into(),
            key: "DK4073-UTS".into(),
            tab: "".into()
        }
    );
    // Isi Presensi opens Edunex's page (logged, never reached).
    assert!(
        matches!(super::pressed(&b, "step", 1), Go::Open(url) if url.starts_with("https://edunex"))
    );
    assert_eq!(
        super::pressed(&b, "course", 0),
        Go::Route {
            screen: "course".into(),
            key: "DK4073".into(),
            tab: "".into()
        }
    );
}

/// Every key Beranda's React screen says, said by this one too; the ones for putting things off and away wait for
/// the snooze menu and Sudah kucek, which the native window doesn't have yet.
#[test]
fn every_word_of_electron_s_beranda_is_here() {
    const NOT_YET: &[&str] = &[
        "snooze.count",
        "snooze.hideList",
        "snooze.list",
        "snooze.showList",
        "snooze.until",
        "snooze.untilChange",
        "snooze.wake",
        "snooze.wakeFor",
        "done.count",
        "done.list",
        "done.showAgain",
        "done.showAgainFor",
        "done.toast.gotIt",
        "done.toast.gotItClass",
        "done.toast.gotItCount",
        "home.needs.allHandled",
        "home.needs.allSnoozed",
        "home.today.noneHandled",
        "home.today.noneSnoozed",
        "action.tryAgain",
    ];
    // Every state above, both languages.
    let demo = vm::Data::load();
    let mut all = vec![demo.at(demo.now)];
    for hours in [2, 6, 14, 23, 25, 48, 72, 96, 24 * 7] {
        all.push(demo.at(demo.now + hours * HOUR));
    }
    all.push(data(|demo| drop_datasets(demo, |n| !n.starts_with("six."))));
    for lang in [Lang::Id, Lang::En] {
        for d in &all {
            let _ = view::beranda(d, lang);
        }
    }
    let asked = view::ASKED.with(|a| a.borrow().clone());
    let source = include_str!("../../../../../src/app/screens/home.tsx");
    let keys: std::collections::BTreeSet<String> = regex::Regex::new(
        r#""((?:home|snooze|done|presence|schedule|action|course)\.[A-Za-z0-9.]+)""#,
    )
    .unwrap()
    .captures_iter(source)
    .map(|c| c[1].to_string())
    .filter(|k| edunex_core::strings::has_key(k) && k != "home.snoozedOpen")
    .collect();
    let missing: Vec<&String> = keys
        .iter()
        .filter(|k| !asked.contains(*k) && !NOT_YET.contains(&k.as_str()))
        .collect();
    // Reached only by states the demo's week doesn't have (a bill, a KRS, a Task edited…): asked for by the
    // proptests in `ledger` and by these words' own branches; listed so a new one is noticed.
    let rare = [
        "home.need.bill",
        "home.need.bill.due",
        "home.need.bill.overdue",
        "home.need.krs",
        "home.need.krs.closes",
        "home.need.krs.opens",
        "home.need.task.returned",
        "home.need.task.short",
        "home.need.task.overdue",
        "home.need.task.edited",
        "home.need.task.editedCount",
        "home.need.task.editedMove",
        "home.need.task.changedCount",
        "home.need.task.changedMove",
        "home.need.task.draft",
        "home.move.deadline",
        "home.move.deadlineAdded",
        "home.move.deadlineEarlier",
        "home.move.deadlineRemoved",
        "home.move.opens",
        "home.move.opensNow",
        "home.need.exam.closes",
        "home.need.exam.disagree",
        "home.need.exam.edunex",
        "home.need.presenceNoSix",
        "home.need.presenceNoSix.note",
        "home.need.presenceAhead.assignment",
        "home.need.presenceAhead.span",
        "home.need.attendance.out",
        "home.need.attendance.outMeta",
        "home.need.attendance.outWhy",
        "home.need.attendance.none",
        "home.now.countEdunex",
        "home.now.countNoSix",
        "home.now.countNotKnown",
        "home.now.countUnknown",
        "home.now.whereSix",
        "home.now.openTask",
        "home.now.presenceOnly",
        "home.now.sixGone",
        "home.now.sixGoneWhy",
        "home.now.sixOpen",
        "home.now.sixPressed",
        "home.now.checkInOpenHint",
        "home.now.closesWhen",
        "home.now.unread",
        "home.today.absent",
        "home.today.counted",
        "home.today.notCounted",
        "home.today.roomChanged",
        "home.today.online",
        "home.today.meeting",
        "home.today.meetingOnline",
        "home.need.meeting",
        "home.uasIn",
        "home.uasNow",
        "home.uasStarts",
        "home.uasTomorrow",
        "home.utsNow",
        "home.utsTomorrow",
        "home.noCourses",
        "home.coursesUnavailable",
        "home.needs.noneElse",
        "home.needs.noneElseHint",
        "home.needs.none",
        "home.needs.noneHint",
        "home.today.noneElse",
        "home.today.none",
        "home.today.due",
        "schedule.unread.hint",
        "schedule.unread.title",
        "course.noMeetingsYet",
        "course.notOnEdunex",
        "action.openInSix",
        "home.change.meeting",
        "home.change.moved",
        "home.changes.shown",
        "home.changes.none",
        "home.now.later",
        "home.today.join",
        "home.need.attendance.noneMeta",
        "home.need.attendance.tomorrow",
        "home.need.late",
        "home.need.meeting.online",
        "home.need.presence",
        "home.need.presenceAhead",
        "home.now.free",
        "home.today.now",
        "home.today.signInSix",
    ];
    let unexplained: Vec<&&String> = missing
        .iter()
        .filter(|k| !rare.contains(&k.as_str()))
        .collect();
    assert!(
        unexplained.is_empty(),
        "Electron's Beranda says these and this one never does: {unexplained:?}"
    );
    // Every rare key is one this file's code asks for somewhere.
    let mine = [
        include_str!("view.rs"),
        include_str!("../../../../core/src/needs.rs"),
    ]
    .concat();
    for key in rare {
        assert!(
            mine.contains(&format!("\"{key}\""))
                || key.starts_with("home.uas")
                || key.starts_with("home.uts"),
            "{key}"
        );
    }
}
