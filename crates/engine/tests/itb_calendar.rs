//! ITB's academic calendar (`test/engine/itb-calendar.test.ts`, and ITB's half of
//! `network-sign-in.test.ts`): read from its public feed into dated events the rest of the app reasons with,
//! read once a day, kept when offline, and not mistaken for a change when the network's own sign-in answers.

mod itb_world;

use edunex_core::models::{AcademicCalendar, CalendarEvent, CalendarKind};
use edunex_engine::errors::ErrorKind;
use edunex_engine::sources::itb::calendar::{kind_of, read_calendar};
use itb_world::{DAY, HOUR, Launch, SignIn};
use serde_json::json;

fn calendar(h: &Launch) -> AcademicCalendar {
    serde_json::from_value(h.dataset("itb.calendar").expect("a calendar")).unwrap()
}

fn find(events: &[CalendarEvent], kind: CalendarKind, term: &str) -> Vec<CalendarEvent> {
    events
        .iter()
        .filter(|e| e.kind == kind && e.term.as_deref() == Some(term))
        .cloned()
        .collect()
}

fn days(events: &[CalendarEvent], kind: CalendarKind, term: &str) -> Vec<String> {
    find(events, kind, term)
        .into_iter()
        .map(|e| {
            if e.first_day == e.last_day {
                e.first_day
            } else {
                format!("{}..{}", e.first_day, e.last_day)
            }
        })
        .collect()
}

fn calendar_reads(h: &Launch) -> usize {
    h.itb.seen("goitb.id").len()
}

/// 2026-10-12 00:00 WIB.
const UTS_START: f64 = 1_791_738_000_000.0;

#[test]
fn reads_the_public_feed_into_dated_events_with_what_each_one_means() {
    let h = Launch::new(&[]);
    h.run("itb.calendar").unwrap();
    let events = calendar(&h).events;
    assert_eq!(events.len(), 110);
    assert_eq!(
        serde_json::to_value(find(&events, CalendarKind::Uts, "2026-1")).unwrap(),
        json!([{
            "id": "2026-2027-1-masa-ujian-tengah",
            "title": "Masa Ujian Tengah Semester I-2026/2027",
            "kind": "uts",
            "term": "2026-1",
            "start": UTS_START,
            "end": UTS_START + 5.0 * 86_400_000.0,
            "allDay": true,
            "firstDay": "2026-10-12",
            "lastDay": "2026-10-16",
        }])
    );
    use CalendarKind::*;
    assert_eq!(days(&events, LectureStart, "2026-1"), ["2026-08-24"]);
    assert_eq!(days(&events, LectureEnd, "2026-1"), ["2026-12-04"]);
    assert_eq!(days(&events, Uas, "2026-1"), ["2026-12-07..2026-12-22"]);
    assert_eq!(days(&events, Drs, "2026-1"), ["2026-08-12..2026-08-20"]);
    assert_eq!(days(&events, Urs, "2026-1"), ["2026-09-15..2026-09-18"]);
    assert_eq!(days(&events, UktDeadline, "2026-1"), ["2026-08-23"]);
    assert_eq!(
        days(&events, Questionnaire, "2026-1"),
        ["2026-11-30..2026-12-11"]
    );
    assert_eq!(days(&events, GradeDeadline, "2026-1"), ["2027-01-08"]);
    assert_eq!(days(&events, Drs, "2026-3"), ["2027-06-15..2027-06-18"]);
    let checks: Vec<&str> = events
        .iter()
        .filter(|e| e.kind == ProgressCheck)
        .map(|e| e.first_day.as_str())
        .collect();
    assert_eq!(checks, ["2026-08-03", "2027-01-18", "2027-08-02"]);
    let holidays: Vec<&str> = events
        .iter()
        .filter(|e| e.kind == Holiday)
        .map(|e| e.title.as_str())
        .collect();
    assert_eq!(
        holidays,
        [
            "Libur Kuliah dalam rangka Hari Raya Natal",
            "Libur Kuliah dalam rangka Hari Raya Idul Fitri*)"
        ]
    );
    // Escaped commas come out as commas.
    let ijazah = events
        .iter()
        .find(|e| e.id == "2026-penerbitan-ijazah-yudisium-mei")
        .unwrap();
    assert_eq!(ijazah.kind, Graduation);
    assert_eq!(
        ijazah.title,
        "Penerbitan Ijazah Yudisium Mei 2026, Juni 2026, dan Juli 2026 (Revisi-02)"
    );
    // Events the app doesn't know stay, as "other".
    assert_eq!(
        events
            .iter()
            .find(|e| e
                .title
                .starts_with("Sidang Terbuka Dalam Rangka Dies Natalis"))
            .unwrap()
            .kind,
        Other
    );
    // In time order.
    assert!(events.windows(2).all(|w| w[0].start <= w[1].start));
}

