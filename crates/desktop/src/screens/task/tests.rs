//! A Task's page against Electron's for the demo (`crates/desktop/shots/tasks/electron-task-*.webp`) and the
//! states of docs/scenarios.md.

use super::*;
use crate::screens::tasks::world::Connection;
use edunex_core::models::{TaskAnswer, TaskAnswerHandedBack};

fn page(world: &World, lang: Lang, id: &str) -> TaskView {
    match view(world, lang, id, &TaskState::default()) {
        Page::Task(v) => *v,
        other => panic!("a Task's page, not {other:?}"),
    }
}

fn facts(v: &TaskView) -> Vec<&str> {
    v.facts.iter().map(|f| f.text.as_str()).collect()
}

fn texts(blocks: &[Block]) -> Vec<&str> {
    blocks.iter().map(Block::text).collect()
}

#[test]
fn a_task_not_started_with_attendance_by_handing_in() {
    let v = page(&World::demo(), Lang::Id, "117003");
    assert_eq!(v.code, "II4091");
    assert_eq!(v.module.as_deref(), Some("Modul 5 · Tugas"));
    assert_eq!(v.title, "Tugas 02 Bab II");
    assert_eq!(
        facts(&v),
        [
            "Tenggat Jum, 16 Okt, 23:59",
            "dalam 8 hari",
            "Boleh terlambat"
        ]
    );
    assert!(v.facts[0].clock && v.facts[0].strong);
    assert_eq!(v.facts[0].tone, Tone::Plain);
    assert!(v.exam.is_none());
    assert_eq!(v.notes.len(), 1);
    let (attendance, why) = &v.notes[0];
    assert_eq!(attendance.text, "Presensi 15:00–23:59");
    assert_eq!(
        (attendance.mark, attendance.tone),
        (Some(Mark::Hand), Tone::Warning)
    );
    assert!(why.as_deref().is_some_and(|w| w.contains("15:00–23:59")));
    // Edited before anything was handed in, with nothing known about it: History's alone.
    assert_eq!(v.edit, None);
    assert_eq!(v.instructions_title, "Instruksi");
    assert_eq!(
        texts(&v.instructions),
        [
            "Kerjakan Bab II dari template proposal TA.",
            "Ketentuan Pengumpulan:",
            "File diunggah dengan format .pdf dan sertakan juga link drive file.",
            "Penamaan file ‘NIM Nama - Tugas 02.pdf’."
        ]
    );
    assert!(v.files.is_empty());
    let history = v.history.as_ref().expect("Riwayat");
    assert_eq!(history.title, "Riwayat");
    assert!(!history.shown);
    assert_eq!(
        history.steps.last().map(|s| s.title.as_str()),
        Some("Tenggat")
    );
    assert_eq!(v.open_in_edunex, "Buka di Edunex");

    let h = &v.hand_in;
    assert_eq!(h.status_label, "Belum dikerjakan");
    assert_eq!(h.subtitle, "");
    assert_eq!(h.answer_label.as_deref(), Some("Jawabanmu"));
    assert_eq!(h.editor.as_deref(), Some("Tulis jawabanmu di sini…"));
    assert_eq!(
        h.attach,
        Some((
            "Lampirkan berkas".into(),
            "Lepas berkas di sini".into(),
            vec!["Wajib unggah berkas".into(), "Berkas PDF".into()]
        ))
    );
    let b = h.buttons.as_ref().unwrap();
    assert_eq!(
        (b.draft.as_str(), b.submit.as_str()),
        ("Simpan draf", "Kumpulkan")
    );
    assert!(!b.can_save && !b.can_submit);
    assert_eq!(
        h.why,
        Some((
            "Tulis jawabanmu dulu. Berkas saja tidak cukup.".into(),
            Tone::Muted
        ))
    );
    assert!(
        matches!(&h.mark, Some(MarkLine::Ask { ask, menu, .. }) if ask == "Tidak mengumpulkan lewat Edunex?" && menu == "Tandai")
    );
    assert_eq!(h.sent, None);
    // No answer yet: no comments.
    assert!(v.thread.is_none());
}

