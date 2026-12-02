//! Jadwal's view model against what Electron's window shows for the demo (shots/schedule/electron-schedule-*)
//! and the states in docs/scenarios.md, the ledger's fixes as properties, and every word the React screens use.

use super::view::{
    Block, BlockKind, Glyph, Jadwal, Place, Target, Tone, View, fact_lines, jadwal, lines_for,
};
use super::world::{Words, World, facts_label};
use crate::vm::Lang;
use proptest::prelude::*;
use serde_json::{Value, json};

fn demo() -> World {
    World::from_json(&World::demo_json())
}

fn words(world: &World, lang: Lang) -> Words {
    Words::new(lang, world.now)
}

fn week(world: &World, lang: Lang) -> Jadwal {
    jadwal(world, &words(world, lang), &Place::default())
}

fn at(j: &Jadwal, day: usize) -> &[Block] {
    &j.week.as_ref().expect("the week").days[day].blocks
}

fn texts(b: &Block) -> Vec<String> {
    b.words.iter().map(|w| w.text.clone()).collect()
}

#[test]
fn the_demo_week_reads_as_electrons() {
    let world = demo();
    let j = week(&world, Lang::Id);
    assert_eq!(j.header.title, "Jadwal");
    assert_eq!(j.header.description, "Minggu ke-7 · 5–11 Okt");
    assert_eq!(
        (j.header.week_label.as_str(), j.header.month_label.as_str()),
        ("Minggu", "Bulan")
    );
    assert_eq!(j.header.this, "Minggu ini");
    assert!(j.header.current && j.header.week);
    assert_eq!(j.header.export, "Tambahkan ke kalender HP");
    assert!(j.header.export_enabled);
    assert!(!j.waiting && j.notes.is_empty() && j.not_covered.is_empty());
    let w = j.week.as_ref().unwrap();
    assert_eq!((w.from, w.to), (420.0, 1080.0));
    assert_eq!(w.marks.first().unwrap().1, "07:00");
    assert_eq!(w.marks.last().unwrap().1, "");
    let heads: Vec<(String, String, bool)> = w
        .days
        .iter()
        .map(|d| (d.weekday.clone(), d.date.clone(), d.wide))
        .collect();
    assert_eq!(heads[0], ("Sen".into(), "5".into(), true));
    assert_eq!(heads[3], ("Kam".into(), "8".into(), true));
    assert_eq!(heads[5], ("Sab".into(), "10".into(), false));
    assert_eq!(heads[6], ("Min".into(), "11".into(), false));
    assert!(w.days[3].today && w.days[3].tone == 1);
    let notes: Vec<&str> = w.days.iter().map(|d| d.note.as_str()).collect();
    assert_eq!(notes, vec!["Kosong", "Kosong", "Kosong", "", "", "", ""]);
    assert_eq!(w.days[3].now, Some(491.0));
    assert!(w.days.iter().filter(|d| !d.today).all(|d| d.now.is_none()));
    assert!(w.bands.is_empty() && !w.has_lane);

    let thu = at(&j, 3);
    let codes: Vec<&str> = thu.iter().map(|b| b.code.as_str()).collect();
    assert_eq!(codes, vec!["PL3002", "DK4073", "PL3032", "KU5014"]);
    let pl3002 = &thu[0];
    assert_eq!(pl3002.kind, BlockKind::Class);
    assert_eq!(
        (pl3002.start.as_str(), pl3002.end.as_str()),
        ("08:00", "10:00")
    );
    assert!(pl3002.live && !pl3002.past);
    assert_eq!(pl3002.room, "R.SG PWK LT.6");
    assert_eq!(texts(pl3002), vec!["Berubah", "Biasanya 08:00–09:30"]);
    let dk = &thu[1];
    assert_eq!((dk.start.as_str(), dk.end.as_str()), ("11:00", "12:59"));
    assert_eq!((dk.from, dk.to), (660.0, 780.0));
    assert_eq!(dk.room, "TVST C");
    assert!(texts(dk).is_empty());
    let pl3032 = &thu[2];
    assert!(pl3032.icon_clash && pl3032.depth == 0 && !pl3032.show_room);
    let ku = &thu[3];
    assert_eq!(ku.depth, 1);
    assert_eq!(ku.room, "9134");
    assert_eq!(texts(ku), vec!["Bentrok PL3032"]);
    assert_eq!(ku.words[0].tone, Tone::Warning);
    assert!(ku.said.contains("Bentrok PL3032"));

    let fri = at(&j, 4);
    assert_eq!(fri.len(), 1);
    let ii = &fri[0];
    assert_eq!(ii.kind, BlockKind::Meeting);
    assert_eq!(ii.name, "Pertemuan 3");
    assert_eq!(ii.not_in_six, "Tidak ada di SIX");
    assert_eq!(ii.join.as_ref().map(|a| a.label.as_str()), Some("Gabung"));
    assert!(ii.stripe_dashed);
}