#[test]
fn is_read_once_a_day_not_on_every_run() {
    let h = Launch::new(&[]);
    h.run("itb.calendar").unwrap();
    assert_eq!(calendar_reads(&h), 1);
    // A run soon after (a refresh, while the catalog is still being read) doesn't read the calendar again.
    h.wait(12 * HOUR);
    h.run("itb.calendar").unwrap();
    assert_eq!(calendar_reads(&h), 1);
    h.wait(13 * HOUR);
    h.run("itb.calendar").unwrap();
    assert_eq!(calendar_reads(&h), 2);
    // A pull to refresh on the phone leaves a calendar read within the day alone.
    assert_eq!(
        h.context.feed_named("itb.calendar").unwrap().refresh_after,
        Some(20 * HOUR)
    );
}

#[test]
fn read_again_unchanged_the_stored_copy_is_kept_so_nothing_is_redrawn() {
    let h = Launch::new(&[]);
    h.run("itb.calendar").unwrap();
    let stored = calendar(&h);
    h.wait(25 * HOUR);
    h.run("itb.calendar").unwrap();
    assert_eq!(calendar_reads(&h), 2);
    assert_eq!(calendar(&h), stored);
    // Read once a day, not on every run once the stored copy is a day old: this run read it.
    h.wait(12 * HOUR);
    h.run("itb.calendar").unwrap();
    assert_eq!(calendar_reads(&h), 2);
    // Its "checked" date is moved on once it's a few days old.
    h.wait(3 * DAY);
    h.run("itb.calendar").unwrap();
    let moved = calendar(&h);
    assert!(moved.checked_at > stored.checked_at);
    assert_eq!(moved.events, stored.events);
}

#[test]
fn a_feed_that_isnt_a_calendar_is_a_vendor_change() {
    let error = read_calendar("<html></html>", 1.0).unwrap_err();
    assert_eq!(error.kind, ErrorKind::VendorChanged);
}

#[test]
fn calendar_changed_a_moved_exam_week_shows_on_the_next_daily_read() {
    let h = Launch::new(&[]);
    h.run("itb.calendar").unwrap();
    {
        let mut text = h.itb.calendar.lock().unwrap();
        let moved = text.replace(
            "DTSTART;VALUE=DATE:20261012\nDTEND;VALUE=DATE:20261017\nDTSTAMP:20260710T000000Z\nUID:2026-2027-1-masa-ujian-tengah",
            "DTSTART;VALUE=DATE:20261019\nDTEND;VALUE=DATE:20261024\nDTSTAMP:20260710T000000Z\nUID:2026-2027-1-masa-ujian-tengah",
        );
        assert_ne!(*text, moved, "the recorded feed has the exam week");
        *text = moved;
    }
    h.wait(25 * HOUR);
    h.run("itb.calendar").unwrap();
    let uts = find(&calendar(&h).events, CalendarKind::Uts, "2026-1").remove(0);
    assert_eq!(
        (uts.first_day.as_str(), uts.last_day.as_str()),
        ("2026-10-19", "2026-10-23")
    );
}

