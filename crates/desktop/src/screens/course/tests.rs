//! The course page against Electron's own window on the demo (DK4073, its Modul tab), and its states.

use super::view::{self, Course, Open};
use crate::vm::{self, Lang};

fn page(code: &str, tab: &str) -> Box<view::CoursePage> {
    match view::course(&vm::Data::load(), Lang::Id, code, tab, None) {
        Course::Page(page) => page,
        other => panic!("no page: {other:?}"),
    }
}

#[test]
fn the_header_says_what_electron_says() {
    let p = page("DK4073", "");
    assert_eq!(p.name, "Komunikasi Pemasaran");
    assert_eq!(p.facts[..2], ["Kelas 01".to_string(), "3 SKS".to_string()]);
    assert_eq!(p.budget.as_ref().map(|b| b.word.as_str()), Some("habis"));
    let risk = p.risk.as_ref().expect("no absences left: the notice");
    assert_eq!(risk.title, "Jatah absen habis");
    assert!(risk.line.starts_with("Hadiri"), "{}", risk.line);
    assert_eq!(risk.button, "Ke Presensi");
    assert_eq!(
        p.next.as_deref(),
        Some("Berikutnya · Hari ini, 11:00–12:59 · TVST C")
    );
}

#[test]
fn the_tabs_count_as_electron_s_do() {
    let p = page("DK4073", "");
    let tabs: Vec<_> = p.tabs.iter().map(|t| (t.label.as_str(), t.count)).collect();
    assert_eq!(
        tabs,
        [
            ("Modul", Some(1)),
            ("Pertemuan", Some(5)),
            ("Tugas & Ujian", Some(2)),
            ("Nilai", None),
            ("Pengumuman", None)
        ]
    );
    assert_eq!(p.tab, 0);
    assert_eq!(page("DK4073", "meetings").tab, 1);
}

#[test]
fn the_modules_tab_opens_on_the_newest_entry() {
    let p = page("DK4073", "modules");
    let m = &p.modules;
    assert_eq!(m.entries[0].label, "Modul 1");
    assert_eq!(m.entries[0].title, "UTS Markom");
    assert_eq!(m.entries[0].open_tasks.as_deref(), Some("1 terbuka"));
    let detail = &m.details[m.picked];
    assert_eq!(detail.heading, "Modul 1");
    assert_eq!(detail.sub.as_deref(), Some("UTS Markom"));
    assert_eq!(detail.tasks[0].title, "UTS Markom");
    assert!(matches!(&detail.tasks[0].open, Open::Route { screen, .. } if screen == "task"));
}

#[test]
fn every_material_has_its_one_action() {
    let data = vm::Data::load();
    for course in data.term_courses() {
        let Course::Page(p) = view::course(&data, Lang::Id, &course.code, "modules", None) else {
            continue;
        };
        for detail in &p.modules.details {
            for m in &detail.materials {
                assert!(
                    m.open.is_some() || m.note.is_some(),
                    "{}: nothing to do with {}",
                    course.code,
                    m.title
                );
            }
        }
    }
}

#[test]
fn a_course_outside_the_term_says_so() {
    match view::course(&vm::Data::load(), Lang::En, "XX0000", "", None) {
        Course::NotFound(text) => assert!(!text.is_empty()),
        other => panic!("{other:?}"),
    }
}