#[test]
fn the_demo_week_in_english() {
    let world = demo();
    let j = week(&world, Lang::En);
    assert_eq!(j.header.title, "Schedule");
    assert_eq!(j.header.description, "Week 7 · 5–11 Oct");
    assert_eq!(j.header.export, "Add to phone calendar");
    let w = j.week.as_ref().unwrap();
    assert_eq!(w.days[0].note, "Free");
    let thu = at(&j, 3);
    assert_eq!(texts(&thu[0]), vec!["Changed", "Usually 08:00–09:30"]);
    assert_eq!(texts(&thu[3]), vec!["Clashes with PL3032"]);
    let ii = &at(&j, 4)[0];
    assert_eq!(ii.name, "Meeting 3");
    assert_eq!(ii.not_in_six, "Not in SIX");
    assert_eq!(ii.join.as_ref().unwrap().label, "Join");
}

#[test]
fn a_class_opens_its_details_with_the_presence_window_open_now() {
    let world = demo();
    let j = week(&world, Lang::Id);
    let d = &at(&j, 3)[0].details;
    assert_eq!(d.code, "PL3002");
    assert_eq!(d.kind, "");
    assert_eq!(d.facts[0].text, "Kamis, 8 Oktober · 08:00–10:00");
    assert_eq!(d.facts[0].sub.as_deref(), Some("Sedang berlangsung"));
    assert!(
        d.facts
            .iter()
            .any(|f| f.text == "Berubah · biasanya 08:00–09:30")
    );
    let (text, _, button) = d.presence.as_ref().expect("the window open now");
    assert_eq!(text, "Presensi Edunex dibuka sampai 09:30");
    assert_eq!(button.label, "Catat di Edunex");
    assert!(matches!(button.target, Target::External(_)));
    // With a window open, the course is the quiet way.
    assert_eq!(d.actions.len(), 1);
    assert_eq!(d.actions[0].label, "Buka mata kuliah");
    assert!(!d.actions[0].primary);
    assert_eq!(
        d.actions[0].target,
        Target::Route("course".into(), "PL3002".into(), String::new())
    );
    // What's left of its absences, where it counts behind it (AttendanceFact), green while one is left.
    let budget = d
        .facts
        .iter()
        .find(|f| f.icon == Glyph::Hand)
        .expect("the attendance fact");
    assert_eq!(budget.text, "Sisa jatah absen 1×");
    assert_eq!(budget.tone, Tone::Success);
    assert_eq!(
        budget.why.as_deref(),
        Some("Kehadiran dihitung di SIX, mungkin juga lewat Presensi Edunex.")
    );
    let ku = &at(&j, 3)[3].details;
    assert!(
        ku.facts
            .iter()
            .any(|f| f.text == "Bentrok dengan PL3032 · 16:00–16:30" && f.tone == Tone::Warning)
    );
    let meeting = &at(&j, 4)[0].details;
    assert_eq!(meeting.kind, "Pertemuan 3");
    assert_eq!(meeting.actions[0].label, "Gabung");
    assert!(meeting.actions[0].primary);
    assert!(
        meeting
            .facts
            .iter()
            .any(|f| f.text == "Tidak ada di SIX" && f.why.is_some())
    );
}

