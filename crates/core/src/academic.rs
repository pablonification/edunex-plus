//! KRS, UKT and ITB's academic deadlines (`src/core/academic.ts`): what each means for the Student. Rencana studi's
//! tabs, Beranda's "Perlu perhatianmu" and the sidebar's count reason with these, so they always agree. View only:
//! nothing here changes a KRS or pays a bill.

use crate::intl;
use crate::js::{locale_compare, sort_by};
use crate::models::{
    AcademicCalendar, Bill, BillStatus, CalendarEvent, CalendarKind, ClassSession, KrsPlan,
    KrsState, KrsSteps, KrsStepsUndatedItem, Progress,
};
use crate::strings::{Lang, Var};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

const HOUR: f64 = 3_600_000.0;
pub const DAY: f64 = 24.0 * HOUR;

fn cmp(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

/// Rupiah as Indonesians write it in both languages: "Rp5.400.000".
pub fn rupiah(amount: f64) -> String {
    format!("Rp{}", intl::number(Lang::Id, amount, 0, 0))
}

// ------------------------------------------------------------ terms

static TERM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d{4})-([123])$").expect("term"));

/// The regular term after this one: 2026-1 → 2026-2, 2026-2 (or the short 2026-3) → 2027-1.
pub fn next_term(term: &str) -> String {
    let Some(m) = TERM.captures(term) else {
        return term.to_string();
    };
    let year: i64 = m[1].parse().unwrap_or_default();
    if &m[2] == "1" {
        format!("{year}-2")
    } else {
        format!("{}-1", year + 1)
    }
}

/// "Semester {n} {years}" placeholders for a term code: ("1", "2026/2027").
pub fn term_vars(term: &str) -> (String, String) {
    let year: i64 = term
        .get(0..4)
        .and_then(|y| y.parse().ok())
        .unwrap_or_default();
    (
        term.get(5..).unwrap_or_default().to_string(),
        format!("{year}/{}", year + 1),
    )
}

/// The term the Student is in: SIX's own when known, else the first regular term whose final exams haven't ended.
pub fn current_term(
    known: Option<&str>,
    calendar: Option<&AcademicCalendar>,
    now: f64,
) -> Option<String> {
    if let Some(known) = known.filter(|k| !k.is_empty()) {
        return Some(known.to_string());
    }
    let today = crate::wib::wib_day(now);
    calendar?
        .events
        .iter()
        .find(|e| {
            e.kind == CalendarKind::Uas
                && e.term.as_deref().is_some_and(|t| !t.ends_with("-3"))
                && e.last_day >= today
        })
        .and_then(|e| e.term.clone())
}

// ------------------------------------------------------------ KRS

