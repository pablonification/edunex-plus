//! Tugas & Ujian's view model against what Electron's screen shows for the demo (Thu 8 Oct 2026, 08:10 WIB),
//! read off `crates/desktop/shots/tasks/electron-tasks-*.webp`, and the states of docs/scenarios.md.

use super::rows::{Item, Mark, Row, RowAction, Tone};
use super::world::{Connection, World};
use super::*;
use edunex_core::models::{SnoozeEntry, TaskAnswer};

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 24.0 * HOUR;

/// The page's lists: on top, the empty state, the sections, and the SIX line.
type Lists<'a> = (
    &'a Vec<Group>,
    &'a Option<Empty>,
    &'a Vec<Group>,
    &'a Option<(String, String)>,
);

fn lists(v: &TasksView) -> Lists<'_> {
    match &v.body {
        Body::Lists {
            top,
            empty,
            groups,
            no_six,
        } => (top, empty, groups, no_six),
        Body::Loading => panic!("lists, not placeholders"),
    }
}

fn row(item: &Item) -> &Row {
    match item {
        Item::Row(r) => r,
        Item::Period(p) => panic!("a row, not the period line {}", p.title),
    }
}

fn titles(g: &Group) -> Vec<String> {
    g.items
        .iter()
        .map(|i| match i {
            Item::Row(r) => match &r.tag {
                Some(tag) => format!("{tag} {}", r.title),
                None => r.title.clone(),
            },
            Item::Period(p) => p.title.clone(),
        })
        .collect()
}

fn when(r: &Row) -> (String, Option<String>) {
    let w = r.when.as_ref().expect("a date column");
    (w.main.clone(), w.sub.clone())
}

#[test]
fn the_open_list_is_electrons_for_the_demo() {
    let v = view(&World::demo(), Lang::Id, &TasksState::default());
    assert_eq!(v.title, "Tugas & Ujian");
    assert_eq!(v.open_label, "Belum selesai 7");
    assert_eq!(v.done_label, "Selesai 5");
    assert_eq!(v.show_label, "Tampilkan");
    let chips: Vec<&str> = v.chips.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(
        chips,
        ["Semua", "DK4073", "II4091", "KU5014", "PL3002", "PL3032"]
    );
    assert!(v.chips[0].on);
    let (top, empty, groups, no_six) = lists(&v);
    assert!(top.is_empty() && empty.is_none() && no_six.is_none());
    let heads: Vec<(Option<&str>, Option<usize>)> = groups
        .iter()
        .map(|g| (g.title.as_deref(), g.count))
        .collect();
    assert_eq!(
        heads,
        [(Some("Minggu depan"), Some(3)), (Some("Nanti"), Some(4))]
    );
    assert_eq!(
        titles(&groups[0]),
        ["Masa UTS", "UTS Komunikasi Pemasaran", "Tugas 02 Bab II"]
    );
    assert_eq!(
        titles(&groups[1]),
        [
            "UTS Komunikasi Pemasaran",
            "Tugas 03 Bab III",
            "Tugas 04 Bab IV & V",
            "Tugas Mandiri Individu tentang Projek Penciptaan/Pengembangan Inovasi Kampus Ganesha",
            "Masa UAS"
        ]
    );
}

#[test]
fn a_period_line_near_is_open_on_its_exams_with_no_day_far_is_closed() {
    let v = view(&World::demo(), Lang::Id, &TasksState::default());
    let (_, _, groups, _) = lists(&v);
    let Item::Period(uts) = &groups[0].items[0] else {
        panic!("the UTS period first")
    };
    assert_eq!(uts.fact, "Hari ujian PL3032 belum diumumkan");
    assert_eq!(uts.when.main, "12–16 Okt");
    assert_eq!(uts.when.sub.as_deref(), Some("dalam 4 hari"));
    assert!(uts.open);
    assert_eq!(uts.exams.len(), 1);
    assert_eq!(uts.exams[0].tag.as_deref(), Some("UTS"));
    assert_eq!(uts.exams[0].title, "Ekonomi Infrastruktur dan Transportasi");
    assert_eq!(uts.exams[0].code.as_deref(), Some("PL3032"));
    let Item::Period(uas) = groups[1].items.last().unwrap() else {
        panic!("the UAS period last")
    };
    assert!(!uas.open);
    assert_eq!(uas.when.main, "7–22 Des");
    assert_eq!(uas.when.sub.as_deref(), Some("dalam 60 hari"));
    // The Student opens the far one: it's open, and stays toggled.
    let mut state = TasksState::default();
    state.toggled.insert(uas.key.clone());
    let v = view(&World::demo(), Lang::Id, &state);
    let (_, _, groups, _) = lists(&v);
    assert!(matches!(groups[1].items.last(), Some(Item::Period(p)) if p.open));
}