#[test]
fn the_uts_week_has_its_band_lane_exam_and_classes_that_may_not_run() {
    let world = demo();
    let place = Place {
        view: View::Week,
        week: Some("2026-10-12".into()),
        month: None,
    };
    let j = jadwal(&world, &words(&world, Lang::Id), &place);
    assert!(!j.header.current);
    assert_eq!(j.header.description, "Minggu ke-8 · 12–18 Okt");
    let w = j.week.as_ref().unwrap();
    let band = &w.bands[0];
    assert_eq!(band.name, "Masa UTS");
    assert_eq!(band.span, "12–16 Okt");
    assert_eq!(
        band.uncertain,
        "kuliah lain belum pasti ada, cek pengumuman dosen"
    );
    assert!(w.days[..5].iter().all(|d| d.tone == 2));
    let thu = &w.days[3].blocks;
    let exam = thu.iter().find(|b| b.kind == BlockKind::Exam).expect("UTS");
    assert_eq!(exam.code, "DK4073");
    assert!(exam.details.actions[0].label == "Buka ujian");
    assert!(
        thu.iter()
            .any(|b| b.uncertain && b.uncertain_word == "Belum pasti")
    );
    let fri = &w.days[4];
    assert!(w.has_lane);
    let chip = &fri.lane[0];
    assert_eq!(chip.kind, 0);
    assert_eq!(chip.code, "II4091");
    assert_eq!(
        chip.text,
        "Kumpulkan Tugas 02 Bab II sebelum 23:59 untuk hadir"
    );
}

#[test]
fn the_demo_month_says_whats_unusual() {
    let world = demo();
    let place = Place {
        view: View::Month,
        week: None,
        month: None,
    };
    let j = jadwal(&world, &words(&world, Lang::Id), &place);
    assert_eq!(j.header.description, "Oktober 2026");
    assert_eq!(j.header.this, "Bulan ini");
    let m = j.month.as_ref().unwrap();
    assert_eq!(m.weekdays[0], "Sen");
    assert_eq!(m.cells.len(), 35);
    let cell = |day: &str| m.cells.iter().find(|c| c.day == day).unwrap();
    let eight = cell("2026-10-08");
    assert!(eight.today);
    assert_eq!(eight.lines[0].text, "PL3002");
    assert_eq!(eight.lines[0].icon, Some(Glyph::History));
    assert_eq!(eight.routine, "4 kuliah");
    assert_eq!(eight.clash_loud, "Bentrok 16:00");
    let first = cell("2026-10-01");
    assert_eq!(first.routine, "4 kuliah");
    assert!(first.clash_quiet && first.clash_loud.is_empty());
    assert_eq!(cell("2026-10-09").lines[0].text, "II4091 15:00");
    assert_eq!(cell("2026-10-12").named, "Masa UTS");
    let fifteen = cell("2026-10-15");
    assert_eq!(fifteen.lines[0].tag, "UTS");
    assert_eq!(fifteen.lines[0].text, "DK4073");
    assert_eq!(fifteen.routine, "3 kuliah belum pasti");
    assert_eq!(cell("2026-10-16").lines[0].text, "Tugas 02 Bab II");
    assert_eq!(cell("2026-10-16").lines[0].tone, Tone::Accent);
    assert!(!cell("2026-09-28").in_month && cell("2026-09-28").lines.is_empty());
    let details = &eight.details;
    assert_eq!(details.title, "Kamis, 8 Oktober");
    assert_eq!(details.actions.last().unwrap().label, "Lihat minggunya");
    assert_eq!(
        details.actions.last().unwrap().target,
        Target::Week("2026-10-08".into())
    );
    assert_eq!(details.rows[0].time, "08:00–10:00");
    assert_eq!(details.rows[3].clash, "Bentrok PL3032");
}