/// A KRS step is done when SIX dates it, or says it's done without a date the app can read.
pub fn step_done(steps: &KrsSteps, step: KrsStepsUndatedItem) -> bool {
    let at = match step {
        KrsStepsUndatedItem::SentAt => steps.sent_at,
        KrsStepsUndatedItem::ApprovedAt => steps.approved_at,
        KrsStepsUndatedItem::LegalizedAt => steps.legalized_at,
    };
    at.is_some() || steps.undated.as_ref().is_some_and(|u| u.contains(&step))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KrsStepKey {
    Sent,
    Approved,
    Ukt,
    Official,
}

impl KrsStepKey {
    pub fn key(self) -> &'static str {
        match self {
            KrsStepKey::Sent => "sent",
            KrsStepKey::Approved => "approved",
            KrsStepKey::Ukt => "ukt",
            KrsStepKey::Official => "official",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct KrsStep {
    pub key: KrsStepKey,
    /// When it happened; None while it hasn't, when SIX writes it unreadably, and for the UKT step.
    pub at: Option<f64>,
    pub done: bool,
    /// The UKT step's amount, when SIX shows it.
    pub amount: Option<f64>,
}

/// The plan round's steps in SIX's order, and the change round's (URS) when there is one.
pub fn krs_timeline(plan: &KrsPlan) -> (Vec<KrsStep>, Option<Vec<KrsStep>>) {
    use KrsStepsUndatedItem as U;
    let step = |steps: &KrsSteps, key, at: U| KrsStep {
        key,
        at: match at {
            U::SentAt => steps.sent_at,
            U::ApprovedAt => steps.approved_at,
            U::LegalizedAt => steps.legalized_at,
        },
        done: step_done(steps, at),
        amount: None,
    };
    let mut steps = vec![
        step(&plan.plan, KrsStepKey::Sent, U::SentAt),
        step(&plan.plan, KrsStepKey::Approved, U::ApprovedAt),
    ];
    if let Some(ukt) = &plan.ukt {
        steps.push(KrsStep {
            key: KrsStepKey::Ukt,
            at: None,
            done: ukt.paid,
            amount: ukt.amount,
        });
    }
    steps.push(step(&plan.plan, KrsStepKey::Official, U::LegalizedAt));
    let change = plan.change.as_ref().map(|c| {
        vec![
            step(c, KrsStepKey::Sent, U::SentAt),
            step(c, KrsStepKey::Approved, U::ApprovedAt),
            step(c, KrsStepKey::Official, U::LegalizedAt),
        ]
    });
    (steps, change)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KrsStage {
    Send,
    Advisor,
    Ukt,
    Official,
    Done,
}

/// What the plan's state asks of the Student.
pub fn krs_stage(plan: &KrsPlan) -> KrsStage {
    match plan.state {
        KrsState::NotSent => KrsStage::Send,
        KrsState::Sent => KrsStage::Advisor,
        KrsState::Approved => {
            if plan.ukt.as_ref().is_some_and(|u| !u.paid) {
                KrsStage::Ukt
            } else {
                KrsStage::Official
            }
        }
        KrsState::Official => KrsStage::Done,
    }
}

/// The DRS and URS windows for a term on ITB's calendar.
pub fn krs_windows<'a>(
    calendar: Option<&'a AcademicCalendar>,
    term: &str,
) -> (Option<&'a CalendarEvent>, Option<&'a CalendarEvent>) {
    let of = |kind| {
        calendar.and_then(|c| {
            c.events
                .iter()
                .find(|e| e.kind == kind && e.term.as_deref() == Some(term))
        })
    };
    (of(CalendarKind::Drs), of(CalendarKind::Urs))
}

/// The next window for this KRS that hasn't closed: the DRS while it isn't sent, then the URS. (kind, event, open)
pub fn next_krs_window<'a>(
    plan: &KrsPlan,
    calendar: Option<&'a AcademicCalendar>,
    now: f64,
) -> Option<(CalendarKind, &'a CalendarEvent, bool)> {
    let (drs, urs) = krs_windows(calendar, &plan.term);
    let drs = if plan.state == KrsState::NotSent {
        drs
    } else {
        None
    };
    [(CalendarKind::Drs, drs), (CalendarKind::Urs, urs)]
        .into_iter()
        .find_map(|(kind, e)| e.filter(|e| e.end > now).map(|e| (kind, e, e.start <= now)))
}

/// The Student has a KRS step to take now: nothing sent while the DRS window hasn't closed.
pub fn krs_needs_student(
    plan: Option<&KrsPlan>,
    calendar: Option<&AcademicCalendar>,
    now: f64,
) -> bool {
    let Some(plan) = plan.filter(|p| p.state == KrsState::NotSent) else {
        return false;
    };
    krs_windows(calendar, &plan.term)
        .0
        .is_none_or(|drs| drs.end > now)
}

/// Two KRS courses whose classes overlap on SIX's timetable.
#[derive(Debug, Clone, PartialEq)]
pub struct KrsOverlap {
    /// Sorted course codes.
    pub codes: (String, String),
    pub count: usize,
    /// The overlapping stretch of the next collision still to come, or of the last one.
    pub start: f64,
    pub end: f64,
    pub upcoming: bool,
}

/// Two course codes, sorted.
type Pair = (String, String);

/// Overlapping classes between the plan's courses, worst (most collisions) first.
pub fn krs_overlaps(codes: &[String], schedule: &[ClassSession], now: f64) -> Vec<KrsOverlap> {
    let wanted: HashSet<&str> = codes.iter().map(String::as_str).collect();
    let mut sessions: Vec<&ClassSession> = schedule
        .iter()
        .filter(|s| wanted.contains(s.course_code.as_str()) && s.end > s.start)
        .collect();
    sort_by(&mut sessions, &|a: &&ClassSession, b: &&ClassSession| {
        cmp(a.start, b.start)
    });
    // In the order each pair was first met, as a Map keeps it.
    let mut pairs: Vec<(Pair, Vec<(f64, f64)>)> = Vec::new();
    for (i, a) in sessions.iter().enumerate() {
        for b in sessions[i + 1..].iter().take_while(|b| b.start < a.end) {
            if b.course_code == a.course_code {
                continue;
            }
            let mut pair = [a.course_code.clone(), b.course_code.clone()];
            pair.sort();
            let [x, y] = pair;
            let hit = (a.start.max(b.start), a.end.min(b.end));
            match pairs.iter_mut().find(|(k, _)| k.0 == x && k.1 == y) {
                Some((_, hits)) => hits.push(hit),
                None => pairs.push(((x, y), vec![hit])),
            }
        }
    }
    let mut out: Vec<KrsOverlap> = pairs
        .into_iter()
        .map(|(codes, hits)| {
            let next = hits.iter().find(|h| h.1 > now).copied();
            let shown = next.unwrap_or(*hits.last().expect("a pair has a hit"));
            KrsOverlap {
                codes,
                count: hits.len(),
                start: shown.0,
                end: shown.1,
                upcoming: next.is_some(),
            }
        })
        .collect();
    sort_by(&mut out, &|a: &KrsOverlap, b: &KrsOverlap| {
        b.count.cmp(&a.count).then(cmp(a.start, b.start))
    });
    out
}

// ------------------------------------------------------------ bills

/// A week before the deadline counts as soon.
pub const BILL_SOON: f64 = 7.0 * DAY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BillUrgency {
    Paid,
    NotBilled,
    Unknown,
    Overdue,
    Soon,
    Due,
    NoDate,
}

pub fn bill_urgency(bill: &Bill, now: f64) -> BillUrgency {
    match bill.status {
        BillStatus::Paid => return BillUrgency::Paid,
        BillStatus::NotBilled => return BillUrgency::NotBilled,
        BillStatus::Unknown => return BillUrgency::Unknown,
        _ => {}
    }
    match bill.next_due_at {
        None => BillUrgency::NoDate,
        Some(at) if at < now => BillUrgency::Overdue,
        Some(at) if at - now <= BILL_SOON => BillUrgency::Soon,
        Some(_) => BillUrgency::Due,
    }
}

pub fn bill_needs_student(bill: &Bill, now: f64) -> bool {
    matches!(
        bill_urgency(bill, now),
        BillUrgency::Overdue | BillUrgency::Soon
    )
}

/// What is still to pay on a bill.
pub fn bill_left(bill: &Bill) -> f64 {
    (bill.amount.unwrap_or(0.0) - bill.paid.unwrap_or(0.0)).max(0.0)
}

/// ITB's UKT deadline for a term.
pub fn ukt_deadline<'a>(
    calendar: Option<&'a AcademicCalendar>,
    term: &str,
) -> Option<&'a CalendarEvent> {
    calendar?
        .events
        .iter()
        .find(|e| e.kind == CalendarKind::UktDeadline && e.term.as_deref() == Some(term))
}

