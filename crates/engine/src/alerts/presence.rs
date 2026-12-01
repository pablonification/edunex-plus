//! The Presence alerts (`alerts/presence.ts`, #85): the minute an Edunex Presence window opens, one urgent
//! alert naming what counts there and when it closes; and 15 minutes before it closes, another if the
//! Student still isn't recorded. A window the Student was recorded in, or that closed, never alerts.

use super::shared::attendance::{Activity, presence_action};
use super::shared::time::{LocalZone, MINUTE, clock_time};
use super::{AlertDraft, Context, PlannedAlert, text};
use edunex_core::json::number_to_string;
use edunex_core::models::{AlertKind, AlertText, PresenceSession, Route, SourceId, Task};

const CLOSING_LEAD: f64 = 15.0 * MINUTE;
/// A window this short gets no closing reminder: the opening alert, which says when it closes, is enough.
const SHORT_WINDOW: f64 = 30.0 * MINUTE;

fn body_key(activity: Activity) -> &'static str {
    match activity {
        Activity::Course => "alert.presence.course",
        Activity::Module => "alert.presence.module",
        Activity::Thread => "alert.presence.thread",
        Activity::Assignment => "alert.presence.assignment",
        Activity::Exam => "alert.presence.exam",
        Activity::Vicon => "alert.presence.vicon",
        Activity::Crs => "alert.presence.crs",
        Activity::Other => "alert.presence.other",
    }
}

/// What counts as present in this window, and when it closes.
fn presence_body(zone: &LocalZone, session: &PresenceSession, tasks: &[Task]) -> AlertText {
    let (activity, task) = presence_action(session, tasks);
    // Without the Task in hand, the lecturer's note says it best.
    let note = session.note.as_deref().filter(|n| !n.is_empty());
    let key = if activity == Activity::Assignment && task.is_none() {
        if note.is_some() {
            "alert.presence.note"
        } else {
            "alert.presence.assignmentUnknown"
        }
    } else {
        body_key(activity)
    };
    text(
        key,
        vec![
            ("time", clock_time(zone, session.closes_at).into()),
            (
                "task",
                task.map_or(String::new(), |t| t.title.clone()).into(),
            ),
            ("note", session.note.clone().unwrap_or_default().into()),
        ],
    )
}

/// Every window the Student isn't recorded in yet, with its course code.
fn unrecorded<'a>(ctx: &'a Context<'_>) -> Vec<(&'a String, &'a PresenceSession)> {
    ctx.data
        .presence()
        .into_iter()
        .flat_map(|p| p.iter())
        .flat_map(|(code, sessions)| {
            sessions
                .iter()
                .filter(|s| !s.recorded.as_ref().is_some_and(|r| r.present))
                .map(move |s| (code, s))
        })
        .collect()
}

fn planned(
    ctx: &Context<'_>,
    code: &str,
    session: &PresenceSession,
    id: String,
    kind: AlertKind,
    title: &str,
    at: f64,
) -> PlannedAlert {
    let tasks = ctx.data.tasks().map_or(&[][..], Vec::as_slice);
    PlannedAlert {
        draft: AlertDraft {
            id,
            kind,
            source: SourceId::Edunex,
            title: text(title, vec![("course", code.into())]),
            body: Some(presence_body(ctx.zone, session, tasks)),
            target: Route::Course {
                code: code.to_string(),
                tab: Some("meetings".into()),
                module: None,
            },
            check_in: None,
            urgent: Some(true),
        },
        at,
        until: session.closes_at,
    }
}

pub fn presence_opening(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    unrecorded(ctx)
        .into_iter()
        .map(|(code, s)| {
            planned(
                ctx,
                code,
                s,
                format!(
                    "presence.open:{}:{}",
                    number_to_string(s.id),
                    number_to_string(s.opens_at)
                ),
                AlertKind::PresenceOpen,
                "alert.presenceOpen",
                s.opens_at,
            )
        })
        .collect()
}

pub fn presence_closing(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    unrecorded(ctx)
        .into_iter()
        .filter(|(_, s)| s.closes_at - s.opens_at > SHORT_WINDOW)
        .map(|(code, s)| {
            planned(
                ctx,
                code,
                s,
                format!(
                    "presence.closing:{}:{}",
                    number_to_string(s.id),
                    number_to_string(s.closes_at)
                ),
                AlertKind::PresenceClosing,
                "alert.presenceClosing",
                s.closes_at - CLOSING_LEAD,
            )
        })
        .collect()
}