// ---------------------------------------------------------------- the states in docs/scenarios.md

fn scenario(edit: impl FnOnce(&mut Value)) -> World {
    let mut json = World::demo_json();
    edit(&mut json);
    World::from_json(&json)
}

fn signed_out_of_six(json: &mut Value) {
    for name in [
        "six.schedule",
        "six.scheduleMonths",
        "six.scheduleUnread",
        "six.student",
    ] {
        World::with_dataset(json, name, Value::Null);
    }
    World::with_source(json, "six", "signed-out");
}

#[test]
fn signed_out_of_six_it_shows_what_edunex_knows_and_the_way_in() {
    let world = scenario(signed_out_of_six);
    let j = week(&world, Lang::Id);
    assert!(!j.waiting);
    let note = &j.notes[0];
    assert_eq!(note.title, "Jadwal kuliah & ruang butuh SIX");
    assert_eq!(
        note.button.as_ref().map(|b| b.label.as_str()),
        Some("Masuk ke SIX")
    );
    let w = j.week.as_ref().unwrap();
    // Edunex's meetings: its Presence windows, "Dari Edunex", no "Kosong".
    assert!(w.days.iter().all(|d| d.note.is_empty()));
    let thu = &w.days[3].blocks;
    assert!(thu.iter().all(|b| b.kind == BlockKind::Meeting));
    assert!(thu.iter().any(|b| b.said.contains("Dari Edunex")));
}

#[test]
fn while_six_connects_without_a_timetable_it_waits() {
    let world = scenario(|json| {
        World::with_dataset(json, "six.schedule", Value::Null);
        World::with_source(json, "six", "connecting");
    });
    let j = week(&world, Lang::Id);
    assert!(j.waiting && j.week.is_none());
}

#[test]
fn with_nothing_read_yet_it_waits() {
    let world = scenario(|json| json["datasets"] = json!([]));
    assert!(week(&world, Lang::Id).waiting);
}

#[test]
fn when_six_changed_its_timetable_page_it_says_so_and_keeps_the_week() {
    let world = scenario(|json| World::with_changed_page(json, &["six.schedule"]));
    let j = week(&world, Lang::Id);
    assert_eq!(j.notes[0].title, "SIX mengubah halaman ini");
    assert_eq!(j.notes[0].tone, 1);
    assert!(j.notes[0].body.starts_with("Data dari "));
    assert!(at(&j, 3).len() == 4);
}

#[test]
fn offline_it_keeps_the_week_it_read() {
    let world = scenario(|json| {
        World::with_source(json, "six", "offline");
        World::with_source(json, "edunex", "offline");
    });
    let j = week(&world, Lang::Id);
    assert!(!j.waiting && j.notes.is_empty());
    assert_eq!(at(&j, 3).len(), 4);
}

#[test]
fn a_week_six_has_not_published_says_so() {
    let world = demo();
    let place = Place {
        view: View::Week,
        week: Some("2027-03-01".into()),
        month: None,
    };
    let j = jadwal(&world, &words(&world, Lang::Id), &place);
    assert_eq!(
        j.not_covered,
        "SIX belum menampilkan jadwal untuk tanggal ini"
    );
    assert!(j.week.unwrap().days.iter().all(|d| d.note.is_empty()));
}

#[test]
fn a_block_has_lines_for_its_length() {
    assert_eq!(lines_for(30.0), 1);
    assert_eq!(lines_for(50.0), 2);
    assert_eq!(lines_for(90.0), 4);
    assert_eq!(lines_for(120.0), 5);
}

// ---------------------------------------------------------------- the ledger's fixes

