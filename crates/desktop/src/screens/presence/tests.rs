//! Presensi's view model against what Electron's screen shows for the demo (crates/desktop/shots/schedule/
//! electron-presence-*.webp) and the states in docs/scenarios.md, plus the bug ledger's rules as properties.

use super::labels::{BarTone, Tone};
use super::view::{PresenceView, RowAction, Side, build};
use crate::screens::schedule::world::World;
use crate::vm::Lang;
use edunex_core::attendance_health::PresenceGroup;
use proptest::prelude::*;
use serde_json::{Value, json};

fn demo(lang: Lang) -> PresenceView {
    build(&World::from_json(&World::demo_json()), lang, false)
}

fn of(json: &Value, lang: Lang) -> PresenceView {
    build(&World::from_json(json), lang, false)
}

fn row<'a>(v: &'a PresenceView, code: &str) -> &'a super::view::Row {
    v.groups
        .iter()
        .flat_map(|g| &g.rows)
        .find(|r| r.code == code)
        .unwrap_or_else(|| panic!("no row {code}"))
}

fn budget(r: &super::view::Row) -> (String, String, Tone) {
    match &r.side {
        Side::Budget {
            bold,
            share,
            bold_tone,
            ..
        } => (bold.clone(), share.clone(), *bold_tone),
        other => panic!("{} has no budget: {other:?}", r.code),
    }
}

#[test]
fn the_demo_reads_as_electrons_presensi() {
    let v = demo(Lang::Id);
    assert_eq!(v.title, "Presensi");
    assert!(!v.loading);
    assert_eq!(
        v.day_line,
        "Hari ini, hanya PL3002 yang masih ada jatah absen."
    );
    let targets = v.targets.as_ref().expect("the Targets button");
    assert_eq!(
        (targets.label.as_str(), targets.value.as_str()),
        ("Target", "80%")
    );
    // The key shows on a first visit; its info button only once it's closed.
    assert!(v.key.is_some());
    assert_eq!(v.key_button, None);
    let key = v.key.as_ref().unwrap();
    assert_eq!(
        key.lead,
        "Tiap kotak = 1 kali boleh tidak hadir, dan kehadiranmu tetap 80%."
    );
    let words: Vec<(&str, &str)> = key
        .examples
        .iter()
        .map(|e| (e.word.as_str(), e.means.as_str()))
        .collect();
    assert_eq!(
        words,
        [
            ("sisa 2×", "Boleh absen 2× lagi"),
            ("habis", "Hadiri semua sisanya"),
            ("lewat batas 1×", "80% tak bisa lagi tercapai")
        ]
    );
    // What needs the Student now: PL3002's Edunex window, and today's clash.
    assert!(v.sign_in.is_none());
    assert_eq!(v.windows.len(), 1);
    let window = &v.windows[0];
    assert_eq!(
        (window.title.as_str(), window.closes.as_str()),
        ("Isi Presensi", "tutup 09:30")
    );
    assert_eq!(window.meta, ["PL3002"]);
    assert_eq!(window.button, "Catat di Edunex");
    assert!(window.primary);
    assert_eq!(v.clashes.len(), 1);
    assert_eq!(
        v.clashes[0].title,
        "PL3032 dan KU5014 bentrok hari ini, 16:00–16:30"
    );
    assert_eq!(v.clashes[0].answer, "Pilih PL3032");
    // The groups, in order, with their counts.
    let groups: Vec<(&str, usize)> = v
        .groups
        .iter()
        .map(|g| (g.title.as_str(), g.rows.len()))
        .collect();
    assert_eq!(
        groups,
        [
            ("Tak bisa lagi capai 80%", 1),
            ("Jatah absen habis", 2),
            ("Masih ada jatah absen", 2)
        ]
    );
    let codes: Vec<Vec<&str>> = v
        .groups
        .iter()
        .map(|g| g.rows.iter().map(|r| r.code.as_str()).collect())
        .collect();
    assert_eq!(
        codes,
        [
            vec!["KU5014"],
            vec!["DK4073", "PL3032"],
            vec!["PL3002", "II4091"]
        ]
    );
    // Each row as Electron draws it.
    let ku = row(&v, "KU5014");
    assert_eq!(ku.name, "Teknik Penyelesaian Masalah Terstruktur");
    assert_eq!(ku.meta, ["Hari ini, 16:00–17:50", "9134"]);
    assert_eq!(
        budget(ku),
        (
            "lewat batas 1×".into(),
            "Kehadiran 33%".into(),
            Tone::Danger
        )
    );
    let line = ku.line.as_ref().unwrap();
    assert_eq!(line.statuses[0].text, "Cek ke dosen");
    let actions: Vec<&str> = line
        .actions
        .iter()
        .map(|a| match a {
            RowAction::Six { text, .. } | RowAction::Target { text, .. } => text.as_str(),
        })
        .collect();
    assert_eq!(actions, ["Buka jadwal di SIX", "Ubah target"]);
    let dk = row(&v, "DK4073");
    assert_eq!(dk.meta, ["Hari ini, 11:00–12:59", "TVST C"]);
    // No absences left: the heading says it, so the bar says it alone.
    assert_eq!(
        budget(dk),
        ("".into(), "Kehadiran 66%".into(), Tone::Warning)
    );
    assert_eq!(
        row(&v, "PL3032").meta,
        ["Hari ini, 15:00–16:30", "R.SG PWK LT.6"]
    );
    assert_eq!(budget(row(&v, "PL3032")).1, "Kehadiran 57%");
    let pl = row(&v, "PL3002");
    assert_eq!(
        pl.meta,
        ["Sedang berlangsung sampai 10:00", "R.SG PWK LT.6"]
    );
    assert_eq!(
        budget(pl),
        ("sisa 1×".into(), "Kehadiran 85%".into(), Tone::Plain)
    );
    assert_eq!(
        pl.line.as_ref().unwrap().statuses[0].text,
        "Tandai Hadir belum muncul"
    );
    let ii = row(&v, "II4091");
    assert_eq!(ii.meta, ["Jum 16 Okt, 15:00–23:00"]);
    assert_eq!(
        budget(ii),
        ("sisa 2×".into(), "Kehadiran 100%".into(), Tone::Plain)
    );
    assert_eq!(
        ii.line.as_ref().unwrap().statuses[0].text,
        "Tandai Hadir, lalu kumpulkan Tugas 02 Bab II sebelum 23:59"
    );
    assert_eq!(v.how.as_ref().unwrap().title, "Cara menghitungnya");
}