#[test]
fn rows_say_where_when_and_what_edunex_doesnt() {
    let v = view(&World::demo(), Lang::Id, &TasksState::default());
    let (_, _, groups, _) = lists(&v);
    let sitting = row(&groups[0].items[1]);
    assert_eq!(sitting.code.as_deref(), Some("DK4073"));
    assert_eq!(sitting.facts, ["Di kelas", "TVST C"]);
    assert_eq!(
        when(sitting),
        ("Kam, 15 Okt".into(), Some("11:00–12:59".into()))
    );
    assert_eq!(
        sitting.go.as_ref().map(|g| (g.screen, g.key.as_str())),
        Some(("exam", "DK4073-UTS"))
    );
    let bab2 = row(&groups[0].items[2]);
    assert_eq!(bab2.code.as_deref(), Some("II4091"));
    assert!(bab2.facts.is_empty());
    assert_eq!(bab2.notes.len(), 1);
    assert_eq!(bab2.notes[0].text, "Presensi 15:00–23:59");
    assert_eq!(bab2.notes[0].mark, Some(Mark::Hand));
    assert_eq!(
        when(bab2),
        ("Jum, 16 Okt, 23:59".into(), Some("dalam 8 hari".into()))
    );
    assert!(bab2.when.as_ref().unwrap().sub_faint);
    assert!(bab2.chip.is_none());
    assert!(
        matches!(&bab2.action, Some(RowAction::Why { why, .. }) if why.contains("15:00–23:59"))
    );
    assert_eq!(
        bab2.go.as_ref().map(|g| (g.screen, g.key.as_str())),
        Some(("task", "117003"))
    );
    let take_home = row(&groups[1].items[0]);
    assert_eq!(take_home.facts, ["Take-home", "UTS Markom"]);
    assert_eq!(
        when(take_home),
        ("Kam, 22 Okt, 23:50".into(), Some("dalam 14 hari".into()))
    );
    assert_eq!(
        take_home.go.as_ref().map(|g| g.key.as_str()),
        Some("117764")
    );
    let mandiri = row(&groups[1].items[3]);
    assert_eq!(mandiri.code.as_deref(), Some("PL3002"));
    assert!(mandiri.notes.is_empty());
    assert_eq!(
        when(mandiri),
        ("Kam, 26 Nov, 23:59".into(), Some("dalam 49 hari".into()))
    );
    // A screen reader hears the status no chip says.
    assert!(mandiri.said.ends_with("Belum dikerjakan"));
}

#[test]
fn in_english_too() {
    let v = view(&World::demo(), Lang::En, &TasksState::default());
    assert_eq!(v.title, "Tasks & Exams");
    assert_eq!(v.open_label, "To do 7");
    assert_eq!(v.done_label, "Done 5");
    assert_eq!(v.chips[0].label, "All");
    let (_, _, groups, _) = lists(&v);
    assert_eq!(groups[0].title.as_deref(), Some("Next week"));
    assert_eq!(groups[1].title.as_deref(), Some("Later"));
    let Item::Period(uts) = &groups[0].items[0] else {
        panic!()
    };
    assert_eq!(uts.title, "UTS period");
    assert_eq!(uts.fact, "No day yet for PL3032");
    assert_eq!(uts.when.sub.as_deref(), Some("in 4 days"));
    let bab2 = row(&groups[0].items[2]);
    assert_eq!(bab2.notes[0].text, "Attendance 15:00–23:59");
    assert_eq!(
        when(bab2),
        ("Fri, 16 Oct, 23:59".into(), Some("in 8 days".into()))
    );
    assert_eq!(row(&groups[0].items[1]).facts, ["In class", "TVST C"]);
}