fn source_datasets() -> Vec<&'static str> {
    vec![
        "edunex.tasks",
        "edunex.presence",
        "edunex.materials",
        "edunex.announcements",
        "itb.calendar",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 89e45cf2 fix: what the real-data tour found. Signed out of SIX, Jadwal offers SIX's sign-in button,
    /// never an empty screen: whatever Edunex and ITB have said, once anything has, the week shows it and the way in.
    #[test]
    fn fix_89e45cf2_jadwal_offers_six_sign_in_while_signed_out(
        keep in proptest::collection::vec(any::<bool>(), 5),
        month in any::<bool>(),
        offset in -6i64..6,
    ) {
        let world = scenario(|json| {
            signed_out_of_six(json);
            for (name, kept) in source_datasets().into_iter().zip(&keep) {
                if !kept {
                    World::with_dataset(json, name, Value::Null);
                }
            }
        });
        let anything = keep[0] || keep[1] || keep[4];
        let place = Place {
            view: if month { View::Month } else { View::Week },
            week: Some(edunex_core::timetable::shift_day("2026-10-05", offset * 7)),
            month: None,
        };
        let j = jadwal(&world, &words(&world, Lang::Id), &place);
        if anything {
            prop_assert!(!j.waiting);
            prop_assert!(j.notes.iter().any(|n| n.button.as_ref().is_some_and(|b| b.label == "Masuk ke SIX")));
            prop_assert!(j.week.is_some() || j.month.is_some());
        }
    }

    /// 7e703ad1 fix(ui): stop rows from starting or ending with a stray "·". A line of facts joined with " · "
    /// never starts or ends with the separator, nor doubles it, whichever facts are empty: rooms SIX leaves blank,
    /// activities, course names.
    #[test]
    fn fix_7e703ad1_no_stray_separator_in_any_fact_line(
        rooms in proptest::collection::vec(prop_oneof![Just(None), Just(Some(String::new())), Just(Some("  ".to_string())), "[A-Z0-9 .]{0,8}".prop_map(Some)], 8),
        names in proptest::collection::vec(prop_oneof![Just(String::new()), Just(" ".to_string()), "[A-Za-z ]{0,10}"], 8),
        parts in proptest::collection::vec(prop_oneof![Just(String::new()), Just(" ".to_string()), Just("·".to_string()), "[a-z]{1,5}"], 0..6),
        lang in prop_oneof![Just(Lang::Id), Just(Lang::En)],
        month in any::<bool>(),
    ) {
        let joined = facts_label(&parts.iter().map(String::as_str).collect::<Vec<_>>());
        prop_assert!(!joined.starts_with(" · ") && !joined.ends_with(" · ") && !joined.contains(" ·  · "));
        let world = scenario(|json| {
            let all = json["datasets"].as_array_mut().unwrap();
            let schedule = all.iter_mut().find(|d| d["name"] == "six.schedule").unwrap();
            for (i, s) in schedule["value"].as_array_mut().unwrap().iter_mut().enumerate() {
                s["room"] = rooms[i % rooms.len()].clone().map_or(Value::Null, Value::String);
                s["courseName"] = Value::String(names[i % names.len()].clone());
            }
        });
        let place = Place { view: if month { View::Month } else { View::Week }, week: None, month: None };
        let j = jadwal(&world, &words(&world, lang), &place);
        for line in fact_lines(&j) {
            let line = line.as_str();
            prop_assert!(!line.starts_with("·") && !line.starts_with(" ·"), "starts with a dot: {line:?}");
            prop_assert!(!line.ends_with("· ") && !line.ends_with(" ·"), "ends with a dot: {line:?}");
            prop_assert!(!line.contains("·  ·") && !line.contains(" ·  · "), "doubles the dot: {line:?}");
        }
    }
}

// ---------------------------------------------------------------- every word