#[test]
fn a_feed_that_is_no_longer_a_calendar_says_itb_changed_something_and_keeps_the_last_copy() {
    let h = Launch::new(&[]);
    h.run("itb.calendar").unwrap();
    *h.itb.calendar.lock().unwrap() =
        "<!DOCTYPE html><html><body>Halaman tidak ditemukan</body></html>".into();
    h.wait(25 * HOUR);
    let error = h.run("itb.calendar").unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::VendorChanged, "ITB's calendar: Not a calendar")
    );
    assert_eq!(calendar(&h).events.len(), 110);
}

#[test]
fn offline_with_a_cached_copy_the_calendar_stays_and_the_run_says_offline() {
    let first = Launch::new(&[]);
    first.run("itb.calendar").unwrap();
    first.wait(2 * DAY);
    *first.itb.offline.lock().unwrap() = true;
    let again = first.again();
    assert_eq!(calendar(&again).events.len(), 110);
    let error = again.run("itb.calendar").unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (ErrorKind::Offline, "ITB's calendar is unreachable")
    );
    assert!(error.unreachable);
    assert_eq!(calendar(&again).events.len(), 110);
}

#[test]
fn titles_itb_wrote_in_other_years_too_and_the_kinds_the_full_calendar_groups_by() {
    use CalendarKind::*;
    // These two used to fall through to "other".
    assert_eq!(
        kind_of("Pemantauan dan Evaluasi Kemajuan Studi Mahasiswa"),
        ProgressCheck
    );
    assert_eq!(
        kind_of("Batas Akhir Pemasukan Nilai Mata Kuliah Semester I-2024/2025"),
        GradeDeadline
    );
    assert_eq!(
        kind_of(
            "Batas Akhir Kategori Tepat Waktu Pemasukan Nilai Akhir Mata Kuliah Semester I-2026/2027"
        ),
        GradeDeadline
    );
    assert_eq!(
        kind_of(
            "Batas Waktu Pemasukan Nilai Konversi Aktivitas Kemahasiswaan Semester II-2025/2026"
        ),
        Other
    );
    assert_eq!(
        kind_of("Batas Akhir Perubahan Nilai Mata Kuliah Semester I-2026/2027"),
        GradeChangeDeadline
    );
    assert_eq!(
        kind_of("Batas Akhir Pengajuan Cuti Semester I-2026/2027"),
        Leave
    );
    assert_eq!(
        kind_of(
            "Batas Akhir Pengajuan Perpanjangan Waktu Studi Semester I-2026/2027 dari mahasiswa"
        ),
        StudyExtension
    );
    assert_eq!(kind_of("Yudisium ITB Bulan Juli 2026"), Graduation);
    assert_eq!(
        kind_of("Hari Wisuda Ketiga Tahun Akademik 2025/2026 (Revisi)"),
        Graduation
    );
    assert_eq!(
        kind_of(
            "Batas Waktu Pemenuhan Persyaratan Administrasi Kelulusan untuk Yudisium September 2026"
        ),
        Graduation
    );
}

#[test]
fn answered_by_the_networks_sign_in_page_no_connection_and_it_reads_once_through() {
    let h = Launch::new(&[]);
    *h.itb.sign_in_first.lock().unwrap() = Some(SignIn::Page);
    let error = h.run("itb.calendar").unwrap_err();
    assert_eq!(error.kind, ErrorKind::Offline);
    assert_eq!(
        error.message,
        "The network's sign-in (gate-dev2.itb.ac.id) answered for ITB's calendar"
    );
    assert!(h.dataset("itb.calendar").is_none());
    *h.itb.sign_in_first.lock().unwrap() = None;
    h.wait(HOUR);
    h.run("itb.calendar").unwrap();
    assert!(!calendar(&h).events.is_empty());
}

#[test]
fn redirected_to_the_networks_sign_in_form_no_connection_not_the_calendar_changing() {
    let h = Launch::new(&[]);
    *h.itb.sign_in_first.lock().unwrap() = Some(SignIn::Redirect);
    let error = h.run("itb.calendar").unwrap_err();
    assert_eq!(error.kind, ErrorKind::Offline);
    assert!(h.dataset("itb.calendar").is_none());
}
