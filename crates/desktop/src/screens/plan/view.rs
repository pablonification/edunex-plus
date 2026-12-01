//! Rencana studi's view model (`src/app/screens/plan.tsx`, `plan/**`): its tabs, the KRS (the plan's one honest
//! status and next step, its courses and clashes, the steps of each round), UKT (each term's bill) and ITB's
//! academic calendar (what each deadline means for this Student), from `edunex_core::academic`. Toolkit-free.

use crate::screens::home::view::facts_label;
use crate::screens::presence::labels::Tone;
use crate::vm::{self, ColorId, Lang};
use edunex_core::academic::{
    BillUrgency, DeadlineFacts, KrsStage, KrsStepKey, When, academic_deadlines, bill_left,
    bill_urgency, current_term, krs_overlaps, krs_stage, krs_timeline, next_krs_window, rupiah,
};
use edunex_core::format::Format;
use edunex_core::models::{
    AcademicCalendar, Bill, BillStatus, CalendarKind, ClassSession, KrsPlan, Progress,
};
use edunex_core::strings::{Var, translate};

pub const TABS: [&str; 5] = ["planner", "curriculum", "krs", "bills", "deadlines"];

#[derive(Clone, Debug, PartialEq)]
pub struct KrsCourseRow {
    pub code: String,
    pub color: Option<ColorId>,
    pub name: String,
    pub sks: String,
    pub clash: Option<String>,
    pub note: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepRow {
    pub label: String,
    pub when: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Krs {
    pub tone: Tone,
    pub title: String,
    pub overlap: Option<String>,
    pub hint: String,
    pub advisor: Option<String>,
    pub window: Option<String>,
    pub to_schedule: Option<String>,
    pub courses_title: String,
    pub sks: String,
    /// The SKS bar, 0–1, and over the maximum.
    pub share: f32,
    pub over: bool,
    pub courses: Vec<KrsCourseRow>,
    pub same_class: Option<String>,
    pub rounds: Vec<(String, Vec<StepRow>)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BillRow {
    pub term: String,
    pub amount: String,
    pub status: String,
    pub tone: Tone,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeadlineRow {
    pub date: String,
    pub title: String,
    pub meaning: String,
    pub tone: Tone,
    pub when: Option<String>,
    pub past: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub title: String,
    pub tabs: Vec<String>,
    pub tab: usize,
    /// SIX isn't connected: what the tab needs, and the way in.
    pub need_six: Option<(String, String, String)>,
    pub krs: Option<Krs>,
    pub krs_empty: Option<String>,
    pub bills: Vec<BillRow>,
    pub bills_note: String,
    pub bills_empty: Option<String>,
    pub deadlines: Vec<DeadlineRow>,
    pub deadlines_empty: Option<String>,
}

struct Ctx {
    lang: Lang,
    f: Format,
    now: f64,
}

impl Ctx {
    fn t(&self, key: &str) -> String {
        asked(key);
        translate(self.lang, key, &[])
    }
    fn tv(&self, key: &str, vars: &[(&str, Var)]) -> String {
        asked(key);
        translate(self.lang, key, vars)
    }
    fn day_iso(&self, day: &str) -> String {
        self.f
            .day_month(edunex_core::wib::day_start(day) + 12.0 * 3_600_000.0)
    }
}

#[cfg(test)]
thread_local! {
    pub static ASKED: std::cell::RefCell<std::collections::BTreeSet<String>> = Default::default();
}
#[cfg(test)]
fn asked(key: &str) {
    ASKED.with(|a| a.borrow_mut().insert(key.to_string()));
}
#[cfg(not(test))]
fn asked(_: &str) {}

fn s(text: impl Into<String>) -> Var {
    Var::Str(text.into())
}
fn n(value: f64) -> Var {
    Var::Num(value)
}

pub fn plan(data: &vm::Data, lang: Lang, tab: &str) -> Plan {
    let c = Ctx {
        lang,
        f: data.format(lang),
        now: data.now as f64,
    };
    let tab = TABS.iter().position(|t| *t == tab).unwrap_or(0);
    let krs: Option<KrsPlan> = data.typed("six.krs");
    let bills: Option<Vec<Bill>> = data.typed("six.bills");
    let calendar: Option<AcademicCalendar> = data.typed("itb.calendar");
    let schedule: Vec<ClassSession> = data.typed("six.schedule").unwrap_or_default();
    let progress: Option<Progress> = data.typed("six.progress");
    let six_out = data.source_state("six") == "signed-out";
    let need_six = match TABS[tab] {
        "krs" if krs.is_none() && six_out => Some((
            c.t("krs.needSix"),
            c.t("krs.needSixBody"),
            c.t("plan.signInSix"),
        )),
        "bills" if bills.is_none() && six_out => Some((
            c.t("bills.needSix"),
            c.t("bills.needSixBody"),
            c.t("plan.signInSix"),
        )),
        _ => None,
    };
    let student_term = data.dataset("six.student")["term"]
        .as_str()
        .map(str::to_string);
    let term = current_term(
        krs.as_ref()
            .map(|k| k.term.as_str())
            .or(student_term.as_deref()),
        calendar.as_ref(),
        c.now,
    );
    let (upcoming, past) = academic_deadlines(&DeadlineFacts {
        calendar: calendar.as_ref(),
        term: term.as_deref(),
        now: c.now,
        krs: krs.as_ref(),
        bills: bills.as_deref(),
        progress: progress.as_ref(),
    });
    let deadlines: Vec<DeadlineRow> = upcoming
        .iter()
        .chain(past.iter())
        .map(|d| {
            let e = &d.event;
            let date = if e.first_day == e.last_day {
                c.day_iso(&e.first_day)
            } else {
                format!("{} – {}", c.day_iso(&e.first_day), c.day_iso(&e.last_day))
            };
            let kind = serde_json::to_value(e.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default();
            let meaning = d.meaning.as_ref();
            DeadlineRow {
                date,
                title: c.t(&format!("deadline.kind.{kind}")),
                meaning: meaning.map(|m| c.tv(m.key, &m.vars)).unwrap_or_default(),
                tone: match meaning {
                    Some(m) if m.warn => Tone::Warning,
                    Some(m) if m.done => Tone::Success,
                    _ => Tone::Muted,
                },
                when: match d.when {
                    When::Now => Some(c.t("deadlines.now")),
                    When::Past => Some(c.t("deadlines.past")),
                    When::Next => Some(c.f.from_now(e.start)),
                },
                past: d.when == When::Past,
            }
        })
        .collect();
    Plan {
        title: data.shell(lang).nav[5].label.clone(),
        tabs: TABS.iter().map(|t| c.t(&format!("plan.tab.{t}"))).collect(),
        tab,
        need_six,
        krs_empty: krs.is_none().then(|| c.t("krs.empty")),
        krs: krs
            .as_ref()
            .map(|k| krs_view(&c, data, k, &schedule, calendar.as_ref())),
        bills_note: c.t("bills.viewOnly"),
        bills_empty: bills
            .as_ref()
            .is_none_or(Vec::is_empty)
            .then(|| c.t("bills.empty")),
        bills: bills.iter().flatten().map(|b| bill_row(&c, b)).collect(),
        deadlines_empty: deadlines.is_empty().then(|| c.t("deadlines.empty")),
        deadlines,
    }
}

fn krs_view(
    c: &Ctx,
    data: &vm::Data,
    plan: &KrsPlan,
    schedule: &[ClassSession],
    calendar: Option<&AcademicCalendar>,
) -> Krs {
    let codes: Vec<String> = plan.courses.iter().map(|k| k.code.clone()).collect();
    let overlaps = krs_overlaps(&codes, schedule, c.now);
    let upcoming: Vec<_> = overlaps.iter().filter(|o| o.upcoming).collect();
    let stage = krs_stage(plan);
    let clash = !upcoming.is_empty() && matches!(stage, KrsStage::Done | KrsStage::Official);
    let stage_key = match stage {
        KrsStage::Send => "send",
        KrsStage::Advisor => "advisor",
        KrsStage::Ukt => "ukt",
        KrsStage::Official => "official",
        KrsStage::Done => "done",
    };
    let title = if clash {
        c.tv(
            if stage == KrsStage::Done {
                "krs.stage.clash"
            } else {
                "krs.stage.clashApproved"
            },
            &[("count", n(upcoming.len() as f64))],
        )
    } else {
        c.t(&format!("krs.stage.{stage_key}"))
    };
    let window = next_krs_window(plan, calendar, c.now);
    let overlap = upcoming.first().filter(|_| clash).map(|o| {
        let when = format!(
            "{} {}, {}",
            c.f.weekday_short(o.start),
            c.f.day_month(o.start),
            c.f.time_range(o.start, o.end)
        );
        c.tv(
            "krs.overlap",
            &[
                ("a", s(o.codes.0.clone())),
                ("b", s(o.codes.1.clone())),
                ("when", s(when)),
                ("count", n(o.count as f64)),
            ],
        )
    });
    let hint = if clash {
        match window {
            Some((CalendarKind::Urs, e, _)) => c.tv(
                "krs.clash.nextUrs",
                &[(
                    "range",
                    s(format!(
                        "{}–{}",
                        c.day_iso(&e.first_day),
                        c.day_iso(&e.last_day)
                    )),
                )],
            ),
            _ => c.t("krs.clash.next"),
        }
    } else {
        c.t(&format!("krs.stage.{stage_key}.hint"))
    };
    let window_line = window.filter(|_| !clash).map(|(kind, e, open)| {
        let kind = if kind == CalendarKind::Drs {
            "drs"
        } else {
            "urs"
        };
        if open {
            c.tv(
                &format!("krs.window.{kind}.open"),
                &[("date", s(c.day_iso(&e.last_day)))],
            )
        } else {
            c.tv(
                &format!("krs.window.{kind}.next"),
                &[(
                    "range",
                    s(format!(
                        "{} – {}",
                        c.day_iso(&e.first_day),
                        c.day_iso(&e.last_day)
                    )),
                )],
            )
        }
    });
    let sks = match (plan.sks, plan.max_sks) {
        (Some(sks), Some(max)) => c.tv("krs.sksOfMax", &[("sks", n(sks)), ("max", n(max))]),
        (Some(sks), None) => c.tv("krs.sks", &[("sks", n(sks))]),
        _ => String::new(),
    };
    let classes: Vec<&str> = plan
        .courses
        .iter()
        .filter_map(|k| k.class_no.as_deref())
        .collect();
    let same = classes.len() == plan.courses.len()
        && !classes.is_empty()
        && classes.iter().all(|k| *k == classes[0]);
    let courses = plan
        .courses
        .iter()
        .map(|k| {
            let with: Vec<&str> = overlaps
                .iter()
                .filter_map(|o| {
                    if o.codes.0 == k.code {
                        Some(o.codes.1.as_str())
                    } else if o.codes.1 == k.code {
                        Some(o.codes.0.as_str())
                    } else {
                        None
                    }
                })
                .collect();
            KrsCourseRow {
                code: k.code.clone(),
                color: data.course_color_of(&k.code),
                name: data
                    .term_courses()
                    .iter()
                    .find(|t| t.code == k.code)
                    .map_or_else(|| k.name.clone(), |t| t.name.clone()),
                sks: k
                    .sks
                    .map(|v| edunex_core::json::number_to_string(v))
                    .unwrap_or_default(),
                clash: (!with.is_empty())
                    .then(|| c.tv("krs.clashWith", &[("code", s(with.join(", ")))])),
                note: if k.approved == Some(false) {
                    Some(c.t("krs.notApproved"))
                } else if !same {
                    k.class_no
                        .as_ref()
                        .map(|no| c.tv("krs.class", &[("classNo", s(no.clone()))]))
                } else {
                    None
                },
            }
        })
        .collect();
    let (plan_steps, change) = krs_timeline(plan);
    let steps = |list: Vec<edunex_core::academic::KrsStep>| -> Vec<StepRow> {
        list.into_iter()
            .map(|step| StepRow {
                label: c.t(&format!("krs.step.{}", step.key.key())),
                when: if step.key == KrsStepKey::Ukt {
                    if step.done {
                        step.amount.map_or_else(|| c.t("bills.status.paid"), rupiah)
                    } else {
                        c.t("krs.step.uktUnpaid")
                    }
                } else {
                    match step.at {
                        Some(at) => c.f.day_month(at),
                        None if step.done => String::new(),
                        None => c.t("krs.step.notYet"),
                    }
                },
                done: step.done,
            })
            .collect()
    };
    let mut rounds = vec![(c.t("krs.round.plan"), steps(plan_steps))];
    if let Some(change) = change {
        rounds.push((c.t("krs.round.change"), steps(change)));
    }
    Krs {
        tone: match (clash, stage) {
            (true, _) => Tone::Warning,
            (_, KrsStage::Send | KrsStage::Ukt) => Tone::Warning,
            (_, KrsStage::Done) => Tone::Success,
            _ => Tone::Plain,
        },
        title,
        overlap,
        hint,
        advisor: plan
            .advisor
            .as_ref()
            .map(|a| c.tv("krs.advisor", &[("name", s(a.clone()))])),
        window: window_line,
        to_schedule: clash.then(|| c.t("krs.toSchedule")),
        courses_title: c.t("krs.courses"),
        sks,
        share: match (plan.sks, plan.max_sks) {
            (Some(sks), Some(max)) if max > 0.0 => (sks / max).min(1.0) as f32,
            _ => 0.0,
        },
        over: matches!((plan.sks, plan.max_sks), (Some(sks), Some(max)) if sks > max),
        courses,
        same_class: same.then(|| c.tv("krs.sameClass", &[("classNo", s(classes[0]))])),
        rounds,
    }
}

fn bill_row(c: &Ctx, bill: &Bill) -> BillRow {
    let urgency = bill_urgency(bill, c.now);
    let status_key = match (urgency, bill.status) {
        (BillUrgency::Overdue, _) => "bills.status.overdue",
        (_, BillStatus::Paid) => "bills.status.paid",
        (_, BillStatus::NotBilled) => "bills.status.not-billed",
        (_, BillStatus::Unknown) => "bills.status.unknown",
        (_, BillStatus::PartlyPaid) => "bills.status.partly-paid",
        (_, BillStatus::Unpaid) => "bills.status.unpaid",
    };
    let (n_term, years) = edunex_core::academic::term_vars(&bill.term);
    let detail = match urgency {
        BillUrgency::Paid | BillUrgency::NotBilled | BillUrgency::Unknown => String::new(),
        _ => facts_label(&[
            &c.tv("bills.left", &[("amount", s(rupiah(bill_left(bill))))]),
            &bill
                .next_due_at
                .map(|d| c.tv("bills.nextDue", &[("date", s(c.f.day_month(d - 1.0)))]))
                .unwrap_or_default(),
        ]),
    };
    BillRow {
        term: c.tv("term.label", &[("n", s(n_term)), ("years", s(years))]),
        amount: bill.amount.map(rupiah).unwrap_or_default(),
        status: c.t(status_key),
        tone: match urgency {
            BillUrgency::Paid => Tone::Success,
            BillUrgency::Overdue => Tone::Danger,
            BillUrgency::Soon => Tone::Warning,
            _ => Tone::Muted,
        },
        detail,
    }
}