#[test]
fn in_english_too() {
    let v = demo(Lang::En);
    assert_eq!(v.title, "Presence");
    assert_eq!(v.day_line, "Only PL3002 has an absence to spare today.");
    assert_eq!(budget(row(&v, "PL3002")).1, "Attendance 85%");
}

#[test]
fn closing_the_key_puts_it_behind_the_headers_info_button() {
    let v = build(&World::from_json(&World::demo_json()), Lang::Id, true);
    assert!(v.key.is_none());
    assert_eq!(v.key_button.as_deref(), Some("Cara baca jatah absen"));
}

/// docs/scenarios.md, "signed out": SIX signed out with nothing of it kept.
fn signed_out() -> Value {
    let mut json = World::demo_json();
    World::with_source(&mut json, "six", "signed-out");
    World::with_dataset(&mut json, "six.courses", Value::Null);
    json
}

#[test]
fn signed_out_of_six_it_offers_the_way_in_and_lists_the_courses() {
    let v = of(&signed_out(), Lang::Id);
    let sign_in = v.sign_in.as_ref().expect("the SIX sign-in card");
    assert_eq!(sign_in.title, "Jatah absen dihitung dari SIX");
    assert_eq!(sign_in.button, "Masuk ke SIX");
    // A window is open: its button is the loud one, the sign-in's quiet.
    assert!(sign_in.quiet);
    assert_eq!(v.day_line, "");
    assert!(v.targets.is_none() && v.key.is_none());
    assert_eq!(v.groups.len(), 1);
    assert_eq!(v.groups[0].group, PresenceGroup::Courses);
    assert_eq!(v.groups[0].title, "Mata kuliah");
    // Without SIX nobody can say the window counts: worth doing, said calmly.
    assert_eq!(v.windows[0].meta, ["PL3002", "belum pasti dihitung"]);
    assert!(!v.windows[0].primary);
    assert!(
        v.groups[0]
            .rows
            .iter()
            .all(|r| r.side == Side::None && r.line.is_none())
    );
}