#[test]
fn done_holds_what_was_handed_in_newest_first_with_what_changed_since() {
    let state = TasksState {
        done: true,
        ..Default::default()
    };
    let v = view(&World::demo(), Lang::Id, &state);
    assert!(v.done);
    let (_, empty, groups, _) = lists(&v);
    assert!(empty.is_none());
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].title.as_deref(), Some("Terkumpul"));
    assert_eq!(groups[0].count, Some(5));
    assert_eq!(
        titles(&groups[0]),
        [
            "Tugas Problem Soving",
            "Tugas 01 Bab I",
            "TUGAS 1",
            "Tugas tentang Imfact on Innovation The Economy Kampus Ganesha",
            "Tugas 01 Submit Usulan Dosen Pembimbing dan Topik"
        ]
    );
    let dates: Vec<String> = groups[0].items.iter().map(|i| when(row(i)).0).collect();
    assert_eq!(
        dates,
        [
            "Dikumpulkan 24 Sep",
            "Dikumpulkan 18 Sep",
            "Dikumpulkan 16 Sep",
            "Dikumpulkan 16 Sep",
            "Dikumpulkan 13 Sep"
        ]
    );
    let notes: Vec<String> = groups[0]
        .items
        .iter()
        .map(|i| {
            row(i)
                .notes
                .first()
                .map(|n| n.text.clone())
                .unwrap_or_default()
        })
        .collect();
    assert_eq!(
        notes,
        [
            "Waktu singkat · 16:01–19:01",
            "Diubah setelah kamu kumpulkan (22 Sep) · cek lagi",
            "",
            "Diubah setelah kamu kumpulkan (8 Okt) · cek lagi",
            "Diubah setelah kamu kumpulkan (20 Sep) · cek lagi"
        ]
    );
    let edited = &row(&groups[0].items[1]).notes[0];
    assert_eq!(
        (edited.mark, edited.tone, edited.strong),
        (Some(Mark::Pen), Tone::Warning, true)
    );
}

#[test]
fn one_course_at_a_time_and_nothing_to_do_in_one() {
    let dk = TasksState {
        course: Some("DK4073".into()),
        ..Default::default()
    };
    let v = view(&World::demo(), Lang::Id, &dk);
    assert_eq!(v.open_label, "Belum selesai 2");
    assert_eq!(v.done_label, "Selesai 0");
    assert!(v.chips.iter().find(|c| c.label == "DK4073").unwrap().on);
    let (_, _, groups, _) = lists(&v);
    assert_eq!(
        groups.iter().map(|g| g.count).collect::<Vec<_>>(),
        [Some(1), Some(1)]
    );
    let ku = TasksState {
        course: Some("KU5014".into()),
        ..Default::default()
    };
    let v = view(&World::demo(), Lang::Id, &ku);
    let (_, empty, groups, _) = lists(&v);
    let empty = empty.as_ref().expect("nothing to do");
    assert_eq!(empty.title, "Tidak ada yang perlu dikerjakan di KU5014");
    assert_eq!(empty.hint, None);
    assert_eq!(empty.button.as_deref(), Some("Tampilkan semua"));
    assert!(groups.is_empty());
    // Done for a course with nothing handed in.
    let done = TasksState {
        done: true,
        course: Some("DK4073".into()),
        ..Default::default()
    };
    let v = view(&World::demo(), Lang::Id, &done);
    let (_, empty, _, _) = lists(&v);
    assert_eq!(
        empty.as_ref().map(|e| e.title.as_str()),
        Some("Belum ada tugas yang selesai")
    );
}

#[test]
fn before_the_tasks_arrive_placeholders_else_why_they_didnt() {
    let mut world = World::demo();
    world.tasks = None;
    assert_eq!(
        view(&world, Lang::Id, &TasksState::default()).body,
        Body::Loading
    );
    world.edunex = Connection::Offline;
    let v = view(&world, Lang::Id, &TasksState::default());
    let (_, empty, _, _) = lists(&v);
    let empty = empty.as_ref().unwrap();
    assert_eq!(empty.title, "Tugas belum bisa dimuat");
    assert_eq!(empty.button.as_deref(), Some("Coba lagi"));
    assert_eq!(empty.icon, EmptyIcon::ListChecks);
    world.edunex = Connection::Expired;
    let v = view(&world, Lang::Id, &TasksState::default());
    assert_eq!(lists(&v).1.as_ref().unwrap().button, None);
    // Before the list, the segments carry no counts.
    assert_eq!(v.open_label, "Belum selesai");
}