// ------------------------------------------------------------ ITB's academic deadlines

pub const DEADLINE_KINDS: [CalendarKind; 11] = [
    CalendarKind::Drs,
    CalendarKind::Urs,
    CalendarKind::UktDeadline,
    CalendarKind::LectureStart,
    CalendarKind::Uts,
    CalendarKind::Questionnaire,
    CalendarKind::LectureEnd,
    CalendarKind::Uas,
    CalendarKind::GradeDeadline,
    CalendarKind::GradeChangeDeadline,
    CalendarKind::ProgressCheck,
];

/// SKS ITB expects passed by the end of each study year.
pub const PROGRESS_SKS: [f64; 5] = [24.0, 48.0, 72.0, 96.0, 120.0];

/// At a check on `day`, the study years completed since `entry_term`, and the SKS expected by then.
pub fn progress_target(entry_term: Option<&str>, day: &str) -> Option<(usize, f64)> {
    let entry: i64 = entry_term?.get(0..4)?.parse().ok()?;
    let year: i64 = day.get(0..4)?.parse().ok()?;
    let month: i64 = day.get(5..7)?.parse().ok()?;
    let completed = (if month >= 8 { year } else { year - 1 }) - entry;
    if !(1..=PROGRESS_SKS.len() as i64).contains(&completed) {
        return None;
    }
    Some((completed as usize, PROGRESS_SKS[completed as usize - 1]))
}

