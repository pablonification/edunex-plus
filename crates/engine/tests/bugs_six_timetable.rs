//! The bug ledger's rules about SIX's timetable (`docs/rust/bugs.toml`):
//!
//! - ad5c8534 (#358): a class SIX lists without a meeting link (greyed out, run by another program) still shows
//!   on the timetable, as the same class, with no check-in asked.

use edunex_core::check_in::checking_in;
use edunex_engine::sources::six::timetable::read_timetable;
use edunex_engine::sources::skipped::Skipped;
use proptest::prelude::*;
use std::path::Path;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/six")
            .join(name),
    )
    .unwrap()
}

/// The month's page with the classes picked by `unlink` (by their place on the page) shown as SIX shows a class
/// without a link: the same text, greyed, no meeting to open.
fn unlinked(page: &str, unlink: &[bool]) -> String {
    let mut out = String::new();
    let mut rest = page;
    let mut n = 0;
    while let Some(at) = rest.find("<a class=\"linkpertemuan\"") {
        let end = at + rest[at..].find('>').unwrap() + 1;
        out.push_str(&rest[..at]);
        if unlink.get(n).copied().unwrap_or(false) {
            out.push_str("<span class=\"text-muted\">");
        } else {
            out.push_str(&rest[at..end]);
        }
        rest = &rest[end..];
        n += 1;
    }
    out.push_str(rest);
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// ad5c8534: whichever classes SIX shows without a link, every class still reads, at the same time with
    /// the same course and activity, nothing left out; one without a link is never one to check in to.
    #[test]
    fn fix_ad5c8534_a_class_six_lists_without_a_link_still_shows_with_no_check_in(unlink in prop::collection::vec(any::<bool>(), 22)) {
        let page = fixture("kelas-jadwal-mahasiswa-2021000001.html");
        let whole = read_timetable(&page, "202610", &Skipped::new()).unwrap();
        let skipped = Skipped::new();
        let read = read_timetable(&unlinked(&page, &unlink), "202610", &skipped).map_err(|e| e.message);
        prop_assert!(read.is_ok(), "{:?}", read.err());
        let read = read.unwrap();
        prop_assert!(skipped.rows().is_empty(), "{:?}", skipped.rows());
        prop_assert_eq!(&read.unread, &whole.unread);
        let key = |s: &edunex_core::models::ClassSession| (s.start as i64, s.end as i64, s.course_code.clone(), s.activity.clone());
        let mut want: Vec<_> = whole.sessions.iter().map(key).collect();
        let mut got: Vec<_> = read.sessions.iter().map(key).collect();
        want.sort();
        got.sort();
        prop_assert_eq!(got, want);
        for session in &read.sessions {
            if session.no_meeting.is_some() {
                for at in [session.start - 300_000.0, session.start, session.end, session.end + 600_000.0] {
                    prop_assert!(!checking_in(session, at));
                }
            }
        }
        let plain = read.sessions.iter().filter(|s| s.no_meeting.is_some()).count();
        prop_assert_eq!(plain, unlink.iter().filter(|u| **u).count());
    }
}