/// Every key schedule.tsx and schedule/{week,month,details}.tsx (and SixPageNote / OpenSixTimetable) use.
/// Left out: schedule/export.tsx's dialog (not built yet), and the `schedule.countedIn.*` the demo has no course
/// for (edunex, unknown, noSix).
const REACT_KEYS: &[&str] = &[
    "nav.schedule",
    "schedule.countedIn.six",
    "schedule.countedIn.both",
    "schedule.needsSix",
    "schedule.needsSix.hint",
    "schedule.nextMonth",
    "schedule.nextWeek",
    "schedule.notCovered",
    "schedule.prevMonth",
    "schedule.prevWeek",
    "schedule.signInSix",
    "schedule.thisMonth",
    "schedule.thisWeek",
    "schedule.view",
    "schedule.view.month",
    "schedule.view.week",
    "schedule.weekOf",
    "schedule.export",
    "schedule.band.uncertain",
    "schedule.due",
    "schedule.free",
    "schedule.fromEdunex",
    "schedule.join",
    "schedule.lane",
    "schedule.mark.extra",
    "schedule.mark.moved",
    "schedule.mark.overlap",
    "schedule.mark.room",
    "schedule.meeting",
    "schedule.moved.short",
    "schedule.notInSix",
    "schedule.online",
    "schedule.room.none",
    "schedule.uncertain.short",
    "schedule.unread.chip",
    "schedule.window.done",
    "calendar.kind.uts",
    "exam.length",
    "schedule.due.kind",
    "schedule.extra",
    "schedule.handIn",
    "schedule.handIn.unknown",
    "schedule.live",
    "schedule.meetingEdunex",
    "schedule.moved.day",
    "schedule.moved.room",
    "schedule.moved.time",
    "schedule.notInSix.long",
    "schedule.openCourse",
    "schedule.openExam",
    "schedule.openTask",
    "schedule.overlapWith",
    "schedule.presenceOpen",
    "schedule.presenceOpen.closes",
    "schedule.record",
    "schedule.room.fromSix",
    "schedule.uncertain.check",
    "schedule.uncertain.during",
    "schedule.unread.hint",
    "schedule.unread.title",
    "schedule.unread.open",
    "schedule.window.kind",
    "schedule.window.only",
    "schedule.window.recorded",
    "schedule.window.six",
    "schedule.due.short",
    "schedule.month.clashAt",
    "schedule.month.clashes",
    "schedule.month.classes",
    "schedule.month.due",
    "schedule.month.exam",
    "schedule.month.extra",
    "schedule.month.meetings",
    "schedule.month.moved",
    "schedule.month.nothing",
    "schedule.month.outside",
    "schedule.month.overlap",
    "schedule.month.showWeek",
    "schedule.month.uncertain",
    "schedule.more",
    "schedule.unread.short",
    "sixPage.changed",
    "sixPage.changedSince",
    "sixPage.openSix",
];

fn wib(iso: &str) -> f64 {
    let n = |r: std::ops::Range<usize>| edunex_core::js::number(&iso[r]);
    edunex_core::js::date_utc(n(0..4), n(5..7) - 1.0, n(8..10), n(11..13), n(14..16), 0.0)
        - 7.0 * 3_600_000.0
}

