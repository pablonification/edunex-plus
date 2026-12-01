//! Addresses of official pages the app opens or reads (`src/core/links.ts`): where SIX shows each of the
//! Student's records, its timetable and a class's popup, and ITB's academic calendar.

use crate::models::{AcademicCalendar, CalendarKind};

pub const EDUNEX_WEB: &str = "https://edunex.itb.ac.id";
pub const SIX_WEB: &str = "https://six.itb.ac.id";
/// ITB's academic calendar as a feed, the short link on SIX's home page ("Kalender Pendidikan ITB
/// (iCalendar)"); it redirects to the current file.
pub const ITB_CALENDAR_FEED: &str = "https://goitb.id/KalenderPendidikan-ics";

pub fn edunex_course_url(course_id: f64) -> String {
    format!(
        "{EDUNEX_WEB}/courses/{}",
        crate::json::number_to_string(course_id)
    )
}

/// SIX's student status page: this term's courses with SKS and attendance.
pub fn six_status_url(nim: &str) -> String {
    format!("{SIX_WEB}/app/mahasiswa:{nim}/statusmhs")
}

/// Who SIX's own page addresses name: the NIM, SIX's id for the Student, the term ("2026-1").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SixAddress<'a> {
    pub nim: &'a str,
    pub student_id: &'a str,
    pub term: &'a str,
}

/// Where SIX shows each of the Student's records, as a path: the pages the app reads them from
/// (`sixRecordPaths`).
pub mod six_record_paths {
    use super::SixAddress;

    pub fn transcript(who: &SixAddress<'_>) -> String {
        format!(
            "/app/mahasiswa:{}/statusmhs/transkrip/historis/{}",
            who.nim, who.student_id
        )
    }
    pub fn progress(who: &SixAddress<'_>) -> String {
        format!(
            "/app/mahasiswa:{}/statusmhs/transkrip/kurikulum/{}",
            who.nim, who.student_id
        )
    }
    pub fn curricula(nim: &str) -> String {
        format!("/app/mahasiswa:{nim}/kurikulum/kurikulum/list")
    }
    pub fn schemes(who: &SixAddress<'_>) -> String {
        format!(
            "/app/mahasiswa:{}/statusmhs/program-integrasi/riwayat/{}",
            who.nim, who.student_id
        )
    }
    pub fn krs(who: &SixAddress<'_>) -> String {
        format!(
            "/app/mahasiswa:{}+{}/registrasi/rencanastudi/{}",
            who.nim, who.term, who.student_id
        )
    }
    pub fn bills(nim: &str) -> String {
        format!("/app/mahasiswa:{nim}/keuangan")
    }
    pub fn syllabus(nim: &str, course_id: &str) -> String {
        format!("/app/mahasiswa:{nim}/kurikulum/silabus/{course_id}/view")
    }
}

/// SIX's timetable, as a path.
pub fn six_timetable_path(who: &SixAddress<'_>) -> String {
    format!(
        "/app/mahasiswa:{}+{}/kelas/jadwal/mahasiswa/{}",
        who.nim, who.term, who.student_id
    )
}

/// SIX's month timetable page, where the Student checks a meeting: this month, or the month (WIB) of `at`.
pub fn six_timetable_url(who: &SixAddress<'_>, at: Option<f64>) -> String {
    let path = six_timetable_path(who);
    let Some(at) = at else {
        return format!("{SIX_WEB}{path}");
    };
    let iso = crate::js::iso_string(at + 7.0 * 3_600_000.0).unwrap_or_default();
    let month: String = iso.chars().take(7).filter(|c| *c != '-').collect();
    format!("{SIX_WEB}{path}?bulan={month}")
}

/// The popup of one class meeting, as SIX's timetable loads it when the class is clicked (its `data-url`).
pub fn six_meeting_path(who: &SixAddress<'_>, meeting_id: &str) -> String {
    format!(
        "/app/mahasiswa:{}+{}/kelas/pertemuan/{meeting_id}/mhs/{}?returnTo={}",
        who.nim,
        who.term,
        who.student_id,
        six_timetable_path(who).replacen('+', "%2B", 1)
    )
}

/// The SIX page a dataset is read from, where the Student can check a row the app left out of it, or the
/// page that changed.
pub fn six_page_of(dataset: &str, who: &SixAddress<'_>) -> String {
    let path = match dataset {
        "six.courses" => return six_status_url(who.nim),
        "six.schedule" => return six_timetable_url(who, None),
        "six.transcript" => six_record_paths::transcript(who),
        "six.progress" => six_record_paths::progress(who),
        "six.curriculum" => six_record_paths::curricula(who.nim),
        "six.krs" => six_record_paths::krs(who),
        "six.bills" => six_record_paths::bills(who.nim),
        _ => String::new(),
    };
    format!("{SIX_WEB}{path}")
}

/// ITB's academic calendar to read, as SIX's home page links it: the document of the term's academic year
/// ("Kalender Pendidikan ITB 2026-2027", year 2026) once the calendar read has that year's exam weeks (ITB
/// publishes the two together). Else SIX's home page, which lists every year's. (url, year)
pub fn itb_calendar(
    term: Option<&str>,
    calendar: Option<&AcademicCalendar>,
) -> (String, Option<f64>) {
    let year = term.and_then(|term| {
        let (year, half) = term.split_once('-')?;
        (year.len() == 4
            && year.bytes().all(|b| b.is_ascii_digit())
            && matches!(half, "1" | "2" | "3"))
        .then_some(year)
    });
    let published = year.is_some_and(|year| {
        calendar.is_some_and(|calendar| {
            calendar.events.iter().any(|e| {
                matches!(e.kind, CalendarKind::Uts | CalendarKind::Uas)
                    && e.term
                        .as_deref()
                        .is_some_and(|t| t.starts_with(&format!("{year}-")))
            })
        })
    });
    match year {
        Some(year) if published => (
            format!("https://goitb.id/Kalender-Pendidikan-{year}"),
            Some(crate::js::number(year)),
        ),
        _ => (SIX_WEB.to_string(), None),
    }
}
