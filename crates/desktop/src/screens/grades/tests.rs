//! Nilai's view model against Electron's window on the demo (crates/desktop/shots/schedule/electron-grades-*)
//! and the states in docs/scenarios.md (signed out of SIX, SIX changed, offline, empty), plus the ledger's
//! fixes held as properties.

use super::vm::{self, GradeCell, Grades, Page, RecordPage, State, Tone, WithoutSix};
use crate::screens::schedule::world::{Words, World};
use crate::vm::Lang;
use proptest::prelude::*;
use serde_json::{Value, json};

fn build(json: &Value, lang: Lang, state: &State) -> Grades {
    let world = World::from_json(json);
    let words = Words::new(lang, world.now);
    vm::build(&world, &words, state)
}

fn demo(lang: Lang) -> Grades {
    build(&World::demo_json(), lang, &State::default())
}

fn record(g: &Grades) -> &RecordPage {
    match &g.page {
        Page::Record(p) => p,
        Page::WithoutSix(_) => panic!("expected SIX's record"),
    }
}

fn without(g: &Grades) -> &WithoutSix {
    match &g.page {
        Page::WithoutSix(p) => p,
        Page::Record(_) => panic!("expected the page without SIX"),
    }
}

/// The demo signed out of SIX, with nothing of SIX kept (the engine clears SIX's datasets on sign-out).
fn signed_out() -> Value {
    let mut json = World::demo_json();
    for name in [
        "six.student",
        "six.countLog",
        "six.classResults",
        "six.courses",
        "six.scheduleUnread",
        "six.schedule",
        "six.scheduleMonths",
        "six.checkIn",
        "six.krs",
        "six.bills",
        "six.transcript",
        "six.progress",
        "six.curriculum",
    ] {
        World::with_dataset(&mut json, name, Value::Null);
    }
    World::with_source(&mut json, "six", "signed-out");
    json
}

