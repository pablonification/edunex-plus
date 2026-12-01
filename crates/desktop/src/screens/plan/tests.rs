//! Rencana studi against Electron's own window on the demo (its KRS tab), and SIX signed out.

use super::view;
use crate::vm::{self, Lang};

#[test]
fn the_krs_says_what_electron_says() {
    let p = view::plan(&vm::Data::load(), Lang::Id, "krs");
    assert_eq!(
        p.tabs,
        ["Rencana", "Kurikulum", "KRS", "UKT", "Kalender akademik"]
    );
    assert_eq!(p.tab, 2);
    let k = p.krs.expect("the demo's KRS");
    assert_eq!(k.title, "KRS sah, tapi ada 1 bentrok");
    assert_eq!(
        k.overlap.as_deref(),
        Some("KU5014 dan PL3032 bentrok di 5 pertemuan, berikutnya Kam 8 Okt, 16:00–16:30.")
    );
    assert_eq!(k.hint, "Tanyakan ke dosennya jam mana yang dipakai.");
    assert_eq!(k.sks, "14 dari maks. 24 SKS");
    assert_eq!(k.same_class.as_deref(), Some("Semua di kelas 01"));
    assert_eq!(k.courses[2].clash.as_deref(), Some("Bentrok dengan PL3032"));
    let steps: Vec<_> = k.rounds[0]
        .1
        .iter()
        .map(|s| (s.label.as_str(), s.when.as_str()))
        .collect();
    assert_eq!(
        steps,
        [
            ("Dikirim", "16 Agu"),
            ("Disetujui dosen wali", "18 Agu"),
            ("UKT dibayar", "Rp5.400.000"),
            ("Disahkan (KSM)", "20 Agu")
        ]
    );
    assert_eq!(k.rounds[1].0, "Perubahan rencana studi (URS)");
}

#[test]
fn the_calendar_and_ukt_tabs_have_rows() {
    let p = view::plan(&vm::Data::load(), Lang::En, "deadlines");
    assert!(!p.deadlines.is_empty());
    assert!(p.deadlines_empty.is_none());
    let p = view::plan(&vm::Data::load(), Lang::Id, "bills");
    assert!(!p.bills.is_empty());
}