#[test]
fn a_task_handed_in_then_changed_by_the_lecturer() {
    let v = page(&World::demo(), Lang::Id, "117001");
    assert_eq!(
        facts(&v),
        ["Tenggat Jum, 25 Sep, 23:59", "13 hari yang lalu"]
    );
    let (counted, _) = &v.notes[0];
    assert_eq!(counted.text, "Terhitung hadir");
    assert_eq!(counted.tone, Tone::Success);
    let Some(EditNotice::Box {
        warning,
        title,
        body,
        check,
        open,
        see,
        ..
    }) = &v.edit
    else {
        panic!("the edit's notice")
    };
    assert!(*warning);
    assert!(title.starts_with(
        "Dosen mengubah tugas ini pada 22 Sep, setelah kamu mengumpulkan pada 18 Sep."
    ));
    assert!(
        body.as_deref()
            .is_some_and(|b| b.starts_with("Versi sebelumnya tidak diketahui"))
    );
    assert_eq!(check, "Sudah kucek");
    assert_eq!(open.as_deref(), Some("Buka di Edunex"));
    assert_eq!(see, &None);
    let h = &v.hand_in;
    assert_eq!(h.status_label, "Terkumpul");
    assert_eq!(h.subtitle, "Edunex mencatatnya Jum, 18 Sep, 19:12");
    assert_eq!(texts(&h.saved), ["Jawaban."]);
    assert_eq!(h.files.len(), 1);
    assert_eq!(
        h.files[0].file.name,
        "18223901 Dimas Pratama - Tugas 01.pdf"
    );
    assert_eq!(h.files[0].file.badge, "PDF");
    assert!(h.files[0].can_preview && h.files[0].can_download && !h.files[0].can_remove);
    assert!(h.editor.is_none() && h.attach.is_none() && h.buttons.is_none() && h.mark.is_none());
    assert_eq!(
        h.sent.as_deref(),
        Some("Sudah diserahkan. Hanya dosen yang bisa mengembalikannya.")
    );
    let t = v.thread.as_ref().expect("Komentar");
    assert_eq!((t.title.as_str(), t.count), ("Komentar", Some(1)));
    let m = &t.messages[0];
    assert_eq!(m.initials, "FY");
    assert_eq!(m.name, "Fajar Yuliana");
    assert_eq!(m.lecturer.as_deref(), Some("Dosen"));
    assert_eq!(m.when, "Sel, 22 Sep, 20:59");
    assert_eq!(
        texts(&m.text),
        ["Sudah sesuai template. Lanjutkan ke Bab II."]
    );
    assert_eq!(t.placeholder, "Tulis komentar untuk dosen…");
}

#[test]
fn in_english_a_task_due_today_and_handed_in() {
    let v = page(&World::demo(), Lang::En, "117432");
    assert_eq!(
        v.module.as_deref(),
        Some("Module 2 · Impact of Innovation on the Economy")
    );
    assert_eq!(facts(&v), ["Due Today, 23:59", "in 16 hours"]);
    let Some(EditNotice::Box { title, check, .. }) = &v.edit else {
        panic!()
    };
    assert!(
        title
            .starts_with("Your lecturer changed this Task on 8 Oct, after you submitted on 16 Sep")
    );
    assert_eq!(check, "Mark as checked");
    assert_eq!(v.hand_in.status_label, "Submitted");
    assert!(
        v.hand_in
            .subtitle
            .starts_with("Edunex recorded it Wed, 16 Sep")
    );
    let t = v.thread.as_ref().unwrap();
    assert_eq!(t.count, None);
    assert_eq!(
        t.empty.as_deref(),
        Some("No comments yet. Your lecturer reads yours on Edunex.")
    );
}

#[test]
fn a_take_home_exam_says_which_exam_and_how_the_app_knows() {
    let v = page(&World::demo(), Lang::Id, "117764");
    assert_eq!(
        facts(&v),
        [
            "Tenggat Kam, 22 Okt, 23:50",
            "dalam 14 hari",
            "Tidak bisa terlambat"
        ]
    );
    let exam = v.exam.as_ref().unwrap();
    assert_eq!(exam.label, "Bagian dari UTS DK4073");
    assert_eq!(exam.exam_id, "DK4073-UTS");
    assert_eq!(exam.why, "Edunex menandainya UTS");
    assert_eq!(v.files_title, "Berkas dari dosen");
    assert_eq!(v.files.len(), 1);
    assert_eq!(v.files[0].name, "UTS MARKOM SEM 1 2026 2027.pdf");
    assert!(v.files[0].viewable);
    let (_, _, rules) = v.hand_in.attach.as_ref().unwrap();
    assert_eq!(rules, &["Wajib unggah berkas".to_string()]);
}

#[test]
fn no_such_task_and_tasks_still_on_their_way() {
    let world = World::demo();
    let Page::NotFound { title, back } = view(&world, Lang::Id, "1", &TaskState::default()) else {
        panic!()
    };
    assert!(!title.is_empty() && !back.is_empty());
    let mut empty = World::demo();
    empty.tasks = None;
    assert_eq!(
        view(&empty, Lang::Id, "117003", &TaskState::default()),
        Page::Loading
    );
}

fn with<F: Fn(&mut Task)>(id: f64, change: F) -> World {
    let mut world = World::demo();
    for task in world.tasks.as_mut().unwrap() {
        if task.id == id {
            change(task);
        }
    }
    world
}

