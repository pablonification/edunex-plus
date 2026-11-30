//! How SIX-reading code asks for pages (`six/pages.ts`). The SIX client implements it: one page at a time at
//! human pace, a redirect to /login ends the session (Unauthorized), a redirect to a page the app never
//! reads (SIX's Pengkinian Data Induk form) stops there (ActionNeeded), a rate-limit answer pauses SIX.

use crate::errors::EngineError;
use crate::sources::source::FeedRead;
use std::sync::Arc;

/// Who is signed in to SIX.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SixIdentity {
    pub nim: String,
    /// SIX's own id for the Student, used in page addresses.
    pub student_id: String,
    /// "2026-1".
    pub term: String,
}

pub trait SixPages: Send + Sync {
    /// Who is signed in, found from SIX's first pages (kept for the session).
    fn who(&self) -> Result<SixIdentity, EngineError>;
    /// The HTML of a SIX page, by path ("/app/mahasiswa:18223901/statusmhs"). `popup`: a piece SIX's own
    /// page loads into a popup (a class meeting on the timetable), asked for the way that page asks.
    fn page(&self, path: &str, popup: bool) -> Result<String, EngineError>;
    /// These pages for one feed run, noted for its report; None where there's nothing to note (a test's).
    fn for_read(&self, _read: Arc<dyn FeedRead>) -> Option<Arc<dyn SixPages>> {
        None
    }
    /// These pages behind the others in SIX's line (the records, after today's); None where there's no line.
    fn later(&self) -> Option<Arc<dyn SixPages>> {
        None
    }
}

/// `pages` for one feed run, or as they are when there's nothing to note.
pub fn pages_for(pages: &Arc<dyn SixPages>, read: Arc<dyn FeedRead>) -> Arc<dyn SixPages> {
    pages.for_read(read).unwrap_or_else(|| pages.clone())
}

/// Where each record is, for the signed-in Student (`sixRecordPaths` in `src/core/links.ts`).
pub mod paths {
    use super::SixIdentity;

    pub fn transcript(who: &SixIdentity) -> String {
        format!(
            "/app/mahasiswa:{}/statusmhs/transkrip/historis/{}",
            who.nim, who.student_id
        )
    }
    pub fn progress(who: &SixIdentity) -> String {
        format!(
            "/app/mahasiswa:{}/statusmhs/transkrip/kurikulum/{}",
            who.nim, who.student_id
        )
    }
    pub fn curricula(who: &SixIdentity) -> String {
        format!("/app/mahasiswa:{}/kurikulum/kurikulum/list", who.nim)
    }
    pub fn schemes(who: &SixIdentity) -> String {
        format!(
            "/app/mahasiswa:{}/statusmhs/program-integrasi/riwayat/{}",
            who.nim, who.student_id
        )
    }
    pub fn krs(who: &SixIdentity) -> String {
        format!(
            "/app/mahasiswa:{}+{}/registrasi/rencanastudi/{}",
            who.nim, who.term, who.student_id
        )
    }
    pub fn bills(who: &SixIdentity) -> String {
        format!("/app/mahasiswa:{}/keuangan", who.nim)
    }
    pub fn syllabus(who: &SixIdentity, course_id: &str) -> String {
        format!(
            "/app/mahasiswa:{}/kurikulum/silabus/{course_id}/view",
            who.nim
        )
    }
    /// SIX's timetable, as a path.
    pub fn timetable(who: &SixIdentity) -> String {
        format!(
            "/app/mahasiswa:{}+{}/kelas/jadwal/mahasiswa/{}",
            who.nim, who.term, who.student_id
        )
    }
    /// The popup of one class meeting, as SIX's timetable loads it (`sixMeetingPath`).
    pub fn meeting(who: &SixIdentity, meeting_id: &str) -> String {
        format!(
            "/app/mahasiswa:{}+{}/kelas/pertemuan/{meeting_id}/mhs/{}?returnTo={}",
            who.nim,
            who.term,
            who.student_id,
            timetable(who).replacen('+', "%2B", 1)
        )
    }
}
