//! KRS, UKT and ITB calendar alerts (`alerts/academic.ts`, #80): the advisor approving or SIX making the
//! KRS official and every course added, removed, moved or un-approved; a new bill, 7 days and 1 day before
//! the next payment is due, and once overdue; ITB's DRS/URS windows, UKT deadline and questionnaire.
//! Short-semester windows don't alert: that semester is optional.

use super::data::parse;
use super::shared::records::{
    KrsChange, day_vars, krs_changes, rupiah, step_done, term_vars, wib_morning,
};
use super::shared::time::{DAY, wib_day};
use super::{AlertDraft, Change, Context, PlannedAlert, V, bare, text};
use edunex_core::json::{number_to_string, stringify};
use edunex_core::models::{
    AlertKind, AlertText, Bill, BillStatus, CalendarKind, KrsPlan, KrsState, KrsStepsUndatedItem,
    Route, SourceId,
};
use serde_json::{Map, Value};

fn krs_target() -> Route {
    Route::Plan {
        tab: Some("krs".into()),
    }
}

/// A course's change in words, with its vars in the order TS writes them (the id carries their JSON).
fn course_text(
    change: &KrsChange,
    before: &KrsPlan,
) -> Option<(String, Vec<(&'static str, Value)>)> {
    let s = |v: &str| Value::String(v.to_string());
    match change {
        KrsChange::Added { code } => Some((
            "alert.krs.added".into(),
            vec![("code", s(code)), ("course", s(code))],
        )),
        KrsChange::Removed { code } => Some((
            "alert.krs.removed".into(),
            vec![("code", s(code)), ("course", s(code))],
        )),
        KrsChange::Changed {
            code,
            class_no,
            sks,
            approved,
        } => {
            let was = before.courses.iter().find(|c| c.code == *code);
            let vars = vec![
                ("code", s(code)),
                ("course", s(code)),
                ("classNo", s(class_no.as_deref().unwrap_or("-"))),
                (
                    "sks",
                    sks.map_or(s("-"), |n| {
                        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
                    }),
                ),
            ];
            // Said by what changed between two reads: a detail SIX wrote another way either time isn't one.
            let key = match was {
                Some(w)
                    if w.class_no.is_some() && class_no.is_some() && w.class_no != *class_no =>
                {
                    "alert.krs.class"
                }
                Some(w) if w.sks.is_some() && sks.is_some() && w.sks != *sks => "alert.krs.sks",
                _ if *approved == Some(true) => "alert.krs.courseApproved",
                _ => "alert.krs.unapproved",
            };
            Some((key.into(), vars))
        }
        KrsChange::Step { .. } => None,
    }
}

fn to_text(key: &str, vars: &[(&'static str, Value)]) -> AlertText {
    text(
        key,
        vars.iter()
            .map(|(name, value)| {
                let value = match value {
                    Value::Number(n) => V::N(n.as_f64().unwrap_or(f64::NAN)),
                    Value::String(s) => V::S(s.clone()),
                    other => V::S(other.to_string()),
                };
                (*name, value)
            })
            .collect(),
    )
}

pub fn krs_changed(change: &Change<'_>, _ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "six.krs" {
        return Vec::new();
    }
    let (Some(before), Some(plan)) = (
        change.previous.and_then(parse::<KrsPlan>),
        parse::<KrsPlan>(change.next),
    ) else {
        return Vec::new();
    };
    let changes = krs_changes(Some(&before), &plan);
    let body = match plan.sks {
        None => text(
            "alert.krs.bodyCourses",
            vec![("count", plan.courses.len().into())],
        ),
        Some(sks) => text(
            "alert.krs.body",
            vec![("count", plan.courses.len().into()), ("sks", sks.into())],
        ),
    };
    let stepped = changes.iter().any(|c| {
        matches!(
            c,
            KrsChange::Step {
                kind: "approved",
                ..
            }
        )
    });
    let mut drafts = Vec::new();
    let draft = |id: String, title: AlertText, body: AlertText| AlertDraft {
        id,
        kind: AlertKind::Krs,
        source: SourceId::Six,
        title,
        body: Some(body),
        target: krs_target(),
        check_in: None,
        urgent: None,
    };
    for c in &changes {
        if let KrsChange::Step { kind, round, at } = c {
            if *kind == "approved" || *kind == "legalized" {
                let key = match (*kind, *round) {
                    ("approved", "plan") => "alert.krs.approved",
                    ("approved", _) => "alert.krs.changeApproved",
                    (_, "plan") => "alert.krs.official",
                    _ => "alert.krs.changeOfficial",
                };
                let at = at.map_or("null".to_string(), number_to_string);
                drafts.push(draft(
                    format!("krs.{kind}:{}:{round}:{at}", plan.term),
                    bare(key),
                    body.clone(),
                ));
            }
            continue;
        }
        // The advisor approving the plan approves its courses too: said once, by the step.
        if let KrsChange::Changed {
            code,
            class_no,
            approved: Some(true),
            ..
        } = c
            && stepped
            && before
                .courses
                .iter()
                .find(|x| x.code == *code)
                .map(|x| &x.class_no)
                == Some(class_no)
        {
            continue;
        }
        let Some((key, vars)) = course_text(c, &before) else {
            continue;
        };
        let json: Map<String, Value> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let code = match c {
            KrsChange::Added { code }
            | KrsChange::Removed { code }
            | KrsChange::Changed { code, .. } => code.clone(),
            KrsChange::Step { .. } => String::new(),
        };
        drafts.push(draft(
            format!(
                "krs.course:{}:{key}:{}",
                plan.term,
                stringify(&Value::Object(json))
            ),
            text("alert.krs.changed", vec![("course", code.into())]),
            to_text(&key, &vars),
        ));
    }
    drafts
}

// ------------------------------------------------------------ bills

fn bill_target() -> Route {
    Route::Plan {
        tab: Some("bills".into()),
    }
}

fn owed(bill: &Bill) -> bool {
    matches!(bill.status, BillStatus::Unpaid | BillStatus::PartlyPaid)
}

fn left_text(bill: &Bill) -> String {
    rupiah((bill.amount.unwrap_or(0.0) - bill.paid.unwrap_or(0.0)).max(0.0))
}

pub fn new_bill(change: &Change<'_>, _ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "six.bills" {
        return Vec::new();
    }
    let (Some(previous), Some(next)) = (
        change.previous.and_then(parse::<Vec<Bill>>),
        parse::<Vec<Bill>>(change.next),
    ) else {
        return Vec::new();
    };
    // A Map by term: the last bill of a term listed twice.
    let was = |term: &str| previous.iter().rfind(|b| b.term == term);
    next.iter()
        .filter(|bill| {
            owed(bill) && was(&bill.term).is_none_or(|w| w.status == BillStatus::NotBilled)
        })
        .map(|bill| {
            let amount = bill.amount.map_or("null".to_string(), number_to_string);
            AlertDraft {
                id: format!("bill.new:{}:{amount}", bill.term),
                kind: AlertKind::Bill,
                source: SourceId::Six,
                title: text("alert.bill.new", term_vars(&bill.term)),
                body: Some(match bill.next_due_at {
                    Some(due) => {
                        let mut vars = vec![("amount", left_text(bill).into())];
                        vars.extend(day_vars(&wib_day(due)));
                        text("alert.bill.newBody", vars)
                    }
                    None => text(
                        "alert.bill.newNoDate",
                        vec![("amount", left_text(bill).into())],
                    ),
                }),
                target: bill_target(),
                check_in: None,
                urgent: None,
            }
        })
        .collect()
}

pub fn bill_reminders(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let mut planned = Vec::new();
    for bill in ctx.data.bills().map_or(&[][..], Vec::as_slice) {
        let Some(due) = bill.next_due_at.filter(|_| owed(bill)) else {
            continue;
        };
        let day = wib_day(due);
        let body = || {
            let mut vars = vec![("amount", left_text(bill).into())];
            vars.extend(day_vars(&day));
            text("alert.bill.body", vars)
        };
        let due_text = number_to_string(due);
        let one = |id: &str, title: &str, at: f64, until: f64| PlannedAlert {
            draft: AlertDraft {
                id: format!("{id}:{}:{due_text}", bill.term),
                kind: AlertKind::Bill,
                source: SourceId::Six,
                title: bare(title),
                body: Some(body()),
                target: bill_target(),
                check_in: None,
                urgent: None,
            },
            at,
            until,
        };
        planned.push(one(
            "bill.due7",
            "alert.bill.week",
            wib_morning(&day, -7.0),
            wib_morning(&day, -1.0),
        ));
        planned.push(one(
            "bill.due1",
            "alert.bill.day",
            wib_morning(&day, -1.0),
            due,
        ));
        planned.push(one(
            "bill.overdue",
            "alert.bill.overdue",
            due + 1.0,
            due + 7.0 * DAY,
        ));
    }
    planned
}

// ------------------------------------------------------------ ITB's calendar

/// The calendar's dates that need the Student, given what SIX says is already done (`calendarReminders`).
pub fn academic_calendar(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let krs = ctx.data.krs();
    let bills = ctx.data.bills();
    let mut planned = Vec::new();
    for event in ctx.data.calendar().map_or(&[][..], |c| c.events.as_slice()) {
        let Some(term) = event
            .term
            .as_deref()
            .filter(|t| !t.is_empty() && !t.ends_with("-3"))
        else {
            continue;
        };
        let plan = krs.filter(|k| k.term == term);
        let id = |what: &str| {
            format!(
                "academic.{what}:{}:{}:{}",
                event.id, event.first_day, event.last_day
            )
        };
        let one = |what: &str, title: &str, body: &str, at: f64| PlannedAlert {
            draft: AlertDraft {
                id: id(what),
                kind: AlertKind::Academic,
                source: SourceId::Itb,
                title: bare(title),
                body: Some(text(body, day_vars(&event.last_day))),
                target: Route::Plan {
                    tab: Some("deadlines".into()),
                },
                check_in: None,
                urgent: None,
            },
            at,
            until: event.end,
        };
        let mut window = |open: &str, closes: &str, body: &str| {
            planned.push(one("open", open, body, wib_morning(&event.first_day, 0.0)));
            if event.last_day > event.first_day {
                planned.push(one(
                    "closes",
                    closes,
                    body,
                    wib_morning(&event.last_day, -1.0),
                ));
            }
        };
        match event.kind {
            CalendarKind::Drs => {
                if plan.is_none_or(|p| p.state == KrsState::NotSent) {
                    window(
                        "alert.academic.drsOpen",
                        "alert.academic.drsCloses",
                        "alert.academic.drsBody",
                    );
                }
            }
            CalendarKind::Urs => {
                let sent = plan
                    .and_then(|p| p.change.as_ref())
                    .is_some_and(|c| step_done(c, KrsStepsUndatedItem::SentAt));
                if !sent {
                    window(
                        "alert.academic.ursOpen",
                        "alert.academic.ursCloses",
                        "alert.academic.ursBody",
                    );
                }
            }
            CalendarKind::UktDeadline => {
                let paid = bills
                    .and_then(|b| b.iter().find(|b| b.term == term))
                    .is_some_and(|b| b.status == BillStatus::Paid);
                if !paid {
                    planned.push(one(
                        "ukt",
                        "alert.academic.ukt",
                        "alert.academic.uktBody",
                        wib_morning(&event.first_day, -1.0),
                    ));
                }
            }
            CalendarKind::Questionnaire => planned.push(one(
                "questionnaire",
                "alert.academic.questionnaire",
                "alert.academic.questionnaireBody",
                wib_morning(&event.first_day, 0.0),
            )),
            _ => {}
        }
    }
    planned
}