/// What one calendar event means for this Student: a catalog key and its placeholders.
#[derive(Debug, Clone, PartialEq)]
pub struct Meaning {
    pub key: &'static str,
    pub vars: Vec<(&'static str, Var)>,
    /// Already done by the Student: said calmly.
    pub done: bool,
    /// Needs the Student, or isn't on track: said plainly.
    pub warn: bool,
}

fn meaning(key: &'static str) -> Meaning {
    Meaning {
        key,
        vars: Vec::new(),
        done: false,
        warn: false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Past,
    Now,
    Next,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Ta,
    NonTa,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Deadline {
    pub event: CalendarEvent,
    pub variant: Option<Variant>,
    pub meaning: Option<Meaning>,
    pub when: When,
}

#[derive(Debug, Clone, Default)]
pub struct DeadlineFacts<'a> {
    pub calendar: Option<&'a AcademicCalendar>,
    pub term: Option<&'a str>,
    pub now: f64,
    pub krs: Option<&'a KrsPlan>,
    pub bills: Option<&'a [Bill]>,
    pub progress: Option<&'a Progress>,
}

pub fn deadline_meaning(event: &CalendarEvent, facts: &DeadlineFacts<'_>) -> Option<Meaning> {
    let plan = facts
        .krs
        .filter(|k| Some(k.term.as_str()) == event.term.as_deref());
    Some(match event.kind {
        CalendarKind::Drs => {
            if plan.is_some_and(|p| p.state != KrsState::NotSent) {
                Meaning {
                    done: true,
                    ..meaning("deadline.drs.sent")
                }
            } else {
                meaning("deadline.drs")
            }
        }
        CalendarKind::Urs => {
            if plan
                .and_then(|p| p.change.as_ref())
                .is_some_and(|c| step_done(c, KrsStepsUndatedItem::SentAt))
            {
                Meaning {
                    done: true,
                    ..meaning("deadline.urs.changed")
                }
            } else {
                meaning("deadline.urs")
            }
        }
        CalendarKind::UktDeadline => {
            let bill = facts.bills.and_then(|b| {
                b.iter()
                    .find(|b| Some(b.term.as_str()) == event.term.as_deref())
            });
            match bill.map(|b| b.status) {
                Some(BillStatus::Paid) => Meaning {
                    done: true,
                    ..meaning("deadline.ukt.paid")
                },
                Some(BillStatus::Unpaid | BillStatus::PartlyPaid) => Meaning {
                    vars: vec![("amount", Var::Str(rupiah(bill_left(bill.expect("a bill")))))],
                    warn: true,
                    ..meaning("deadline.ukt.left")
                },
                _ => meaning("deadline.ukt"),
            }
        }
        CalendarKind::Questionnaire => meaning("deadline.questionnaire"),
        CalendarKind::Uts => meaning("deadline.uts"),
        CalendarKind::Uas => meaning("deadline.uas"),
        CalendarKind::LectureStart => meaning("deadline.lectureStart"),
        CalendarKind::LectureEnd => meaning("deadline.lectureEnd"),
        CalendarKind::GradeDeadline => meaning("deadline.grades"),
        CalendarKind::GradeChangeDeadline => meaning("deadline.gradeChange"),
        CalendarKind::ProgressCheck => {
            let target = progress_target(
                facts.progress.and_then(|p| p.entry_term.as_deref()),
                &event.first_day,
            );
            let passed = facts.progress.and_then(|p| p.sks_passed);
            let (Some((year, sks)), Some(passed)) = (target, passed) else {
                return Some(meaning("deadline.progress"));
            };
            let vars = vec![
                ("target", Var::Num(sks)),
                ("year", Var::Num(year as f64)),
                ("passed", Var::Num(passed)),
                ("missing", Var::Num(sks - passed)),
            ];
            if passed >= sks {
                Meaning {
                    vars,
                    done: true,
                    ..meaning("deadline.progress.ok")
                }
            } else {
                Meaning {
                    vars,
                    warn: true,
                    ..meaning("deadline.progress.short")
                }
            }
        }
        _ => return None,
    })
}

static TA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)TA/Tesis").expect("ta"));
static NON_TA: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(non|bukan)\s+TA").expect("non-ta"));
static COHORT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)angkatan (\d{4})").expect("cohort"));

fn variant_of(event: &CalendarEvent) -> Option<Variant> {
    if event.kind != CalendarKind::GradeChangeDeadline || !TA.is_match(&event.title) {
        return None;
    }
    Some(if NON_TA.is_match(&event.title) {
        Variant::NonTa
    } else {
        Variant::Ta
    })
}

fn when_of(event: &CalendarEvent, now: f64) -> When {
    if event.end <= now {
        When::Past
    } else if event.start <= now {
        When::Now
    } else {
        When::Next
    }
}

