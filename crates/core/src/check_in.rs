//! SIX's "Tandai Hadir" (mark present, `src/core/check-in.ts`): when the app reads a class's popup on SIX for
//! the button (the engine's SIX check-in feed), shared with Beranda, which says what it saw.

use crate::models::ClassSession;

const MINUTE: f64 = 60_000.0;
/// The popup is read from this long before the class starts…
pub const CHECK_IN_EARLY: f64 = 5.0 * MINUTE;
/// …to this long after it ends: a lecturer may open it at the end.
pub const CHECK_IN_LATE: f64 = 10.0 * MINUTE;
/// How often, while a class is on.
pub const CHECK_IN_EVERY: f64 = 2.0 * MINUTE;

/// While the app reads the class's popup for its button.
pub fn checking_in(session: &ClassSession, now: f64) -> bool {
    session.no_meeting.is_none()
        && session.start - CHECK_IN_EARLY <= now
        && now <= session.end + CHECK_IN_LATE
}
