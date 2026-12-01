//! An exam's page against Electron's for the demo (`crates/desktop/shots/tasks/electron-exam-*.webp`).

use super::*;
use edunex_core::models::{ClassSession, EdunexExam};
use std::collections::BTreeMap;

fn page(world: &World, lang: Lang, id: &str) -> ExamView {
    match view(world, lang, id) {
        Page::Exam(v) => *v,
        other => panic!("an exam's page, not {other:?}"),
    }
}

#[test]
fn the_uts_sat_in_class_with_its_take_home_a_week_later() {
    let v = page(&World::demo(), Lang::Id, "DK4073-UTS");
    assert_eq!((v.tag.as_str(), v.code.as_str()), ("UTS", "DK4073"));
    assert_eq!(v.title, "Komunikasi Pemasaran");
    assert_eq!(v.description, "dalam 7 hari");
    assert_eq!(v.export, "Tambahkan ke kalender HP");
    assert_eq!(v.when_title, "Kapan dan di mana");
    assert_eq!(v.cards.len(), 2);
    assert_eq!(
        v.cards[0],
        Card::Class {
            label: "Di kelas".into(),
            day: "Kam 15 Okt".into(),
            time: "11:00–12:59".into(),
            length: "119 menit".into(),
            room: Some("TVST C".into()),
            no_room: "Ruang belum ada".into(),
        }
    );
    assert_eq!(
        v.cards[1],
        Card::TakeHome {
            label: "Take-home".into(),
            chip: None,
            day: "Kam 22 Okt".into(),
            due: Some("Tenggat 23:50".into()),
            link: "Buka tugas".into(),
            link_sub: Some("UTS Markom".into()),
            task_id: "117764".into(),
        }
    );
    assert_eq!(v.disagree, None);
    assert_eq!(
        v.check_announcements.as_deref(),
        Some("Cek pengumuman dosen")
    );
    let before = v.before.as_ref().expect("attendance beside the exam");
    assert_eq!(before.attended, "Kehadiran 4/6");
    assert_eq!(before.budget, "Jatah absen habis");
    assert_eq!(before.tone, Tone::Plain);
    assert_eq!(before.link, "Ke Presensi");
    let study = v.study.as_ref().expect("Bahan belajar");
    assert_eq!(study.title, "Bahan belajar");
    assert_eq!(study.files_label, None);
    assert_eq!(study.files[0].name, "UTS MARKOM SEM 1 2026 2027.pdf");
    assert!(study.modules.is_empty());
    assert_eq!(v.official.as_deref(), Some("Halaman resmi"));
    let links: Vec<&str> = v.links.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(links, ["Jadwal di SIX", "Tugas di Edunex"]);
    assert!(
        v.links[0]
            .url
            .starts_with("https://six.itb.ac.id/app/mahasiswa:18223901+2026-1/kelas/jadwal")
    );
    assert_eq!(
        v.links[1].url,
        "https://edunex.itb.ac.id/assignment/take/117764"
    );
    assert_eq!(v.others_title, "Ujian lain");
    let others: Vec<(&str, &str, &str)> = v
        .others
        .iter()
        .map(|o| (o.tag.as_str(), o.code.as_str(), o.when.as_str()))
        .collect();
    assert_eq!(
        others,
        [
            ("UTS", "PL3032", "12–16 Okt"),
            ("UAS", "PL3032", "7–22 Des")
        ]
    );
}

#[test]
fn in_english() {
    let v = page(&World::demo(), Lang::En, "DK4073-UTS");
    assert_eq!(v.description, "in 7 days");
    assert_eq!(v.when_title, "When and where");
    assert!(
        matches!(&v.cards[0], Card::Class { label, length, .. } if label == "In class" && length == "119 min")
    );
    assert_eq!(v.export, "Add to phone calendar");
}

#[test]
fn an_exam_only_in_the_outline_says_its_week_and_studies_the_modules_before_it() {
    let v = page(&World::demo(), Lang::Id, "PL3032-UTS");
    assert_eq!(v.title, "Ekonomi Infrastruktur dan Transportasi");
    assert_eq!(v.description, "Hari dan jamnya belum diumumkan");
    assert!(v.cards.is_empty());
    assert_eq!(v.week.as_deref(), Some("Masa UTS 12–16 Okt"));
    assert_eq!(v.outline_only.as_deref(), Some("Ada di daftar isi Edunex"));
    let study = v.study.as_ref().unwrap();
    assert!(study.files.is_empty());
    assert_eq!(study.modules_label.as_deref(), Some("Modul sebelum UTS"));
    // Up to "Midex/UTS": seven modules, each with how much is in it.
    assert_eq!(study.modules.len(), 7);
    assert_eq!(study.modules[0].n, "1");
    assert!(
        study.modules[0]
            .title
            .starts_with("K2. Teori Eko. Infrastruktur")
    );
    // No SIX sitting and no take-home: the course's page on Edunex.
    let links: Vec<&str> = v.links.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(links, ["Mata kuliah di Edunex"]);
}

#[test]
fn six_and_edunex_on_different_days_is_said_plainly_with_a_question_to_copy() {
    let mut world = World::demo();
    world.edunex_exams = Some(BTreeMap::from([(
        "DK4073".to_string(),
        vec![EdunexExam {
            id: "7001".into(),
            course_id: 93409.0,
            title: Some("UTS Markom".into()),
            start: Some(world.now + 8.0 * 86_400_000.0),
            end: Some(world.now + 8.0 * 86_400_000.0 + 7_200_000.0),
        }],
    )]));
    let v = page(&world, Lang::Id, "DK4073-UTS");
    let d = v.disagree.as_ref().expect("the disagreement");
    assert!(d.body.contains("Kam 15 Okt"));
    assert!(d.body.contains("Jum 16 Okt"));
    assert!(d.question.contains("DK4073"));
    assert!(d.question.starts_with("Selamat pagi"));
    assert_eq!(v.check_announcements, None);
    assert_eq!(v.cards.len(), 3);
    assert!(matches!(&v.cards[1], Card::Edunex { title: Some(t), .. } if t == "UTS Markom"));
}

#[test]
fn a_sitting_with_no_room_yet_and_an_exam_no_longer_listed() {
    let mut world = World::demo();
    let schedule: &mut Vec<ClassSession> = world.schedule.as_mut().unwrap();
    for s in schedule.iter_mut().filter(|s| s.activity == "UTS") {
        s.room = None;
    }
    let v = page(&world, Lang::Id, "DK4073-UTS");
    assert!(
        matches!(&v.cards[0], Card::Class { room: None, no_room, .. } if no_room == "Ruang belum ada")
    );
    assert!(
        matches!(view(&world, Lang::Id, "XX0000-UTS"), Page::NotFound(t) if t.starts_with("Ujian ini tidak ada lagi"))
    );
}

#[test]
fn an_exam_behind_the_student_has_no_attendance_line() {
    let mut world = World::demo();
    world.now += 30.0 * 86_400_000.0;
    let v = page(&world, Lang::Id, "DK4073-UTS");
    assert!(v.before.is_none());
    // Its take-home is closed now (no late hand-in): the card names the Task, with its chip.
    assert!(
        matches!(&v.cards[1], Card::TakeHome { chip: Some((TaskStatus::Closed, _)), link, link_sub: None, .. } if link == "UTS Markom")
    );
}