/// ITB's deadlines for this term and the next, with what each means: upcoming (soonest first), then past (latest
/// first). Progress checks belong to no term: the ones between the two terms' first and last dates count. A
/// deadline for another intake year shows only to that intake.
pub fn academic_deadlines(facts: &DeadlineFacts<'_>) -> (Vec<Deadline>, Vec<Deadline>) {
    let (Some(calendar), Some(term)) = (facts.calendar, facts.term) else {
        return (Vec::new(), Vec::new());
    };
    let next = next_term(term);
    let in_terms = |t: &str| t == term || t == next;
    let of_terms: Vec<&CalendarEvent> = calendar
        .events
        .iter()
        .filter(|e| e.term.as_deref().is_some_and(in_terms))
        .collect();
    if of_terms.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let from = of_terms
        .iter()
        .map(|e| e.start)
        .fold(f64::INFINITY, f64::min);
    let to = of_terms
        .iter()
        .map(|e| e.end)
        .fold(f64::NEG_INFINITY, f64::max);
    let intake = facts
        .progress
        .and_then(|p| p.entry_term.as_deref())
        .and_then(|t| t.get(0..4));
    let all: Vec<Deadline> = calendar
        .events
        .iter()
        .filter(|e| {
            if !DEADLINE_KINDS.contains(&e.kind) {
                return false;
            }
            let cohort = COHORT.captures(&e.title).map(|c| c[1].to_string());
            if let (Some(cohort), Some(intake)) = (&cohort, intake)
                && cohort != intake
            {
                return false;
            }
            match &e.term {
                None => e.kind == CalendarKind::ProgressCheck && e.start >= from && e.end <= to,
                Some(t) => in_terms(t),
            }
        })
        .map(|event| Deadline {
            event: event.clone(),
            variant: variant_of(event),
            meaning: deadline_meaning(event, facts),
            when: when_of(event, facts.now),
        })
        .collect();
    let (mut past, mut upcoming): (Vec<_>, Vec<_>) =
        all.into_iter().partition(|d| d.when == When::Past);
    sort_by(&mut upcoming, &|a: &Deadline, b: &Deadline| {
        cmp(a.event.start, b.event.start)
    });
    sort_by(&mut past, &|a: &Deadline, b: &Deadline| {
        cmp(b.event.start, a.event.start)
    });
    (upcoming, past)
}

// ------------------------------------------------------------ the full calendar

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CalendarGroup {
    Exams,
    Krs,
    Payment,
    Lectures,
    Holidays,
    Graduation,
    Other,
}

pub const CALENDAR_GROUPS: [CalendarGroup; 7] = [
    CalendarGroup::Exams,
    CalendarGroup::Krs,
    CalendarGroup::Payment,
    CalendarGroup::Lectures,
    CalendarGroup::Holidays,
    CalendarGroup::Graduation,
    CalendarGroup::Other,
];

impl CalendarGroup {
    pub fn key(self) -> &'static str {
        match self {
            CalendarGroup::Exams => "exams",
            CalendarGroup::Krs => "krs",
            CalendarGroup::Payment => "payment",
            CalendarGroup::Lectures => "lectures",
            CalendarGroup::Holidays => "holidays",
            CalendarGroup::Graduation => "graduation",
            CalendarGroup::Other => "other",
        }
    }
}

static OPENING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)pembukaan kelas").expect("opening"));

pub fn calendar_group(event: &CalendarEvent) -> CalendarGroup {
    use CalendarKind as K;
    match event.kind {
        K::Uts
        | K::Uas
        | K::Questionnaire
        | K::GradeDeadline
        | K::GradeChangeDeadline
        | K::ProgressCheck => CalendarGroup::Exams,
        K::Drs | K::Urs | K::Leave | K::StudyExtension => CalendarGroup::Krs,
        K::UktDeadline => CalendarGroup::Payment,
        K::LectureStart | K::LectureEnd => CalendarGroup::Lectures,
        K::Holiday => CalendarGroup::Holidays,
        K::Graduation => CalendarGroup::Graduation,
        _ if OPENING.is_match(&event.title) => CalendarGroup::Lectures,
        _ => CalendarGroup::Other,
    }
}

static REVISION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*\(\s*revisi(?:\s*-\s*(\d+))?\s*\)\s*$").expect("revision")
});