/// The demo with what it doesn't have: a class moved to another day and room, one in another room, extra
/// meetings, a class without a room, two clashes a day, a window with a Task the app doesn't know and one already
/// recorded, a class SIX shows that the app couldn't read, more than three things on a day.
fn everything() -> World {
    scenario(|json| {
        let all = json["datasets"].as_array_mut().unwrap();
        let schedule = all
            .iter_mut()
            .find(|d| d["name"] == "six.schedule")
            .unwrap();
        let list = schedule["value"].as_array_mut().unwrap();
        let session = |id: &str, code: &str, start: &str, minutes: f64, room: Value| {
            let at = wib(start);
            json!({"id": id, "courseCode": code, "courseName": code, "start": at, "end": at + minutes * 60_000.0,
                   "activity": "Kuliah", "room": room})
        };
        // KU5014 meets Thursdays 16:00: none on Thu 29 Oct, one on Fri 30 Oct (moved day) in another room.
        list.retain(|s| {
            !(s["courseCode"] == "KU5014" && s["start"].as_f64() == Some(wib("2026-10-29T16:00")))
        });
        list.push(session(
            "x1",
            "KU5014",
            "2026-10-30T13:00",
            110.0,
            json!("9009"),
        ));
        // DK4073 at its usual time in another room; PL3002 an extra Friday meeting without a room.
        for s in list.iter_mut() {
            if s["courseCode"] == "DK4073" && s["start"].as_f64() == Some(wib("2026-10-22T11:00")) {
                s["room"] = json!("9999");
            }
        }
        list.push(session(
            "x2",
            "PL3002",
            "2026-10-23T13:00",
            90.0,
            Value::Null,
        ));
        list.push(session(
            "x3",
            "II4091",
            "2026-10-23T13:30",
            60.0,
            json!("7602"),
        ));
        list.push(session(
            "x4",
            "PL3032",
            "2026-10-23T13:45",
            60.0,
            json!("7602"),
        ));
        let unread = all.iter_mut().find(|d| d["name"] == "six.scheduleUnread");
        let row = json!([{"day": "2026-10-23", "row": "13:00 - 15:00 ?? Kuliah", "code": null}]);
        match unread {
            Some(u) => u["value"] = row,
            None => all.push(json!({"name": "six.scheduleUnread", "value": row})),
        }
        let presence = all
            .iter_mut()
            .find(|d| d["name"] == "edunex.presence")
            .unwrap();
        let ii = presence["value"]["II4091"].as_array_mut().unwrap();
        let mut unknown = ii[0].clone();
        unknown["id"] = json!(999001);
        unknown["opensAt"] = json!(wib("2026-10-23T08:00"));
        unknown["closesAt"] = json!(wib("2026-10-23T23:00"));
        unknown["countsBy"] = json!([{"kind": "assignment", "id": "424242"}]);
        let mut recorded = unknown.clone();
        recorded["id"] = json!(999002);
        recorded["countsBy"] = json!([{"kind": "assignment", "id": "117003"}]);
        recorded["recorded"] = json!({"present": true, "at": wib("2026-10-23T09:00")});
        ii.push(unknown);
        ii.push(recorded);
    })
}

#[test]
fn every_word_the_react_screens_use_is_used() {
    super::world::ASKED.with(|a| a.borrow_mut().clear());
    let worlds = [
        demo(),
        everything(),
        scenario(signed_out_of_six),
        scenario(|json| World::with_changed_page(json, &["six.schedule"])),
    ];
    for world in &worlds {
        for lang in [Lang::Id, Lang::En] {
            let w = words(world, lang);
            for view in [View::Week, View::Month] {
                for monday in [
                    "2026-10-05",
                    "2026-10-12",
                    "2026-10-19",
                    "2026-10-26",
                    "2027-03-01",
                ] {
                    let month = Some(monday[..7].to_string());
                    jadwal(
                        world,
                        &w,
                        &Place {
                            view,
                            week: Some(monday.into()),
                            month,
                        },
                    );
                }
            }
        }
    }
    let asked = super::world::ASKED.with(|a| a.borrow().clone());
    let missing: Vec<&&str> = REACT_KEYS.iter().filter(|k| !asked.contains(**k)).collect();
    assert!(missing.is_empty(), "never asked for: {missing:?}");
}

#[test]
fn the_crafted_month_shows_moves_extras_unread_and_more() {
    let world = everything();
    let place = Place {
        view: View::Month,
        week: None,
        month: None,
    };
    let j = jadwal(&world, &words(&world, Lang::Id), &place);
    let m = j.month.unwrap();
    let cell = |day: &str| m.cells.iter().find(|c| c.day == day).unwrap().clone();
    let friday = cell("2026-10-23");
    assert_eq!(friday.lines[0].text, "Kuliah belum terbaca");
    assert!(!friday.more.is_empty());
    assert!(friday.clash_loud.contains("bentrok") || friday.clash_loud.starts_with("Bentrok"));
    let thirty = cell("2026-10-30");
    assert!(
        thirty
            .lines
            .iter()
            .any(|l| l.icon == Some(Glyph::History) && l.text == "KU5014")
    );
}