#[test]
fn offline_it_keeps_what_it_last_read() {
    let mut json = World::demo_json();
    World::with_source(&mut json, "six", "offline");
    let v = of(&json, Lang::Id);
    assert!(v.sign_in.is_none());
    assert_eq!(
        v.day_line,
        "Hari ini, hanya PL3002 yang masih ada jatah absen."
    );
}

#[test]
fn six_changed_says_so_above_and_keeps_the_rows() {
    let mut json = World::demo_json();
    World::with_changed_page(&mut json, &["six.courses"]);
    let v = of(&json, Lang::Id);
    let note = v.six_note.as_ref().expect("the SIX page note");
    assert_eq!(
        note.title,
        edunex_core::translate(edunex_core::Lang::Id, "sixPage.changed", &[])
    );
    assert_eq!(v.groups.len(), 3);
}

#[test]
fn empty_says_why_and_loading_shows_the_shape() {
    let mut json = World::demo_json();
    json["derived"]["termCourses"] = json!([]);
    // No course anywhere: neither the shell's nor Edunex's list (the fallback off the demo).
    World::with_dataset(&mut json, "edunex.courses", Value::Null);
    let v = of(&json, Lang::Id);
    assert_eq!(
        v.empty,
        Some((
            "Belum ada mata kuliah semester ini".into(),
            "Mata kuliahmu muncul di sini setelah SIX mencantumkan kelasmu semester ini.".into()
        ))
    );
    assert!(v.groups.is_empty() && v.how.is_none());
    // SIX changed its course table: the note says why there's nothing to list, not the empty state.
    World::with_changed_page(&mut json, &["six.courses"]);
    assert_eq!(of(&json, Lang::Id).empty, None);
    // Nothing known yet: loading.
    let mut json = World::demo_json();
    json["derived"]["termCourses"] = json!([]);
    World::with_dataset(&mut json, "edunex.courses", Value::Null);
    World::with_dataset(&mut json, "six.courses", Value::Null);
    assert!(of(&json, Lang::Id).loading);
}