#[test]
fn closed_without_a_hand_in() {
    let world = with(117010.0, |t| t.closed = true);
    let v = page(&world, Lang::Id, "117010");
    let h = &v.hand_in;
    assert_eq!(h.status_label, "Ditutup");
    assert_eq!(h.subtitle, "Pengumpulan sudah ditutup");
    assert_eq!(
        h.info.as_deref(),
        Some("Tidak ada berkas yang dikumpulkan.")
    );
    assert!(h.buttons.is_none() && h.mark.is_none() && h.editor.is_none());
    // Closed reads as late: red.
    assert_eq!(v.facts[0].tone, Tone::Danger);
}

#[test]
fn handed_back_to_work_on_again() {
    let now = World::demo().now;
    let world = with(117003.0, |t| {
        t.answer = Some(TaskAnswer {
            id: 9.0,
            sent: false,
            text: Some("<p>Bab II, versi 1</p>".into()),
            files: vec![],
            created_at: Some(now - 50.0 * HOUR),
            updated_at: Some(now - 50.0 * HOUR),
            sent_at: None,
            reviewed_at: Some(now - 2.0 * HOUR),
            note: Some(Some("<p>Perbaiki daftar pustaka.</p>".into())),
            handed_back: Some(Some(TaskAnswerHandedBack {
                at: now - 2.0 * HOUR,
                sent_at: Some(now - 50.0 * HOUR),
            })),
        });
    });
    let v = page(&world, Lang::Id, "117003");
    let h = &v.hand_in;
    assert_eq!(h.status_label, "Dikembalikan");
    assert!(h.subtitle.starts_with("Dosen meminta perbaikan · "));
    assert_eq!(h.buttons.as_ref().unwrap().submit, "Kumpulkan lagi");
    assert_eq!(
        h.returned.as_deref(),
        Some("Perbaiki jawabanmu, lalu kumpulkan lagi.")
    );
    let (caption, note) = h.note.as_ref().unwrap();
    assert_eq!(caption, "Catatan dosen");
    assert_eq!(texts(note), ["Perbaiki daftar pustaka."]);
    // A file is required and none is attached yet.
    assert_eq!(h.why.as_ref().map(|w| w.1), Some(Tone::Muted));
    assert!(!h.buttons.as_ref().unwrap().can_submit);
}

#[test]
fn in_review_then_graded() {
    let now = World::demo().now;
    let review = |t: &mut Task| {
        if let Some(a) = t.answer.as_mut() {
            a.reviewed_at = Some(now - HOUR);
        }
    };
    let v = page(&with(117001.0, review), Lang::Id, "117001");
    assert_eq!(v.hand_in.status_label, "Sedang dinilai");
    assert_eq!(v.hand_in.score, Some(("Nilai".into(), "-".into())));
    assert_eq!(
        v.hand_in.sent.as_deref(),
        Some("Dosen sedang menilai tugas ini.")
    );
    let graded = with(117001.0, |t| {
        review(t);
        t.score = Some(92.0);
    });
    let v = page(&graded, Lang::Id, "117001");
    assert_eq!(v.hand_in.status_label, "Terkumpul");
    assert_eq!(v.hand_in.score, Some(("Nilai".into(), "92".into())));
}

#[test]
fn offline_the_card_says_why_it_cant_hand_in() {
    let mut world = World::demo();
    world.edunex = Connection::Offline;
    let v = page(&world, Lang::Id, "117003");
    assert_eq!(v.hand_in.why.as_ref().map(|w| w.1), Some(Tone::Danger));
    world.edunex = Connection::Expired;
    let v = page(&world, Lang::Id, "117003");
    assert_eq!(v.hand_in.why.as_ref().map(|w| w.1), Some(Tone::Warning));
}

#[test]
fn history_opens_on_ask_with_each_step() {
    let v = match view(
        &World::demo(),
        Lang::Id,
        "117001",
        &TaskState {
            history_shown: true,
        },
    ) {
        Page::Task(v) => v,
        _ => panic!(),
    };
    let h = v.history.unwrap();
    assert!(h.shown);
    let titles: Vec<&str> = h.steps.iter().map(|s| s.title.as_str()).collect();
    assert!(titles.contains(&"Kamu mengumpulkan"));
    let edited = h.steps.iter().find(|s| s.note.is_some()).unwrap();
    // Edited after the hand-in: amber, and nothing known about what changed.
    assert_eq!(edited.dot, Dot::Warning);
    assert_eq!(
        edited.note.as_deref(),
        Some(edunex_core::translate(edunex_core::Lang::Id, "change.unknown", &[]).as_str())
    );
}

#[test]
fn names_without_their_titles() {
    assert_eq!(bare_name("Dr. Fajar Yuliana, S.T., M.T."), "Fajar Yuliana");
    assert_eq!(initials("Dr. Fajar Yuliana, S.T., M.T."), "FY");
    assert_eq!(initials("Prof. Dr. Ir. Budi"), "B");
}
