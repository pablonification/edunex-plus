//! SIX's "Tandai Hadir" (mark present, `six/check-in.ts`): during a class, the class's popup on SIX's
//! timetable can show a button the Student presses to be counted present. The app never presses it. While a
//! class is on, it reads that popup every two minutes, the way the timetable loads it, so the Student hears
//! the moment the button shows. One class means about one SIX request every two minutes, at human pace in
//! SIX's shared line, and nothing at all outside class.

use super::dates::{DAY, MINUTE};
use super::html::{clean, parse};
use super::pages::{SixPages, pages_for, paths};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::sources::source::{Datasets, Feed, SourceContext};
use edunex_core::models::datasets as ds;
use edunex_core::models::{ClassSession, SixCheckIn, SixCheckInState};
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Weak};

/// The popup is read from this long before the class starts…
pub const CHECK_IN_EARLY: Millis = 5 * MINUTE;
/// …to this long after it ends: a lecturer may open it at the end.
pub const CHECK_IN_LATE: Millis = 10 * MINUTE;
/// How often, while a class is on.
pub const CHECK_IN_EVERY: Millis = 2 * MINUTE;
/// What was seen is kept this long, so Beranda still knows after the class.
const KEEP: f64 = (2 * DAY) as f64;

/// The button's words, as SIX writes them, and as its English pages might (never recorded).
static BUTTON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(tandai hadir|mark (as )?(present|attendance))$").unwrap());

/// While the app reads the class's popup for its button (`checkingIn` in `src/core/check-in.ts`).
pub fn checking_in(session: &ClassSession, now: f64) -> bool {
    session.no_meeting.is_none()
        && session.start - CHECK_IN_EARLY as f64 <= now
        && now <= session.end + CHECK_IN_LATE as f64
}

/// Whether a class's popup shows the "Tandai Hadir" button, ready to press.
pub fn shows_check_in(html: &str) -> bool {
    let doc = parse(html);
    doc.root()
        .find("button, a, input[type=submit], input[type=button]")
        .iter()
        .any(|button| {
            if button.is("[disabled], .disabled, [aria-disabled=true]") {
                return false;
            }
            let words = if button.tag() == "input" {
                button.attr("value").unwrap_or("").to_string()
            } else {
                button.text()
            };
            BUTTON.is_match(&clean(&words))
        })
}

/// What reading the popup again says, from what was known before. Pressed in the SIX window and no button
/// now, it's gone too, and keeps when it was pressed; still showing, the press didn't take.
pub fn next_check_in(before: Option<&SixCheckIn>, shows: bool, now: f64) -> SixCheckIn {
    let pressed_at = before.and_then(|b| b.pressed_at);
    let state = if shows {
        SixCheckInState::Open
    } else if before
        .is_some_and(|b| matches!(b.state, SixCheckInState::Open | SixCheckInState::Gone))
        || pressed_at.is_some()
    {
        SixCheckInState::Gone
    } else {
        SixCheckInState::Waiting
    };
    if let Some(before) = before.filter(|b| b.state == state) {
        return before.clone();
    }
    SixCheckIn {
        state,
        since: now,
        pressed_at: if state == SixCheckInState::Gone {
            pressed_at
        } else {
            None
        },
    }
}

/// The Student pressed something in a class's popup in the app's SIX window: marked, without changing what
/// was seen, and the popup and SIX's count read again at once.
pub fn check_in_pressed(context: &dyn SourceContext, meeting_id: &str) -> Result<(), EngineError> {
    let now = context.clock().now() as f64;
    let schedule = context.get::<ds::SixSchedule>().unwrap_or_default();
    let Some(session) = schedule.iter().find(|s| s.id == meeting_id) else {
        return Ok(());
    };
    if !checking_in(session, now) {
        return Ok(());
    }
    let mut saved = context.get::<ds::SixCheckIn>().unwrap_or_default();
    let before = saved.get(meeting_id).cloned();
    if before.as_ref().map(|b| b.state) != Some(SixCheckInState::Gone) {
        let mut marked = before.unwrap_or(SixCheckIn {
            state: SixCheckInState::Waiting,
            since: now,
            pressed_at: None,
        });
        marked.pressed_at = Some(now);
        saved.insert(meeting_id.to_string(), marked);
        context.set::<ds::SixCheckIn>(&saved, &[])?;
    }
    context.run_now(Box::new(|feed| {
        feed == "six.checkIn" || feed == "six.status"
    }));
    Ok(())
}

pub fn register_six_check_in_feed(context: &Arc<dyn SourceContext>, pages: &Arc<dyn SixPages>) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let pages = pages.clone();
    context.feed(Feed::new(
        "six.checkIn",
        CHECK_IN_EVERY,
        20_000,
        move |current, read| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let pages = pages_for(&pages, read);
            run_check_in(&*context, &*pages, current)
        },
    ));
}

/// One run of "six.checkIn".
pub fn run_check_in(
    context: &dyn SourceContext,
    pages: &dyn SixPages,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let now = context.clock().now() as f64;
    let saved = context.get::<ds::SixCheckIn>();
    let kept: BTreeMap<String, SixCheckIn> = saved
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, check)| now - check.since < KEEP)
        .collect();
    // A class whose button came and went is done: it isn't read again.
    let due: Vec<ClassSession> = context
        .get::<ds::SixSchedule>()
        .unwrap_or_default()
        .into_iter()
        .filter(|s| {
            checking_in(s, now) && kept.get(&s.id).map(|k| k.state) != Some(SixCheckInState::Gone)
        })
        .collect();
    if due.is_empty() {
        if let Some(saved) = &saved
            && kept.len() != saved.len()
        {
            context.set::<ds::SixCheckIn>(&kept, &[])?;
        }
        return Ok(());
    }
    // The first value after sign-in is silent for alerts: an empty one first, so a button already showing isn't.
    if saved.is_none() {
        context.set::<ds::SixCheckIn>(&BTreeMap::new(), &[])?;
    }
    let who = pages.who()?;
    let mut next = kept;
    let mut failed: Option<EngineError> = None;
    for session in &due {
        let html = match pages.page(&paths::meeting(&who, &session.id), true) {
            Ok(html) => html,
            // Offline, signed out or SIX wanting the Student elsewhere first is all of SIX: no use reading on.
            // Anything else is this class's popup; the next class is still read.
            Err(error)
                if error.is(ErrorKind::Offline)
                    || error.is(ErrorKind::Unauthorized)
                    || error.is(ErrorKind::ActionNeeded) =>
            {
                return Err(error);
            }
            Err(error) => {
                failed.get_or_insert(error);
                continue;
            }
        };
        if !current() {
            return Ok(());
        }
        // A press marked while this read was on the way counts too.
        let latest = context
            .get::<ds::SixCheckIn>()
            .and_then(|c| c.get(&session.id).cloned());
        let before = latest.or_else(|| next.get(&session.id).cloned());
        let seen = next_check_in(
            before.as_ref(),
            shows_check_in(&html),
            context.clock().now() as f64,
        );
        next.insert(session.id.clone(), seen);
    }
    context.set::<ds::SixCheckIn>(&next, &[])?;
    match failed {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