/// Every word the React screen and its parts use is used here, but the Targets panel's steppers and the course
/// page's own target control (not on this screen in the desktop app yet) and the bar's label over a card.
#[test]
fn every_string_key_the_react_screen_uses_is_used() {
    let sources = [
        include_str!("../../../../../src/app/screens/presence.tsx"),
        include_str!("../../../../../src/app/attendance-labels.ts"),
        include_str!("../../../../../src/app/attendance-parts.tsx"),
    ];
    let mine = [include_str!("view.rs"), include_str!("labels.rs")].concat();
    let key = regex::Regex::new(r#""((?:presence|home|nav|settings|schedule)\.[a-zA-Z0-9_.]+)""#)
        .unwrap();
    let not_yet = [
        "presence.bar.label",
        "presence.target",
        "presence.target.course",
        "presence.target.followsDefault",
        "presence.target.for",
        "presence.target.lower",
        "presence.target.lowerFor",
        "presence.target.ownSet",
        "presence.target.raise",
        "presence.target.raiseFor",
        "presence.target.useDefault",
        "presence.targets.useDefault",
        "presence.targets.useDefaultFor",
    ];
    let mut missing = Vec::new();
    for source in sources {
        for found in key.captures_iter(source) {
            let k = &found[1];
            // "settings.update" is the bridge's call, not a word.
            if !edunex_core::strings::has_key(k) {
                continue;
            }
            let dynamic = k.starts_with("presence.action.") && mine.contains("presence.action.{}");
            if !mine.contains(&format!("\"{k}\"")) && !dynamic && !not_yet.contains(&k) {
                missing.push(k.to_string());
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "keys not used: {missing:?}");
}

// ---------------------------------------------------------------- the bug ledger's rules

/// The demo with one course's SIX count replaced.
fn with_count(code: &str, attended: f64, held: f64) -> Value {
    let mut json = World::demo_json();
    let mut courses = World::from_json(&json).raw("six.courses").clone();
    for c in courses.as_array_mut().unwrap() {
        if c["code"] == code {
            c["attendance"] = json!({ "attended": attended, "held": held });
        }
    }
    World::with_dataset(&mut json, "six.courses", courses);
    json
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 47ff153d fix(presence): each course shows its attendance so far (SIX's percent, attended of held); only the
    /// absences past the course's limit are red, the allowance used up to it amber.
    #[test]
    fn fix_47ff153d_attendance_so_far_and_only_whats_past_the_limit_is_red(
        code in prop::sample::select(vec!["DK4073", "II4091", "KU5014", "PL3002", "PL3032"]),
        held in 1u32..16,
        missed in 0u32..16,
    ) {
        let attended = held.saturating_sub(missed) as f64;
        let held = held as f64;
        let v = of(&with_count(code, attended, held), Lang::Id);
        let r = row(&v, code);
        if let Side::Budget { bar, share, share_said, bold_tone, .. } = &r.side {
            let percent = ((attended / held) * 100.0 + 1e-9).floor();
            prop_assert_eq!(share, &format!("Kehadiran {percent}%"));
            prop_assert!(share_said.contains(&format!("({attended} dari {held})")), "{}", share_said);
            if let Some(bar) = bar {
                // The used part is grey or amber, never red; only what's past the limit is.
                prop_assert_ne!(bar.used_tone, BarTone::Danger);
                prop_assert!(bar.used <= bar.allowed);
                prop_assert_eq!(bar.over > 0.0, *bold_tone == Tone::Danger);
                prop_assert_eq!(bar.used_tone == BarTone::Warning, bar.over > 0.0 || (bar.used == bar.allowed && bar.allowed > 0.0));
            }
        } else {
            prop_assert!(false, "{} has no attendance on its row: {:?}", code, r.side);
        }
    }

    /// 89e45cf2 fix: a screen that needs SIX offers a SIX sign-in button while SIX is signed out, never an empty screen.
    #[test]
    fn fix_89e45cf2_signed_out_offers_the_six_sign_in_never_an_empty_screen(
        drop in prop::collection::vec(prop::sample::select(vec![
            "six.schedule", "six.student", "six.checkIn", "six.countLog", "six.classResults",
            "six.scheduleUnread", "edunex.presence", "edunex.tasks", "itb.calendar",
        ]), 0..6),
        english in any::<bool>(),
    ) {
        let mut json = signed_out();
        for name in drop {
            World::with_dataset(&mut json, name, Value::Null);
        }
        let lang = if english { Lang::En } else { Lang::Id };
        let v = of(&json, lang);
        let sign_in = v.sign_in.as_ref();
        prop_assert!(sign_in.is_some(), "no sign-in while signed out of SIX");
        let want = edunex_core::translate(if english { edunex_core::Lang::En } else { edunex_core::Lang::Id }, "presence.signInSix", &[]);
        prop_assert_eq!(&sign_in.unwrap().button, &want);
        prop_assert!(!v.groups.is_empty() || v.empty.is_some());
    }

    /// 7e703ad1 fix(ui): a line of facts joined with " · " never starts or ends with the separator, nor doubles it,
    /// whichever facts are empty.
    #[test]
    fn fix_7e703ad1_a_rows_facts_never_start_end_or_double_the_separator(
        rooms in prop::collection::vec(prop::sample::select(vec!["", " ", "9134", "R.SG PWK LT.6"]), 1..40),
        english in any::<bool>(),
    ) {
        let mut json = World::demo_json();
        let mut schedule = World::from_json(&json).raw("six.schedule").clone();
        for (i, s) in schedule.as_array_mut().unwrap().iter_mut().enumerate() {
            let room = rooms[i % rooms.len()];
            s["room"] = if room.is_empty() { Value::Null } else { json!(room) };
        }
        World::with_dataset(&mut json, "six.schedule", schedule);
        let v = of(&json, if english { Lang::En } else { Lang::Id });
        let lines = v
            .groups
            .iter()
            .flat_map(|g| &g.rows)
            .map(|r| r.meta.clone())
            .chain(v.windows.iter().map(|w| w.meta.clone()));
        for meta in lines {
            let joined = meta.join(" · ");
            prop_assert!(meta.iter().all(|p| !p.trim().is_empty()), "an empty fact: {:?}", meta);
            prop_assert!(!joined.starts_with(" ·") && !joined.ends_with("· ") && !joined.contains("·  ·"), "{}", joined);
        }
    }
}