#[derive(Debug, Clone, PartialEq)]
pub struct CalendarEntry {
    pub event: CalendarEvent,
    /// ITB's title without its "(Revisi…)" mark.
    pub title: String,
    pub revised: bool,
    pub group: CalendarGroup,
    pub meaning: Option<Meaning>,
    pub when: When,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FullCalendar {
    /// ("2026-10", its entries), in time order.
    pub months: Vec<(String, Vec<CalendarEntry>)>,
    /// Events after merging revisions, before the chips and the search.
    pub total: usize,
    pub counts: BTreeMap<CalendarGroup, usize>,
}

/// A text's words, lowercased (ITB's titles carry no accents to fold).
fn words_of(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Every event of ITB's calendar, "(Revisi)" copies merged into the latest, narrowed by the chips (`groups`, empty
/// for all) and the search (`query`; `extra`: the words the screen has for an event), grouped by month.
pub fn full_calendar(
    facts: &DeadlineFacts<'_>,
    groups: &HashSet<CalendarGroup>,
    query: &str,
    extra: &dyn Fn(&CalendarEntry) -> String,
) -> FullCalendar {
    let events = facts.calendar.map_or(&[][..], |c| c.events.as_slice());
    let read: Vec<(&CalendarEvent, String, i64)> = events
        .iter()
        .map(|e| {
            let revision = REVISION.captures(&e.title).map_or(0, |m| {
                m.get(1).map_or(1, |n| n.as_str().parse().unwrap_or(1))
            });
            (
                e,
                REVISION.replace(&e.title, "").trim().to_string(),
                revision,
            )
        })
        .collect();
    let near = |a: &CalendarEvent, b: &CalendarEvent| (a.start - b.start).abs() <= 60.0 * DAY;
    let entries: Vec<CalendarEntry> = read
        .iter()
        .enumerate()
        .filter(|(i, x)| {
            !read
                .iter()
                .enumerate()
                .any(|(j, y)| j != *i && y.1 == x.1 && near(x.0, y.0) && y.2 > x.2)
        })
        .map(|(_, (event, title, revision))| CalendarEntry {
            event: (*event).clone(),
            title: title.clone(),
            revised: *revision > 0,
            group: calendar_group(event),
            meaning: deadline_meaning(event, facts),
            when: when_of(event, facts.now),
        })
        .collect();
    let mut counts: BTreeMap<CalendarGroup, usize> =
        CALENDAR_GROUPS.iter().map(|g| (*g, 0)).collect();
    for e in &entries {
        *counts.entry(e.group).or_default() += 1;
    }
    let words = words_of(query);
    let mut shown: Vec<&CalendarEntry> = entries
        .iter()
        .filter(|e| {
            if !groups.is_empty() && !groups.contains(&e.group) {
                return false;
            }
            if words.is_empty() {
                return true;
            }
            let text = words_of(&format!("{} {}", e.title, extra(e)));
            words.iter().all(|w| {
                text.iter().any(|x| {
                    if w.chars().count() <= 3 {
                        x.starts_with(w.as_str())
                    } else {
                        x.contains(w.as_str())
                    }
                })
            })
        })
        .collect();
    sort_by(&mut shown, &|a: &&CalendarEntry, b: &&CalendarEntry| {
        cmp(a.event.start, b.event.start).then_with(|| locale_compare(&a.title, &b.title))
    });
    let mut months: Vec<(String, Vec<CalendarEntry>)> = Vec::new();
    for e in shown {
        let month = e.event.first_day.get(0..7).unwrap_or_default().to_string();
        match months.iter_mut().find(|(m, _)| *m == month) {
            Some((_, list)) => list.push(e.clone()),
            None => months.push((month, vec![e.clone()])),
        }
    }
    FullCalendar {
        months,
        total: entries.len(),
        counts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rupiah_reads_as_indonesians_write_it() {
        assert_eq!(rupiah(5_400_000.0), "Rp5.400.000");
    }

    #[test]
    fn terms_follow_each_other() {
        assert_eq!(next_term("2026-1"), "2026-2");
        assert_eq!(next_term("2026-2"), "2027-1");
        assert_eq!(next_term("2026-3"), "2027-1");
        assert_eq!(term_vars("2026-1"), ("1".into(), "2026/2027".into()));
    }

    #[test]
    fn progress_counts_whole_study_years() {
        assert_eq!(
            progress_target(Some("2024-1"), "2026-08-20"),
            Some((2, 48.0))
        );
        assert_eq!(
            progress_target(Some("2024-1"), "2027-01-20"),
            Some((2, 48.0))
        );
        assert_eq!(progress_target(Some("2026-1"), "2026-09-01"), None);
    }
}
