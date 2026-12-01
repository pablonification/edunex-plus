//! Where SIX shows each of the Student's records, its timetable and a class's popup (`src/core/links.ts`,
//! as `test/engine/six-*.test.ts` read them through the pretend SIX), the check-in window
//! (`src/core/check-in.ts`), and which of ITB's calendars to open.

use edunex_core::check_in::{CHECK_IN_EARLY, CHECK_IN_LATE, checking_in};
use edunex_core::links::{
    SixAddress, itb_calendar, six_meeting_path, six_page_of, six_record_paths as at,
    six_timetable_url,
};
use edunex_core::models::{AcademicCalendar, ClassSession};

const WHO: SixAddress<'static> = SixAddress {
    nim: "18223901",
    student_id: "2021000001",
    term: "2026-1",
};

#[test]
fn every_record_has_its_page() {
    assert_eq!(
        at::transcript(&WHO),
        "/app/mahasiswa:18223901/statusmhs/transkrip/historis/2021000001"
    );
    assert_eq!(
        at::progress(&WHO),
        "/app/mahasiswa:18223901/statusmhs/transkrip/kurikulum/2021000001"
    );
    assert_eq!(
        at::curricula(WHO.nim),
        "/app/mahasiswa:18223901/kurikulum/kurikulum/list"
    );
    assert_eq!(
        at::schemes(&WHO),
        "/app/mahasiswa:18223901/statusmhs/program-integrasi/riwayat/2021000001"
    );
    assert_eq!(
        at::krs(&WHO),
        "/app/mahasiswa:18223901+2026-1/registrasi/rencanastudi/2021000001"
    );
    assert_eq!(at::bills(WHO.nim), "/app/mahasiswa:18223901/keuangan");
    assert_eq!(
        at::syllabus(WHO.nim, "47837"),
        "/app/mahasiswa:18223901/kurikulum/silabus/47837/view"
    );
    assert_eq!(
        six_page_of("six.courses", &WHO),
        "https://six.itb.ac.id/app/mahasiswa:18223901/statusmhs"
    );
    assert_eq!(
        six_page_of("six.bills", &WHO),
        "https://six.itb.ac.id/app/mahasiswa:18223901/keuangan"
    );
}

#[test]
fn the_timetable_by_month_and_a_class_popup_as_six_loads_it() {
    // 2026-10-31 23:30 WIB is still October; an hour later (17:30 UTC) it's November 1 in WIB.
    let base =
        "https://six.itb.ac.id/app/mahasiswa:18223901+2026-1/kelas/jadwal/mahasiswa/2021000001";
    assert_eq!(
        six_timetable_url(&WHO, Some(1_793_464_200_000.0)),
        format!("{base}?bulan=202610")
    );
    assert_eq!(
        six_timetable_url(&WHO, Some(1_793_467_800_000.0)),
        format!("{base}?bulan=202611")
    );
    assert_eq!(
        six_timetable_url(&WHO, None),
        "https://six.itb.ac.id/app/mahasiswa:18223901+2026-1/kelas/jadwal/mahasiswa/2021000001"
    );
    assert_eq!(
        six_meeting_path(&WHO, "2194391"),
        "/app/mahasiswa:18223901+2026-1/kelas/pertemuan/2194391/mhs/2021000001?returnTo=/app/mahasiswa:18223901%2B2026-1/kelas/jadwal/mahasiswa/2021000001"
    );
}

#[test]
fn the_popup_is_read_from_five_minutes_before_class_to_ten_after() {
    let class = ClassSession {
        id: "m1".into(),
        course_code: "PL3002".into(),
        course_name: "PL3002".into(),
        start: 1_000_000_000.0,
        end: 1_007_200_000.0,
        activity: "Kuliah".into(),
        room: None,
        no_meeting: None,
    };
    assert!(!checking_in(&class, class.start - CHECK_IN_EARLY - 1.0));
    assert!(checking_in(&class, class.start - CHECK_IN_EARLY));
    assert!(checking_in(&class, class.end + CHECK_IN_LATE));
    assert!(!checking_in(&class, class.end + CHECK_IN_LATE + 1.0));
    let off = ClassSession {
        no_meeting: Some(edunex_core::model_support::True),
        ..class.clone()
    };
    assert!(!checking_in(&off, class.start));
}

#[test]
fn the_terms_calendar_once_its_exam_weeks_are_out_else_sixs_home() {
    let calendar: AcademicCalendar = serde_json::from_value(serde_json::json!({ "checkedAt": 0, "events": [
        { "id": "u", "title": "UTS", "kind": "uts", "term": "2026-1", "start": 0, "end": 1, "allDay": true, "firstDay": "2026-10-12", "lastDay": "2026-10-16" }
    ] }))
    .unwrap();
    assert_eq!(
        itb_calendar(Some("2026-1"), Some(&calendar)),
        (
            "https://goitb.id/Kalender-Pendidikan-2026".into(),
            Some(2026.0)
        )
    );
    assert_eq!(
        itb_calendar(Some("2027-1"), Some(&calendar)),
        ("https://six.itb.ac.id".into(), None)
    );
    assert_eq!(
        itb_calendar(None, Some(&calendar)),
        ("https://six.itb.ac.id".into(), None)
    );
    assert_eq!(
        itb_calendar(Some("2026-1"), None),
        ("https://six.itb.ac.id".into(), None)
    );
}
