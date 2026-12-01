//! Grade alerts (`alerts/grades.ts`, #78), from SIX's transcript and ITB's academic calendar: a grade that
//! appears or changes (once per course and grade, with the IPK it leaves), and the course questionnaire
//! (SIX hides a grade until it's filled) at the start of ITB's questionnaire window and two days before it
//! closes, while a course of this term still has no grade.

use super::data::parse;
use super::shared::js::to_fixed;
use super::shared::records::grade_changes;
use super::shared::time::{DAY, HOUR};
use super::{AlertDraft, Change, Context, PlannedAlert, bare, text};
use edunex_core::models::{AlertKind, CalendarKind, Route, SourceId, Standing, Transcript};

const MORNING: f64 = 8.0 * HOUR;

pub fn new_grades(change: &Change<'_>, _ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "six.transcript" {
        return Vec::new();
    }
    let Some(next) = parse::<Transcript>(change.next) else {
        return Vec::new();
    };
    let previous = change.previous.and_then(parse::<Transcript>);
    let ipk = next.ipk.six.or(next.ipk.computed);
    let ipk = ipk.map_or("-".to_string(), |i| to_fixed(i, 2));
    grade_changes(previous.as_ref(), &next)
        .into_iter()
        .map(|c| AlertDraft {
            id: format!("grade:{}:{}:{}", c.term, c.code, c.to),
            kind: AlertKind::Grade,
            source: SourceId::Six,
            title: match &c.from {
                None => text(
                    "alert.grade.new",
                    vec![("course", (&c.code).into()), ("grade", (&c.to).into())],
                ),
                Some(from) => text(
                    "alert.grade.changed",
                    vec![
                        ("course", (&c.code).into()),
                        ("from", from.into()),
                        ("grade", (&c.to).into()),
                    ],
                ),
            },
            body: Some(text(
                "alert.grade.body",
                vec![("name", (&c.name).into()), ("ipk", (&ipk).into())],
            )),
            target: Route::Grades {},
            check_in: None,
            urgent: None,
        })
        .collect()
}

pub fn questionnaire_reminder(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let (Some(transcript), Some(calendar)) = (ctx.data.transcript(), ctx.data.calendar()) else {
        return Vec::new();
    };
    // The term in progress: SIX's, else the KRS's, else the transcript's latest.
    let term = match ctx.data.six_student() {
        Some(student) => Some(student.term.clone()),
        None => ctx
            .data
            .krs()
            .map(|k| k.term.clone())
            .or_else(|| transcript.terms.last().map(|t| t.term.clone())),
    };
    let pending = transcript
        .terms
        .iter()
        .find(|t| Some(&t.term) == term.as_ref())
        .map_or(0, |t| {
            t.courses
                .iter()
                .filter(|c| c.standing == Standing::Pending)
                .count()
        });
    // `!term` in TS: an empty term is none.
    let Some(term) = term.filter(|t| !t.is_empty()) else {
        return Vec::new();
    };
    if pending == 0 {
        return Vec::new();
    }
    let mut planned = Vec::new();
    for event in &calendar.events {
        if event.kind != CalendarKind::Questionnaire || event.term.as_deref() != Some(term.as_str())
        {
            continue;
        }
        let mut remind = |at: f64, which: &str| {
            planned.push(PlannedAlert {
                draft: AlertDraft {
                    id: format!("grade.questionnaire:{}:{which}", event.id),
                    kind: AlertKind::Grade,
                    source: SourceId::Itb,
                    title: bare(if which == "open" {
                        "alert.questionnaire.open"
                    } else {
                        "alert.questionnaire.closing"
                    }),
                    body: Some(text(
                        "alert.questionnaire.body",
                        vec![("count", pending.into())],
                    )),
                    target: Route::Grades {},
                    check_in: None,
                    urgent: None,
                },
                at,
                until: event.end,
            });
        };
        remind(event.start + MORNING, "open");
        // The window closes at the end of its last day: two days before, in the morning.
        let closing = event.end - 3.0 * DAY + MORNING;
        if closing > event.start + MORNING {
            remind(closing, "closing");
        }
    }
    planned
}