#[test]
fn signed_out_of_six_says_its_exam_timetable_is_missing() {
    let mut world = World::demo();
    world.six = Connection::SignedOut;
    let v = view(&world, Lang::Id, &TasksState::default());
    let (_, _, _, no_six) = lists(&v);
    let (text, button) = no_six.as_ref().expect("the SIX line");
    assert!(!text.is_empty());
    assert_eq!(button, "Masuk ke SIX");
}

#[test]
fn nothing_to_do_says_so_and_still_shows_what_is_to_know() {
    let mut world = World::demo();
    // Every Task handed in: only the exam lines are left.
    for task in world.tasks.as_mut().unwrap() {
        if task.answer.is_none() {
            task.answer = Some(TaskAnswer {
                id: 1.0,
                sent: true,
                text: None,
                files: vec![],
                created_at: Some(world.now - DAY),
                updated_at: Some(world.now - DAY),
                sent_at: Some(world.now - DAY),
                reviewed_at: None,
                note: None,
                handed_back: None,
            });
        }
    }
    world.schedule = Some(vec![]);
    world.outline = Some(Default::default());
    let v = view(&world, Lang::Id, &TasksState::default());
    assert_eq!(v.open_label, "Belum selesai 0");
    let (_, empty, groups, _) = lists(&v);
    let empty = empty.as_ref().expect("nothing to do");
    assert_eq!(empty.title, "Tidak ada yang perlu dikerjakan");
    assert!(empty.hint.is_some());
    assert!(groups.is_empty());
}

#[test]
fn late_rows_sit_under_overdue_and_can_be_put_off() {
    let mut world = World::demo();
    world.now += 9.0 * DAY; // Sat 17 Oct: Bab II late, still taken.
    let v = view(&world, Lang::Id, &TasksState::default());
    let (top, _, groups, _) = lists(&v);
    assert!(top.is_empty());
    assert_eq!(groups[0].title.as_deref(), Some("Terlambat"));
    let late = row(&groups[0].items[0]);
    assert_eq!(late.title, "Tugas 02 Bab II");
    // The heading says it's late: no chip, and the row says it's still taken.
    assert!(late.chip.is_none());
    assert_eq!(late.notes[0].text, "Lewat tenggat, masih diterima");
    assert_eq!(late.when.as_ref().unwrap().tone, Tone::Danger);
    let Some(RowAction::Snooze { key, .. }) = &late.action else {
        panic!("Ingatkan nanti on a late row")
    };
    // Put off for a day: out of the list and its count, said under Terlambat.
    let (id, facts) = key.split_once('#').unwrap();
    world.snoozes = vec![SnoozeEntry {
        id: id.into(),
        facts: facts.into(),
        until: world.now + DAY,
        reason: None,
    }];
    let state = TasksState {
        put_off_open: true,
        ..Default::default()
    };
    let v = view(&world, Lang::Id, &state);
    let (_, _, groups, _) = lists(&v);
    assert_eq!(groups[0].title.as_deref(), Some("Terlambat"));
    assert!(groups[0].items.is_empty());
    assert_eq!(groups[0].count, None);
    let put_off = groups[0].put_off.as_ref().unwrap();
    assert_eq!(put_off.count, "1 ditunda");
    assert_eq!(put_off.toggle, "Sembunyikan");
    assert_eq!(put_off.rows[0].title, "Tugas 02 Bab II");
    assert!(put_off.rows[0].facts[1].starts_with("Kembali "));
    assert!(
        matches!(&put_off.rows[0].action, Some(RowAction::Wake { text, .. }) if text == "Ingatkan sekarang")
    );
}

#[test]
fn an_exam_period_going_on_sits_on_top() {
    let mut world = World::demo();
    world.now += 5.0 * DAY; // Tue 13 Oct, inside UTS week.
    let v = view(&world, Lang::Id, &TasksState::default());
    let (top, _, _, _) = lists(&v);
    assert_eq!(top.len(), 1);
    let Item::Period(p) = &top[0].items[0] else {
        panic!()
    };
    assert_eq!(p.title, "Masa UTS");
    assert_eq!(p.when.main, "sampai 16 Okt");
    assert!(p.open);
}