#[test]
fn the_standing_says_the_ipk_and_the_facts_beside_it_as_electron_does() {
    let g = demo(Lang::Id);
    assert_eq!(g.title, "Nilai");
    assert!(!g.hidden);
    let p = record(&g);
    assert_eq!(p.standing.label, "IPK-mu");
    assert_eq!(p.standing.ipk, "3,26");
    assert_eq!(p.standing.eye.as_deref(), Some("Sembunyikan nilai"));
    let facts: Vec<(&str, &str, Vec<&str>)> = p
        .standing
        .facts
        .iter()
        .map(|f| {
            (
                f.label.as_str(),
                f.value.as_str(),
                f.hint.iter().map(|h| h.text.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        facts,
        [
            (
                "Perkiraan saat lulus",
                "3,30",
                vec!["Sangat memuaskan", "Lulus Smt 8"]
            ),
            ("SKS lulus", "125", vec!["dari 144"]),
            ("IP semester lalu", "3,27", vec!["+0,17"]),
            ("IPK tertinggi yang mungkin", "3,39", vec![]),
        ]
    );
    // What's behind each figure, a tooltip away.
    let grad = &p.standing.facts[0];
    assert_eq!(
        grad.why, None,
        "the honors outlook sits behind the predicate"
    );
    assert_eq!(
        grad.hint[0].why.as_deref(),
        Some(
            "Cum laude (≥ 3,50) sudah di luar jangkauan. Tiap nilai bagus tetap menaikkan IPK-mu."
        )
    );
    assert_eq!(grad.hint[0].tone, Tone::Plain);
    assert_eq!(
        p.standing.facts[2].hint[0].why.as_deref(),
        Some("Smt 6 dibanding Smt 5 (3,10)")
    );
    assert_eq!(
        p.standing.facts[3].why.as_deref(),
        Some("Jika semua A di 26 SKS tersisa")
    );
    assert!(p.six_note.is_none() && p.unread.is_none() && p.disagreement.is_none());
}

#[test]
fn the_chart_runs_from_smt_1_to_smt_8_with_the_estimate_dashed_and_the_target() {
    let g = demo(Lang::Id);
    let p = record(&g);
    assert_eq!(p.chart_title, "IP dan IPK per semester");
    assert_eq!(p.to_planner, "Atur di Rencana studi");
    let c = p.chart.as_ref().expect("a chart");
    assert_eq!(
        c.columns,
        [
            "Smt 1", "Smt 2", "Smt 3", "Smt 4", "Smt 5", "Smt 6", "Smt 7", "Smt 8"
        ]
    );
    let labels: Vec<&str> = c.gridlines.iter().map(|(_, l)| l.as_str()).collect();
    assert_eq!(labels, ["2,00", "2,50", "3,00", "3,50", "4,00"]);
    assert_eq!(c.estimate_from, Some(6));
    assert_eq!(c.target, Some((3.5, "Target 3,50".to_string())));
    assert_eq!(c.ipk[0], Some(3.69));
    assert_eq!(c.ipk[7], Some(3.3));
    assert_eq!(c.ip[5], Some(3.27));
    assert_eq!(
        (
            c.ipk_name.as_str(),
            c.ip_name.as_str(),
            c.estimate.as_deref()
        ),
        ("IPK", "IP semester", Some("Perkiraan"))
    );
    assert_eq!(p.honors_sentence, None, "said behind the IPK at graduation");
    assert_eq!(p.without_what_ifs, None);
}

#[test]
fn this_semester_is_a_what_if_with_one_target_and_what_it_needs() {
    let g = demo(Lang::Id);
    let t = record(&g).this_term.as_ref().expect("this semester");
    assert_eq!(t.title, "Semester ini");
    assert_eq!(
        t.description.as_deref(),
        Some("Perkiraan nilaimu · ubah untuk mencoba")
    );
    let rows: Vec<(&str, &str, &str)> = t
        .rows
        .iter()
        .map(|r| (r.code.as_str(), r.name.as_str(), r.meta.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("DK4073", "Komunikasi Pemasaran", "3 SKS"),
            ("II4091", "Proposal Tugas Akhir", "2 SKS"),
            ("KU5014", "Teknik Penyelesaian Masalah Terstruktur", "3 SKS"),
            ("PL3002", "Ekonomi dan Inovasi dalam Perencanaan", "3 SKS"),
            ("PL3032", "Ekonomi Infrastruktur dan Transportasi", "3 SKS"),
        ]
    );
    for r in &t.rows {
        assert_eq!(
            r.grade,
            GradeCell::Select {
                value: 1,
                guess: true,
                label: format!("Perkiraan nilai {}", r.code),
                masked: false,
            },
            "AB, the Student's usual level, dashed until they pick"
        );
        assert_eq!(r.need_said, format!("Butuh berapa? {}", r.code));
    }
    assert_eq!(t.ipk_after_label, "IPK setelah semester ini");
    assert_eq!(t.ipk_after, "3,29");
    assert_eq!(t.target.label, "Target IPK");
    assert_eq!(t.target.picks, ["3,00", "3,50", "3,75"]);
    assert_eq!(t.target.picked, Some(1));
    assert_eq!(t.target.other_placeholder, "Lainnya");
    assert_eq!(
        t.need.text,
        "IPK 3,50 belum terkejar semester ini, walau semua A."
    );
    assert_eq!(
        t.edunex_note.as_deref(),
        Some("Nilai Edunex belum dirilis. “0.00 · E” di Edunex bukan nilaimu.")
    );
    let notes: Vec<&str> = t.notes.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(
        notes,
        ["Isi kuesioner 30 Nov–11 Des", "Batas nilai akhir 8 Jan"]
    );
    assert_eq!(t.questionnaire_now, None);
}

#[test]
fn the_transcript_lists_each_past_semester_closed_with_its_ip() {
    let g = demo(Lang::Id);
    let p = record(&g);
    assert_eq!(p.transcript_title, "Transkrip");
    let terms: Vec<(&str, &str, bool)> = p
        .transcript
        .iter()
        .map(|t| (t.name.as_str(), t.ip.as_str(), t.open))
        .collect();
    assert_eq!(
        terms,
        [
            ("Smt 1 · 2023/2024 Ganjil", "IP 3,69", false),
            ("Smt 2 · 2023/2024 Genap", "IP 3,17", false),
            ("Smt 3 · 2024/2025 Ganjil", "IP 3,17", false),
            ("Smt 4 · 2024/2025 Genap", "IP 3,24", false),
            ("Smt 5 · 2025/2026 Ganjil", "IP 3,10", false),
            ("Smt 6 · 2025/2026 Genap", "IP 3,27", false),
        ]
    );
    let opened = build(
        &World::demo_json(),
        Lang::Id,
        &State {
            open: Some("2023-1".into()),
            ..State::default()
        },
    );
    let first = &record(&opened).transcript[0];
    assert!(first.open);
    assert_eq!(first.courses[0].code, "FI1101");
    assert_eq!(first.courses[0].sks, "4 SKS");
    assert_eq!(first.courses[0].grade.as_deref(), Some("A"));
    assert!(first.courses.iter().all(|c| c.tags.is_empty()));
}

#[test]
fn in_english_the_same_page_in_its_words() {
    let g = demo(Lang::En);
    assert_eq!(g.title, "Grades");
    let p = record(&g);
    assert_eq!(p.standing.label, "Your IPK");
    assert_eq!(p.standing.ipk, "3.26");
    let labels: Vec<&str> = p.standing.facts.iter().map(|f| f.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Expected at graduation",
            "SKS passed",
            "Last semester IP",
            "Highest possible IPK"
        ]
    );
    assert_eq!(p.standing.facts[0].hint[0].text, "Very satisfactory");
    assert_eq!(p.standing.facts[0].hint[1].text, "Graduate Sem 8");
    let t = p.this_term.as_ref().expect("this semester");
    assert_eq!(
        t.need.text,
        "3.50 can't be reached this semester, even with straight A's."
    );
    assert_eq!(p.transcript[0].name, "Sem 1 · 2023/2024 Odd");
}

#[test]
fn picking_grades_and_a_target_works_the_figures_out_again() {
    let json = World::demo_json();
    let world = World::from_json(&json);
    let record = vm::record_of(&world).expect("record");
    let mut state = State::default();
    let (mut plan, _) = vm::plans(&world, &record, &state);
    for code in ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"] {
        plan.expected
            .insert(code.into(), edunex_core::models::Letter::A);
    }
    plan.target = Some(3.0);
    state.plan = Some(plan);
    let g = build(&json, Lang::Id, &state);
    let t = record_page_term(&g);
    assert_eq!(t.ipk_after, "3,34");
    assert_eq!(t.target.picked, Some(0));
    assert!(matches!(
        t.rows[0].grade,
        GradeCell::Select {
            value: 0,
            guess: false,
            ..
        }
    ));
    // Straight A's expected: 3,00 holds even with straight D's (said as safe, never "you need a D").
    assert_eq!(
        t.need.text,
        "Sudah aman. Nilai D semua pun tetap mencapai 3,00."
    );
    assert_eq!(t.need.tone, Tone::Success);
    // Typing another target: a valid one counts, one out of range is said and never counted.
    let typing = State {
        typing: Some("4,5".into()),
        ..state.clone()
    };
    let g = build(&json, Lang::Id, &typing);
    let t = record_page_term(&g);
    assert_eq!(
        t.target.invalid.as_deref(),
        Some("Isi target antara 2,00 dan 4,00.")
    );
    assert_eq!(t.target.other_text, "4,5");
}

fn record_page_term(g: &Grades) -> &vm::ThisTerm {
    record(g).this_term.as_ref().expect("this semester")
}

#[test]
fn hidden_grades_leave_dots_in_the_figures_place_and_one_line_where_the_grades_were() {
    let mut json = World::demo_json();
    json["settings"]["hideGrades"] = json!(true);
    let g = build(&json, Lang::Id, &State::default());
    assert!(g.hidden);
    let p = record(&g);
    assert_eq!(p.standing.ipk, "•••");
    assert_eq!(p.standing.ipk_said, "IPK disembunyikan");
    assert_eq!(p.standing.eye.as_deref(), Some("Tampilkan nilai"));
    let values: Vec<&str> = p.standing.facts.iter().map(|f| f.value.as_str()).collect();
    assert_eq!(values, ["•••", "125", "•••", "•••"]);
    assert!(
        p.standing.facts[0]
            .hint
            .iter()
            .all(|h| h.text != "Sangat memuaskan")
    );
    assert_eq!(
        p.hidden_line,
        Some((
            "Nilai disembunyikan".into(),
            "Tampilkan".into(),
            "Tampilkan nilai".into()
        ))
    );
    assert!(p.chart.is_none() && p.this_term.is_none() && p.transcript.is_empty());
    // The eye shows them again, for as long as the app is open.
    let shown = build(
        &json,
        Lang::Id,
        &State {
            hidden: Some(false),
            ..State::default()
        },
    );
    assert_eq!(record(&shown).standing.ipk, "3,26");
}

#[test]
fn signed_out_of_six_the_terms_courses_from_edunex_and_the_way_in() {
    let g = build(&signed_out(), Lang::Id, &State::default());
    let p = without(&g);
    let needed = p.needed.as_ref().expect("what SIX unlocks");
    assert_eq!(needed.title, "Transkrip & IPK butuh SIX");
    assert_eq!(
        needed.body,
        "Masuk ke SIX untuk melihat IPK, transkrip, dan perkiraan IPK saat lulus."
    );
    assert_eq!(needed.sign_in.as_deref(), Some("Masuk ke SIX"));
    assert_eq!(p.courses_title, "Mata kuliah semester ini");
    assert_eq!(
        p.courses_hint,
        "Dari Edunex. Belum ada nilai yang dirilis. Hitung nilai yang kamu butuhkan di tiap mata kuliah."
    );
    assert_eq!(p.eye, None);
    let rows: Vec<(&str, &str)> = p
        .courses
        .iter()
        .map(|r| (r.code.as_str(), r.trailing.as_str()))
        .collect();
    assert_eq!(
        rows,
        [
            ("DK4073", "Butuh berapa?"),
            ("II4091", "Butuh berapa?"),
            ("KU5014", "Butuh berapa?"),
            ("PL3002", "Butuh berapa?"),
            ("PL3032", "Butuh berapa?"),
        ]
    );
    assert!(p.courses.iter().all(|r| r.meta.is_empty()));
}

#[test]
fn an_edunex_grade_is_said_on_its_row_and_hidden_with_the_others() {
    let mut json = signed_out();
    let mut outline = World::from_json(&json).raw("edunex.outline").clone();
    outline["PL3002"]["grade"] = json!({ "total": 81.25, "letter": "A" });
    World::with_dataset(&mut json, "edunex.outline", outline);
    let g = build(&json, Lang::Id, &State::default());
    let p = without(&g);
    assert_eq!(p.courses[3].meta, "Edunex 81,3 · A");
    assert_eq!(p.courses[0].meta, "Nilai belum dirilis di Edunex");
    assert_eq!(p.eye.as_deref(), Some("Sembunyikan nilai"));
    let hidden = build(
        &json,
        Lang::Id,
        &State {
            hidden: Some(true),
            ..State::default()
        },
    );
    assert_eq!(without(&hidden).courses[3].meta, "Edunex ••• · •••");
}

#[test]
fn six_changed_its_transcript_page_said_with_when_the_data_is_from() {
    let mut json = World::demo_json();
    World::with_changed_page(&mut json, &["six.transcript"]);
    let g = build(&json, Lang::Id, &State::default());
    let note = record(&g).six_note.as_ref().expect("the note");
    assert_eq!(note.title, "SIX mengubah halaman ini");
    assert!(note.body.starts_with("Data dari "), "{}", note.body);
    assert!(note.body.ends_with(" tetap ditampilkan."));
    assert_eq!(note.button, "Buka di SIX");
    // Changed before it was ever read: the note instead of waiting for SIX.
    let mut never = json.clone();
    World::with_dataset(&mut never, "six.transcript", Value::Null);
    let g = build(&never, Lang::Id, &State::default());
    let p = without(&g);
    assert_eq!(
        p.six_note.as_ref().map(|n| n.body.as_str()),
        Some("Bagian ini belum bisa dibaca dari SIX.")
    );
    assert!(p.needed.is_none());
}

#[test]
fn offline_or_connecting_says_so_calmly_without_a_sign_in_button() {
    let mut json = signed_out();
    World::with_source(&mut json, "six", "offline");
    let g = build(&json, Lang::Id, &State::default());
    let needed = without(&g).needed.clone().expect("needed");
    assert_eq!(needed.body, "Muncul lagi setelah SIX tersambung.");
    assert_eq!(needed.sign_in, None);
    World::with_source(&mut json, "six", "connecting");
    let g = build(&json, Lang::Id, &State::default());
    assert_eq!(
        without(&g).needed.as_ref().map(|n| n.body.as_str()),
        Some("Membaca dari SIX…")
    );
    // Offline with SIX's record kept: the record stands.
    let mut kept = World::demo_json();
    World::with_source(&mut kept, "six", "offline");
    assert_eq!(
        record(&build(&kept, Lang::Id, &State::default()))
            .standing
            .ipk,
        "3,26"
    );
}

#[test]
fn empty_nothing_from_edunex_or_six_still_says_what_six_unlocks() {
    let mut json = signed_out();
    json["derived"]["termCourses"] = json!([]);
    // No course anywhere: neither the shell's nor Edunex's list (the fallback off the demo).
    World::with_dataset(&mut json, "edunex.courses", Value::Null);
    let g = build(&json, Lang::Id, &State::default());
    let p = without(&g);
    assert!(p.courses.is_empty());
    assert!(p.needed.as_ref().and_then(|n| n.sign_in.clone()).is_some());
}

#[test]
fn every_word_nilai_shows_in_electron_is_one_its_view_model_says() {
    // The keys grades.tsx, hide-grades.tsx and the parts of plan/ Nilai uses read, by name.
    let sources = [
        include_str!("../../../../../src/app/screens/grades.tsx"),
        include_str!("../../../../../src/app/hide-grades.tsx"),
        include_str!("../../../../../src/app/screens/plan/six-needed.tsx"),
    ];
    let ours = concat!(include_str!("vm.rs"), include_str!("../grades.rs"));
    let key = regex::Regex::new(r#""((?:grades|mobile|plan|planner|curriculum|sixPage|sixRecords|skipped|nav)\.[A-Za-z.\-]+)""#)
        .expect("regex");
    let mut keys: Vec<String> = sources
        .iter()
        .flat_map(|s| key.captures_iter(s).map(|c| c[1].to_string()))
        .collect();
    // From plan/projection.tsx and six-page-note.tsx: only the parts Nilai shows (not the planner's).
    keys.extend(
        [
            "grades.termName",
            "planner.termShort",
            "planner.odd",
            "planner.even",
            "grades.semShort",
            "grades.shortTerm",
            "grades.target",
            "grades.targetOf",
            "grades.targetOther",
            "grades.targetOtherShort",
            "grades.targetRange",
            "grades.targetNone",
            "grades.targetSecured",
            "grades.targetOut",
            "grades.targetSafe",
            "grades.targetNeed",
            "grades.effort.easy",
            "grades.effort.fair",
            "grades.effort.hard",
            "grades.effort.veryHard",
            "grades.honorsNeeds",
            "grades.honorsSecured",
            "grades.honorsOut",
            "grades.chart.ipk",
            "grades.chart.ip",
            "grades.chartLabel",
            "grades.chart.target",
            "grades.estimate",
            "sixPage.changed",
            "sixPage.changedSince",
            "sixPage.changedNever",
            "sixPage.openSix",
            "skipped.title",
            "skipped.blankTitle",
            "skipped.body",
            "skipped.blankBody",
        ]
        .map(String::from),
    );
    // Only words (a place's name, "grades.open", isn't one).
    keys.retain(|k| edunex_core::strings::has_key(k));
    keys.sort();
    keys.dedup();
    let missing: Vec<&String> = keys
        .iter()
        .filter(|k| !ours.contains(&format!("\"{k}\"")))
        .collect();
    assert!(
        missing.is_empty(),
        "keys Nilai's view model never says: {missing:?}"
    );
    assert!(keys.len() > 60, "found {} keys", keys.len());
}

// ------------------------------------------------------------ the ledger's fixes, as properties

fn arb_state() -> impl Strategy<Value = &'static str> {
    prop_oneof![
        Just("signed-out"),
        Just("connecting"),
        Just("live"),
        Just("offline"),
        Just("expired"),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// 89e45cf2 fix: what the real-data tour found. A screen that needs SIX offers a SIX sign-in button while SIX
    /// is signed out, never an empty screen.
    #[test]
    fn fix_89e45cf2_nilai_offers_a_six_sign_in_while_signed_out_never_an_empty_screen(
        six in arb_state(),
        keep_record in any::<bool>(),
        keep_courses in any::<bool>(),
        changed in any::<bool>(),
        lang in prop_oneof![Just(Lang::Id), Just(Lang::En)],
    ) {
        let mut json = if keep_record { World::demo_json() } else { signed_out() };
        World::with_source(&mut json, "six", six);
        if !keep_courses {
            json["derived"]["termCourses"] = json!([]);
        }
        if changed {
            World::with_changed_page(&mut json, &["six.transcript"]);
        }
        let g = build(&json, lang, &State::default());
        // Never empty: more than the title.
        prop_assert!(vm::words(&g).len() > 1, "{:?}", vm::words(&g));
        if six == "signed-out" && !keep_record {
            let p = without(&g);
            let sign_in = p.needed.as_ref().and_then(|n| n.sign_in.clone());
            prop_assert_eq!(sign_in.as_deref(), Some(if lang == Lang::Id { "Masuk ke SIX" } else { "Sign in to SIX" }));
        }
    }

    /// 7e703ad1 fix(ui): stop rows from starting or ending with a stray "·". A line of facts joined with " · "
    /// never starts or ends with the separator, nor doubles it, whichever facts are empty.
    #[test]
    fn fix_7e703ad1_a_rows_facts_never_start_end_or_double_the_separator(
        parts in prop::collection::vec(prop_oneof![Just(String::new()), Just("  ".to_string()), "[A-Za-z0-9,]{1,6}"], 0..6),
        published in prop::collection::vec(prop::option::of((0.0f64..100.0, prop_oneof![Just(""), Just("A"), Just("BC")])), 5),
    ) {
        let ok = |line: &str| {
            !line.starts_with(" ·") && !line.starts_with('·') && !line.ends_with("· ") && !line.ends_with('·')
                && !line.contains("·  ·") && !line.contains("· ·")
        };
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        let line = vm::meta_line(&refs);
        prop_assert!(ok(&line), "{:?} → {:?}", parts, line);
        // This term's rows, with any grade Edunex published (or none, or a blank one).
        let mut json = World::demo_json();
        let mut outline = World::from_json(&json).raw("edunex.outline").clone();
        for (code, grade) in ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"].iter().zip(&published) {
            outline[*code]["grade"] = match grade {
                Some((total, letter)) => json!({ "total": total, "letter": letter }),
                None => Value::Null,
            };
        }
        World::with_dataset(&mut json, "edunex.outline", outline);
        let g = build(&json, Lang::Id, &State::default());
        for row in &record(&g).this_term.as_ref().expect("this term").rows {
            prop_assert!(ok(&row.meta), "{:?}", row.meta);
        }
    }
}
