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
    /// [`SixPages::who`] asked from `depth` async functions below a feed's run in TS (`readSchedule`,
    /// `fetchCurriculum`: 1): a failure reaches that run as many turns later.
    fn who_within(&self, _depth: u8) -> Result<SixIdentity, EngineError> {
        self.who()
    }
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

/// Where each record is, for the signed-in Student (`sixRecordPaths` in `src/core/links.ts`, now core's
/// [`edunex_core::links`]).
pub mod paths {
    use super::SixIdentity;
    use edunex_core::links::{self, SixAddress, six_record_paths as at};

    fn address(who: &SixIdentity) -> SixAddress<'_> {
        SixAddress {
            nim: &who.nim,
            student_id: &who.student_id,
            term: &who.term,
        }
    }

    pub fn transcript(who: &SixIdentity) -> String {
        at::transcript(&address(who))
    }
    pub fn progress(who: &SixIdentity) -> String {
        at::progress(&address(who))
    }
    pub fn curricula(who: &SixIdentity) -> String {
        at::curricula(&who.nim)
    }
    pub fn schemes(who: &SixIdentity) -> String {
        at::schemes(&address(who))
    }
    pub fn krs(who: &SixIdentity) -> String {
        at::krs(&address(who))
    }
    pub fn bills(who: &SixIdentity) -> String {
        at::bills(&who.nim)
    }
    pub fn syllabus(who: &SixIdentity, course_id: &str) -> String {
        at::syllabus(&who.nim, course_id)
    }
    /// SIX's timetable, as a path.
    pub fn timetable(who: &SixIdentity) -> String {
        links::six_timetable_path(&address(who))
    }
    /// The popup of one class meeting, as SIX's timetable loads it (`sixMeetingPath`).
    pub fn meeting(who: &SixIdentity, meeting_id: &str) -> String {
        links::six_meeting_path(&address(who), meeting_id)
    }
}