#[test]
fn a_draft_is_a_chip_and_a_grade_is_said_over_the_hand_in() {
    let mut world = World::demo();
    let now = world.now;
    for task in world.tasks.as_mut().unwrap() {
        if task.id == 117003.0 {
            task.answer = Some(TaskAnswer {
                id: 7.0,
                sent: false,
                text: Some("<p>Bab II</p>".into()),
                files: vec![],
                created_at: Some(now - HOUR),
                updated_at: Some(now - HOUR),
                sent_at: None,
                reviewed_at: None,
                note: None,
                handed_back: None,
            });
        }
        if task.id == 117044.0 {
            task.score = Some(87.5);
        }
    }
    let v = view(&world, Lang::Id, &TasksState::default());
    let (_, _, groups, _) = lists(&v);
    let bab2 = row(&groups[0].items[2]);
    assert_eq!(bab2.chip.as_ref().map(|c| c.1.as_str()), Some("Draf"));
    let done = view(
        &world,
        Lang::Id,
        &TasksState {
            done: true,
            ..Default::default()
        },
    );
    let (_, _, groups, _) = lists(&done);
    let graded = groups[0]
        .items
        .iter()
        .map(row)
        .find(|r| r.title == "TUGAS 1")
        .unwrap();
    assert_eq!(
        when(graded),
        ("Nilai 87,5".into(), Some("Dikumpulkan 16 Sep".into()))
    );
}

// ---------------------------------------------------------------- the bug ledger (docs/rust/bugs.toml)

mod ledger {
    use super::*;
    use edunex_core::models::{Task, TaskKind, TaskStatus};
    use proptest::prelude::*;

    #[allow(clippy::too_many_arguments)]
    fn a_task(
        id: f64,
        code: &str,
        title: String,
        due: Option<f64>,
        answer: u8,
        late: bool,
        closed: bool,
        now: f64,
    ) -> Task {
        Task {
            id,
            course_code: code.into(),
            course_id: 1.0,
            module_id: None,
            title,
            status: TaskStatus::NotStarted,
            opens_at: None,
            due_at: due,
            score: None,
            module: None,
            kind: TaskKind::Task,
            instructions: String::new(),
            files: vec![],
            file_required: false,
            late_allowed: late,
            closed,
            answer: (answer > 0).then(|| TaskAnswer {
                id: id + 1.0,
                sent: answer == 2,
                text: None,
                files: vec![],
                created_at: Some(now - HOUR),
                updated_at: Some(now - HOUR),
                sent_at: (answer == 2).then_some(now - HOUR),
                reviewed_at: None,
                note: None,
                handed_back: None,
            }),
            posted_at: None,
            edited_at: None,
            group: None,
        }
    }

    fn tasks() -> impl Strategy<Value = Vec<(i64, u8, bool, bool, bool, u8, bool)>> {
        prop::collection::vec(
            (
                -400i64..900,
                0u8..3,
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                0u8..5,
                any::<bool>(),
            ),
            0..12,
        )
    }

    fn world_with(spec: &[(i64, u8, bool, bool, bool, u8, bool)]) -> World {
        let mut world = World::demo();
        let now = world.now;
        let codes = ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"];
        world.tasks = Some(
            spec.iter()
                .enumerate()
                .map(|(i, &(hours, answer, late, closed, dated, code, blank))| {
                    a_task(
                        200_000.0 + i as f64,
                        codes[code as usize],
                        if blank {
                            String::new()
                        } else {
                            format!("Tugas {i}")
                        },
                        dated.then_some(now + hours as f64 * HOUR),
                        answer,
                        late,
                        closed,
                        now,
                    )
                })
                .collect(),
        );
        world
    }

    fn every_row(v: &TasksView) -> Vec<Row> {
        let (top, _, groups, _) = lists(v);
        top.iter()
            .chain(groups)
            .flat_map(|g| g.items.iter())
            .flat_map(|i| match i {
                Item::Row(r) => vec![r.clone()],
                Item::Period(p) => p.exams.clone(),
            })
            .collect()
    }

    proptest! {
        /// 7e703ad136, fix(ui): a line of facts never starts or ends with a stray "·" (#93). Each fact is drawn
        /// with its own separator, so none may be blank or carry a "·" at its ends.
        #[test]
        fn fix_7e703ad136_a_line_of_facts_never_starts_or_ends_with_a_stray_dot(spec in tasks(), done in any::<bool>(), english in any::<bool>()) {
            let world = world_with(&spec);
            let lang = if english { Lang::En } else { Lang::Id };
            let v = view(&world, lang, &TasksState { done, ..Default::default() });
            for row in every_row(&v) {
                for fact in &row.facts {
                    let fact = fact.trim();
                    prop_assert!(!fact.is_empty(), "a blank fact in {:?}", row.facts);
                    prop_assert!(!fact.starts_with('·') && !fact.ends_with('·'), "a stray dot in {:?}", row.facts);
                }
                prop_assert!(!row.said.starts_with(", ") && !row.said.ends_with(", "), "{}", row.said);
            }
        }

        /// 89e45cf20d, fix: what the real-data tour found: a screen that needs SIX offers a SIX sign-in while
        /// SIX is signed out. Tugas & Ujian's exams need SIX's timetable: signed out, the open list (all courses)
        /// always ends with the way to sign in to SIX, and never says it while SIX is signed in.
        #[test]
        fn fix_89e45cf20d_signed_out_of_six_tasks_offers_the_six_sign_in(spec in tasks(), signed_out in any::<bool>()) {
            let mut world = world_with(&spec);
            world.six = if signed_out { Connection::SignedOut } else { Connection::Live };
            let v = view(&world, Lang::Id, &TasksState::default());
            let (_, _, _, no_six) = lists(&v);
            prop_assert_eq!(no_six.is_some(), signed_out);
            if let Some((_, button)) = no_six {
                prop_assert_eq!(button.as_str(), "Masuk ke SIX");
            }
        }
    }
}

// ---------------------------------------------------------------- every word Electron's screens use

/// The keys tasks.tsx and exam.tsx use that these screens don't yet, each with why: what's left is the
/// writing, uploading and confirming that run in the webview window later, toasts, and dialogs not drawn yet.
const NOT_YET: &[(&str, &str)] = &[
    ("action.cancel", "comment box (webview editor)"),
    (
        "done.line.checked",
        "the quiet line after checking an edit here (needs local.done writes)",
    ),
    ("done.toast.checked", "toast after Sudah kucek"),
    ("done.undoFor", "Undo after a mark made here"),
    ("exam.marked", "toast after Tandai selesai"),
    ("exam.unmarked", "toast after Batalkan tanda"),
    ("examPage.copied", "toast after copying the question"),
    ("file.downloadFailed", "toast when a download fails"),
    ("handIn.check.attendanceEarly", "hand-in confirm dialog"),
    ("handIn.check.attendanceIn", "hand-in confirm dialog"),
    ("handIn.check.attendanceMissed", "hand-in confirm dialog"),
    ("handIn.check.fileType", "hand-in confirm dialog"),
    ("handIn.check.late", "hand-in confirm dialog"),
    ("handIn.check.naming", "hand-in confirm dialog"),
    ("handIn.confirmBody", "hand-in confirm dialog"),
    ("handIn.confirmBodyText", "hand-in confirm dialog"),
    ("handIn.confirmTitle", "hand-in confirm dialog"),
    ("handIn.fileCount", "hand-in confirm dialog"),
    ("handIn.notNow", "hand-in confirm dialog"),
    ("handIn.saveInstead", "hand-in confirm dialog"),
    ("handIn.submitAnyway", "hand-in confirm dialog"),
    ("handIn.submitNow", "hand-in confirm dialog"),
    (
        "handIn.editOnEdunex",
        "an answer with rich formatting (answerShape not ported)",
    ),
    (
        "handIn.textRich",
        "an answer with rich formatting (answerShape not ported)",
    ),
    (
        "handIn.textDiscard",
        "unsaved text in the writing box (webview editor)",
    ),
    (
        "handIn.textUnsaved",
        "unsaved text in the writing box (webview editor)",
    ),
    ("handIn.gone", "toast when Edunex no longer has the Task"),
    (
        "handIn.namingHint",
        "hint under an attached file (uploads in the webview)",
    ),
    (
        "handIn.typeHint",
        "hint under an attached file (uploads in the webview)",
    ),
    ("handIn.progress", "uploads in progress"),
    ("handIn.uploading", "uploads in progress"),
    ("handIn.waiting", "uploads in progress"),
    ("handIn.retry", "a failed upload"),
    ("handIn.retryShort", "a failed upload"),
    ("handIn.removeShort", "a failed upload"),
    ("handIn.why.failed", "a failed upload"),
    ("handIn.why.refused", "a file Edunex refused"),
    ("handIn.why.uploading", "uploads in progress"),
    ("image.altYours", "pictures in the answer aren't drawn yet"),
    (
        "task.instructions.before",
        "the instructions' compare window",
    ),
    (
        "task.instructions.changedPart",
        "the instructions' compare window",
    ),
    (
        "task.instructions.compare",
        "the instructions' compare window",
    ),
    ("task.instructions.cut", "the instructions' compare window"),
    (
        "task.instructions.empty",
        "the instructions' compare window",
    ),
    ("task.instructions.now", "the instructions' compare window"),
    (
        "task.thread.see",
        "Lihat komentar under a handed-back answer (scrolls to the thread)",
    ),
    ("task.thread.send", "comment box (webview editor)"),
    ("task.thread.unconfirmed", "toast after sending a comment"),
];

#[test]
fn every_word_electrons_screens_use_is_used_here_or_named_as_not_yet() {
    let electron = [
        include_str!("../../../../../src/app/screens/tasks.tsx"),
        include_str!("../../../../../src/app/screens/exam.tsx"),
    ]
    .concat();
    let mine = [
        include_str!("../tasks.rs"),
        include_str!("rows.rs"),
        include_str!("world.rs"),
        include_str!("../task.rs"),
        include_str!("../exam.rs"),
        include_str!("../../../../core/src/todo.rs"),
        include_str!("../../../../core/src/tasks.rs"),
    ]
    .concat();
    let call = regex::Regex::new(r#"\bt\(\s*"([a-zA-Z0-9_.]+)""#).unwrap();
    let group = regex::Regex::new(r#"title: "(tasks\.group\.[a-zA-Z]+)""#).unwrap();
    let mut keys: Vec<&str> = call
        .captures_iter(&electron)
        .chain(group.captures_iter(&electron))
        .map(|c| c.get(1).unwrap().as_str())
        .collect();
    keys.sort_unstable();
    keys.dedup();
    assert!(keys.len() > 200, "read {} keys", keys.len());
    let missing: Vec<&str> = keys
        .iter()
        .copied()
        .filter(|k| !mine.contains(&format!("\"{k}\"")) && !NOT_YET.iter().any(|(n, _)| n == k))
        .collect();
    assert!(
        missing.is_empty(),
        "keys Electron's screens use and these don't: {missing:?}"
    );
    // Nothing listed as not yet that's now used, or that Electron no longer uses.
    for (key, _) in NOT_YET {
        assert!(
            keys.contains(key),
            "{key} is no longer in Electron's screens"
        );
        assert!(
            !mine.contains(&format!("\"{key}\"")),
            "{key} is used now: take it off NOT_YET"
        );
    }
    // Template keys, each written out here: every exam kind, Task status and History step has its words.
    for key in [
        "exam.kind.UTS",
        "exam.kind.UAS",
        "exam.kind.KUIS",
        "exam.kind.UJIAN",
        "taskStatus.not_started",
        "taskStatus.draft",
        "taskStatus.submitted",
        "taskStatus.overdue",
        "taskStatus.closed",
        "taskStatus.in_review",
        "taskStatus.returned",
        "history.posted",
        "history.opens",
        "history.edited",
        "history.draft",
        "history.submitted",
        "history.handedBack",
        "history.deadline",
        "task.marked.handedElsewhere",
        "task.marked.notHandingIn",
        "task.marked.groupDone",
        "done.handedElsewhere",
        "done.notHandingIn",
        "done.handedElsewhere.hint",
        "done.notHandingIn.hint",
    ] {
        assert!(
            edunex_core::strings::has_key(key),
            "{key} isn't in the catalog"
        );
    }
}
