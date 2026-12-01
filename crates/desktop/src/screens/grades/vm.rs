//! Nilai's view model (src/app/screens/grades.tsx), toolkit-free: where the Student stands (the IPK and the
//! facts beside it), the IP/IPK chart, this term's grades as a what-if with the one target, the transcript by
//! term, and without SIX the term's courses from Edunex with what signing in unlocks. Worked out by
//! `edunex_core::planner` from the snapshot, in the Student's language.

use crate::screens::schedule::world::{Connection, Words, World, facts_label, n, s};
use edunex_core::honors::{HonorLevel, LETTERS, Predicate, letter_for_average, predicate_for};
use edunex_core::models::{
    AcademicCalendar, CalendarKind, CheckedIndex, CourseCatalog, CourseOutline, Curriculum,
    CurriculumFixes, KrsPlan, Letter, Progress, SixCourse, SixStudent, Standing as RowStanding,
    StudyPlan, Transcript,
};
use edunex_core::planner::{
    self, Need, OutlookKind, Projection, RecordInput, Rule, RuleLevel, StudentRecord, TARGET_PICKS,
    Target, TermKind,
};
use std::collections::BTreeMap;

/// What stands where a hidden figure was (`HIDDEN_FIGURE`).
pub const HIDDEN_FIGURE: &str = "•••";

/// The Student's changes while the app is open: the eye (hide grades), the plan's expected grades and target
/// (kept on this computer by the engine once it's wired; here for the app's life), the term opened in the
/// transcript, and a target being typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The eye's choice; None follows the setting.
    pub hidden: Option<bool>,
    /// The plan as the Student changed it (`usePlan`'s draft); None: the saved one, else a starting one.
    pub plan: Option<StudyPlan>,
    pub open: Option<String>,
    /// "Lainnya" while it's being typed in.
    pub typing: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Muted,
    Warning,
    Success,
}

/// A part of a fact's line: words, with a reason behind them (`Explained`) when `why` is set.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub text: String,
    pub why: Option<String>,
    pub tone: Tone,
    /// The warning triangle before it ("Rencanamu belum cukup untuk lulus").
    pub warning_icon: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub label: String,
    /// What's behind the label, a tooltip away.
    pub why: Option<String>,
    pub value: String,
    /// What a screen reader hears for the value.
    pub value_said: String,
    pub hint: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StandingVm {
    /// The part's name for a screen reader ("Posisimu").
    pub said: String,
    pub label: String,
    pub ipk: String,
    pub ipk_said: String,
    /// The eye beside the IPK: its name says what a click does.
    pub eye: Option<String>,
    pub facts: Vec<Fact>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub label: String,
    pub columns: Vec<String>,
    pub min: f64,
    pub max: f64,
    /// Each gridline's value and its label ("3,50").
    pub gridlines: Vec<(f64, String)>,
    pub ipk: Vec<Option<f64>>,
    pub ip: Vec<Option<f64>>,
    /// Columns from this one on are estimates.
    pub estimate_from: Option<usize>,
    pub target: Option<(f64, String)>,
    pub ipk_name: String,
    pub ip_name: String,
    pub estimate: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GradeCell {
    /// SIX posted it: a badge.
    Six { grade: String, said: String },
    /// Expected: the select, dashed while it's a guess.
    Select {
        value: usize,
        guess: bool,
        label: String,
        masked: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermCourseRow {
    pub code: String,
    pub name: String,
    pub meta: String,
    pub need_said: String,
    pub grade: GradeCell,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TargetControl {
    pub label: String,
    pub picks: Vec<String>,
    pub picks_said: Vec<String>,
    pub picked: Option<usize>,
    pub other_placeholder: String,
    pub other_said: String,
    pub other_text: String,
    pub invalid: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermNote {
    /// "clipboard" or "calendar".
    pub icon: &'static str,
    pub text: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThisTerm {
    pub title: String,
    pub description: Option<String>,
    pub need_label: String,
    pub rows: Vec<TermCourseRow>,
    pub ipk_after_label: String,
    pub ipk_after: String,
    pub target: TargetControl,
    pub need: Part,
    pub edunex_note: Option<String>,
    /// The questionnaire open now: its notice and button.
    pub questionnaire_now: Option<(String, String)>,
    pub notes: Vec<TermNote>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptCourse {
    pub code: String,
    pub name: String,
    /// Tags: (words, tone).
    pub tags: Vec<(String, Tone)>,
    pub sks: String,
    pub grade: Option<String>,
    pub failing: bool,
    pub struck: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TranscriptTerm {
    pub term: String,
    pub name: String,
    pub disagree: Option<String>,
    pub ip: String,
    pub in_progress: bool,
    pub open: bool,
    pub courses: Vec<TranscriptCourse>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    /// 1 warning, 4 neutral (kit.slint's Notice tones).
    pub tone: i32,
    pub title: String,
    pub body: String,
    pub rows: Vec<String>,
    pub button: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RecordPage {
    pub six_note: Option<Note>,
    pub unread: Option<String>,
    pub disagreement: Option<(String, String)>,
    pub standing: StandingVm,
    /// Grades hidden: the one quiet line, and its button (words, said).
    pub hidden_line: Option<(String, String, String)>,
    pub chart_title: String,
    pub to_planner: String,
    pub chart: Option<Chart>,
    pub honors_sentence: Option<String>,
    pub without_what_ifs: Option<String>,
    pub this_term: Option<ThisTerm>,
    pub transcript_title: String,
    pub transcript: Vec<TranscriptTerm>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SixNeeded {
    pub title: String,
    pub body: String,
    /// "Masuk ke SIX", signed out only.
    pub sign_in: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdunexRow {
    pub code: String,
    pub color: Option<&'static str>,
    pub name: String,
    pub meta: String,
    pub trailing: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WithoutSix {
    pub six_note: Option<Note>,
    pub needed: Option<SixNeeded>,
    pub courses_title: String,
    pub courses_hint: String,
    pub eye: Option<String>,
    pub courses: Vec<EdunexRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Record(Box<RecordPage>),
    WithoutSix(Box<WithoutSix>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grades {
    pub title: String,
    pub hidden: bool,
    pub page: Page,
}

/// A row's meta line as `Meta` lays it out: a fact holding " · " is separate facts, and empty ones drop, so the
/// line never has a stray "·" at either end, nor a doubled one.
pub fn meta_line(parts: &[&str]) -> String {
    let facts: Vec<&str> = parts.iter().flat_map(|p| p.split(" · ")).collect();
    facts_label(&facts)
}

/// Whether grades are hidden: the eye's choice, else the setting (hidden until the setting is known).
pub fn grades_hidden(world: &World, state: &State) -> bool {
    state
        .hidden
        .unwrap_or_else(|| world.settings().is_none_or(|s| s.hide_grades == Some(true)))
}

/// The record, as `useStudentRecord` reads it; None while SIX's transcript hasn't been read.
pub fn record_of(world: &World) -> Option<StudentRecord> {
    let transcript: Transcript = world.dataset("six.transcript")?;
    let progress: Option<Progress> = world.dataset("six.progress");
    let curriculum: Option<Curriculum> = world.dataset("six.curriculum");
    let catalog: Option<CourseCatalog> = world.dataset("itb.catalog");
    let krs: Option<KrsPlan> = world.dataset("six.krs");
    let student: Option<SixStudent> = world.dataset("six.student");
    let courses: Option<Vec<SixCourse>> = world.dataset("six.courses");
    let fixes: Option<CurriculumFixes> = world.dataset("local.curriculum");
    let term = student
        .map(|s| s.term)
        .or_else(|| krs.as_ref().map(|k| k.term.clone()));
    let krs_courses = krs
        .as_ref()
        .filter(|k| Some(&k.term) == term.as_ref())
        .map(|k| &k.courses);
    let sks_of = |code: &str| {
        krs_courses
            .and_then(|list| list.iter().find(|c| c.code == code).and_then(|c| c.sks))
            .or_else(|| {
                catalog
                    .as_ref()
                    .and_then(|c| c.courses.iter().find(|x| x.code == code).map(|x| x.sks))
            })
    };
    let term_courses: Option<Vec<(String, String, f64)>> = match &courses {
        Some(list) => Some(
            list.iter()
                .filter_map(|c| {
                    Some((
                        c.code.clone(),
                        c.name.clone(),
                        c.sks.or_else(|| sks_of(&c.code))?,
                    ))
                })
                .collect(),
        ),
        None => krs_courses.map(|list| {
            list.iter()
                .filter_map(|c| {
                    Some((
                        c.code.clone(),
                        c.name.clone(),
                        c.sks.or_else(|| sks_of(&c.code))?,
                    ))
                })
                .collect()
        }),
    };
    Some(planner::student_record(RecordInput {
        transcript: Some(&transcript),
        progress: progress.as_ref(),
        curriculum: curriculum.as_ref(),
        catalog: catalog.as_ref(),
        term,
        term_courses,
        fixes: fixes.as_ref().map(|f| &f.slots),
        d_fails: fixes.as_ref().and_then(|f| f.d_fails).unwrap_or(false),
    }))
}

/// The plan as saved (`usePlan`'s base) and as the figures read it on Nilai (SIX's own record: no what-ifs).
pub fn plans(world: &World, record: &StudentRecord, state: &State) -> (StudyPlan, StudyPlan) {
    let stored: Option<StudyPlan> = world.dataset("local.plan");
    let current = state
        .plan
        .clone()
        .or(stored)
        .unwrap_or_else(|| planner::default_plan(record));
    let base = planner::prune_what_ifs(&planner::ahead_plan(&current, record), record);
    let plan = planner::live_plan(&planner::untried(&base), record);
    (base, plan)
}

/// SIX's figure when it shows one, else the app's.
fn shown_index(index: &CheckedIndex) -> Option<f64> {
    index.six.or(index.computed)
}

fn years_of(term: &str) -> String {
    let year: i64 = term.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
    format!("{year}/{}", year + 1)
}

/// "Smt 7 · 2026/2027 Ganjil" (`useTermName`).
pub fn term_name(w: &Words, record: &StudentRecord, term: &str) -> String {
    let kind = planner::term_kind(term);
    match planner::semester_of(term, record.entry_term.as_deref()) {
        Some(semester) if kind != TermKind::Short => w.tv(
            "grades.termName",
            &[
                ("n", n(semester)),
                ("years", s(years_of(term))),
                (
                    "kind",
                    s(w.t(if kind == TermKind::Odd {
                        "planner.odd"
                    } else {
                        "planner.even"
                    })),
                ),
            ],
        ),
        _ => w.tv("planner.termShort", &[("years", s(years_of(term)))]),
    }
}

fn effort_key(average: f64) -> &'static str {
    if average <= 3.0 + 1e-9 {
        "grades.effort.easy"
    } else if average <= 3.5 + 1e-9 {
        "grades.effort.fair"
    } else if average <= 3.75 + 1e-9 {
        "grades.effort.hard"
    } else {
        "grades.effort.veryHard"
    }
}

fn level_name(w: &Words, level: HonorLevel) -> String {
    w.t(&format!("honors.{}", level.key()))
}

/// The honors outlook in one positive sentence (`honorsWhy`, `HonorsSentence`).
pub fn honors_text(w: &Words, projection: &Projection) -> String {
    let mut outlook = planner::honors_outlook(projection);
    outlook.reverse(); // cum, magna, summa
    let secured = outlook
        .iter()
        .rev()
        .find(|h| h.kind == OutlookKind::Need(Need::Secured));
    let next = outlook.iter().find_map(|h| match h.kind {
        OutlookKind::Need(Need::Needs(avg)) => Some((h.level, avg)),
        _ => None,
    });
    let secured_text = secured.map(|h| {
        w.tv(
            "grades.honorsSecured",
            &[("level", s(level_name(w, h.level)))],
        )
    });
    if let Some((level, avg)) = next {
        let needs = w.tv(
            "grades.honorsNeeds",
            &[
                ("level", s(level_name(w, level))),
                ("avg", s(w.f.number(avg, 2))),
                ("sks", n(projection.variable_sks)),
                ("effort", s(w.t(effort_key(avg)))),
            ],
        );
        return match secured_text {
            Some(t) => format!("{t} {needs}"),
            None => needs,
        };
    }
    if let Some(t) = secured_text {
        return t;
    }
    let cum = outlook
        .iter()
        .find(|h| h.level == HonorLevel::Cum)
        .map_or(3.5, |h| h.min);
    w.tv("grades.honorsOut", &[("min", s(w.f.number(cum, 2)))])
}

fn number_or_dash(w: &Words, value: Option<f64>) -> String {
    value.map_or("-".into(), |v| w.f.number(v, 2))
}

fn hidden_said(w: &Words, name: &str) -> String {
    w.tv("mobile.hideGrades.said", &[("name", s(name))])
}

/// The note a screen shows about the SIX pages its data comes from (`SixPageNote`).
pub fn six_note(world: &World, w: &Words, datasets: &[&str]) -> Option<Note> {
    if let Some(page) = world.changed_page(datasets) {
        let name = datasets
            .iter()
            .find(|d| page.iter().any(|p| p == *d))
            .copied()
            .unwrap_or(datasets[0]);
        let body = match world
            .fetched_at(name)
            .filter(|_| !world.raw(name).is_null())
        {
            Some(at) => w.tv(
                "sixPage.changedSince",
                &[("when", s(w.f.day_time_word(at)))],
            ),
            None => w.t("sixPage.changedNever"),
        };
        return Some(Note {
            tone: 1,
            title: w.t("sixPage.changed"),
            body,
            rows: Vec::new(),
            button: w.t("sixPage.openSix"),
        });
    }
    let skipped = world.raw("six.skipped");
    let rows: Vec<(String, bool)> = datasets
        .iter()
        .flat_map(|d| skipped[*d].as_array().cloned().unwrap_or_default())
        .map(|r| {
            (
                r["row"].as_str().unwrap_or_default().to_string(),
                r["blank"].as_bool().unwrap_or(false),
            )
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    let blank = rows.iter().all(|(_, b)| *b);
    let count = rows.len() as f64;
    Some(Note {
        tone: 4,
        title: w.tv(
            if blank {
                "skipped.blankTitle"
            } else {
                "skipped.title"
            },
            &[("count", n(count))],
        ),
        body: w.tv(
            if blank {
                "skipped.blankBody"
            } else {
                "skipped.body"
            },
            &[("count", n(count))],
        ),
        rows: rows.into_iter().map(|(r, _)| r).collect(),
        button: w.t("sixPage.openSix"),
    })
}

/// Nilai in `lang`, from the snapshot and the Student's changes.
pub fn build(world: &World, words: &Words, state: &State) -> Grades {
    let w = words;
    let hidden = grades_hidden(world, state);
    let title = w.t("nav.grades");
    let page = match record_of(world) {
        Some(record) => Page::Record(Box::new(record_page(world, w, state, &record, hidden))),
        None => Page::WithoutSix(Box::new(without_six(world, w, hidden))),
    };
    Grades {
        title,
        hidden,
        page,
    }
}

fn eye_label(w: &Words, hidden: bool) -> String {
    w.t(if hidden {
        "mobile.hideGrades.show"
    } else {
        "mobile.hideGrades"
    })
}

fn record_page(
    world: &World,
    w: &Words,
    state: &State,
    record: &StudentRecord,
    hidden: bool,
) -> RecordPage {
    let (_base, plan) = plans(world, record, state);
    let projection = planner::project(record, &plan);
    let transcript = record
        .transcript
        .as_ref()
        .expect("a record has its transcript");
    let unread = (!hidden && !record.unread.is_empty()).then(|| {
        let count = record.unread.len() as f64;
        if record.unread.len() > 3 {
            w.tv("sixRecords.unreadMany", &[("count", n(count))])
        } else {
            let codes: Vec<&str> = record.unread.iter().map(|u| u.code.as_str()).collect();
            w.tv(
                "sixRecords.unread",
                &[("codes", s(codes.join(", "))), ("count", n(count))],
            )
        }
    });
    let disagreement = (!hidden && !transcript.ipk.agrees).then(|| {
        let ipk = &transcript.ipk;
        let mut parts = Vec::new();
        if let Some(six) = ipk.six
            && (six - ipk.computed.unwrap_or(-1.0)).abs() > 0.005 + 1e-9
        {
            parts.push(w.tv(
                "grades.disagree",
                &[
                    ("six", s(number_or_dash(w, ipk.six))),
                    ("computed", s(number_or_dash(w, ipk.computed))),
                ],
            ));
        }
        if let Some(six_sks) = ipk.six_sks
            && six_sks != ipk.sks
        {
            parts.push(w.tv(
                "grades.disagreeSks",
                &[("six", n(six_sks)), ("rows", n(ipk.sks))],
            ));
        }
        (w.t("grades.disagreeTitle"), parts.join(" "))
    });
    let grades_part = !hidden;
    RecordPage {
        six_note: six_note(world, w, &["six.transcript", "six.progress"]),
        unread,
        disagreement,
        standing: standing(w, record, &plan, &projection, hidden),
        hidden_line: hidden.then(|| {
            (
                w.t("mobile.hideGrades.hidden"),
                w.t("planner.hiddenShow"),
                w.t("mobile.hideGrades.show"),
            )
        }),
        chart_title: w.t("grades.chart"),
        to_planner: w.t("grades.toPlanner"),
        chart: if grades_part {
            chart(w, &projection, Some(planner::target_of(record, &plan)))
        } else {
            None
        },
        honors_sentence: (grades_part && projection.final_ipk.is_none())
            .then(|| honors_text(w, &projection)),
        without_what_ifs: (grades_part && planner::has_what_ifs(&plan, record))
            .then(|| w.t("grades.withoutWhatIfs")),
        this_term: if grades_part {
            this_term(world, w, state, record, &plan)
        } else {
            None
        },
        transcript_title: w.t("grades.transcript"),
        transcript: if grades_part {
            transcript_terms(w, state, record)
        } else {
            Vec::new()
        },
    }
}

fn standing(
    w: &Words,
    record: &StudentRecord,
    plan: &StudyPlan,
    projection: &Projection,
    hidden: bool,
) -> StandingVm {
    let transcript = record.transcript.as_ref().expect("transcript");
    let short = |term: &str| {
        term_name(w, record, term)
            .split(" · ")
            .next()
            .unwrap_or_default()
            .to_string()
    };
    let ipk = shown_index(&transcript.ipk);
    let graded: Vec<&edunex_core::models::TranscriptTerm> = transcript
        .terms
        .iter()
        .filter(|t| Some(&t.term) != record.term.as_ref() && shown_index(&t.ip).is_some())
        .collect();
    let last = graded.last().copied();
    let before = graded.len().checked_sub(2).map(|i| graded[i]);
    let last_ip = last.and_then(|t| shown_index(&t.ip));
    let before_ip = before.and_then(|t| shown_index(&t.ip));
    let delta = last_ip.zip(before_ip).map(|(a, b)| a - b);
    let signed = |v: f64| {
        let sign = if v > 0.004 {
            "+"
        } else if v < -0.004 {
            "−"
        } else {
            "±"
        };
        format!("{sign}{}", w.f.number(v.abs(), 2))
    };
    let sks = planner::sks_model(record, plan);
    let word = predicate_for(projection.final_ipk, projection.path)
        .map(|p: Predicate| w.t(&format!("predicate.{}", p.key())));
    let finish = planner::check_plan(record, plan, projection)
        .into_iter()
        .find(|r| matches!(r, Rule::Finish { .. }));
    let last_term = plan
        .terms
        .iter()
        .rev()
        .find(|t| !t.courses.is_empty())
        .map(|t| t.term.clone())
        .or_else(|| record.term.clone());
    let blocked = finish
        .as_ref()
        .is_some_and(|r| r.level() == RuleLevel::Error);
    let honors = honors_text(w, projection);
    let figure = |value: String, name: &str| {
        if hidden {
            (HIDDEN_FIGURE.to_string(), hidden_said(w, name))
        } else {
            let said = format!("{name} {value}");
            (value, said)
        }
    };
    let mut facts = Vec::new();
    if let Some(final_ipk) = projection.final_ipk {
        let label = w.t("grades.graduationLabel");
        let (value, value_said) = figure(w.f.number(final_ipk, 2), &label);
        let mut hint = Vec::new();
        if let Some(word) = word.clone().filter(|_| !hidden) {
            hint.push(Part {
                text: word,
                why: Some(honors.clone()),
                tone: if projection.honor.is_some() {
                    Tone::Success
                } else {
                    Tone::Plain
                },
                warning_icon: false,
            });
        }
        if blocked {
            hint.push(Part {
                text: w.t("grades.graduationBlocked"),
                why: None,
                tone: Tone::Warning,
                warning_icon: true,
            });
        } else if let (Some(_), Some(term)) = (&finish, &last_term) {
            hint.push(Part {
                text: w.tv("grades.graduationWhen", &[("term", s(short(term)))]),
                why: None,
                tone: Tone::Muted,
                warning_icon: false,
            });
        }
        facts.push(Fact {
            why: (word.is_none() && !hidden).then(|| honors.clone()),
            label,
            value,
            value_said,
            hint,
        });
    }
    let passed = planner::passed_sks(record).map_or("-".into(), n_text);
    let sks_label = w.t("grades.sksPassed");
    facts.push(Fact {
        value_said: format!("{sks_label} {passed}"),
        label: sks_label,
        why: None,
        value: passed,
        hint: vec![Part {
            text: w.tv("grades.sksPassedHint", &[("need", n(sks.need))]),
            why: None,
            tone: Tone::Muted,
            warning_icon: false,
        }],
    });
    let last_label = w.t("grades.lastIp");
    let (value, value_said) = figure(number_or_dash(w, last_ip), &last_label);
    let hint = match (last, delta, before) {
        (Some(last), Some(delta), Some(before)) if !hidden => vec![Part {
            text: signed(delta),
            why: Some(w.tv(
                "grades.lastIpWhy",
                &[
                    ("term", s(short(&last.term))),
                    ("before", s(short(&before.term))),
                    ("ip", s(number_or_dash(w, before_ip))),
                ],
            )),
            tone: Tone::Muted,
            warning_icon: false,
        }],
        (Some(last), ..) => vec![Part {
            text: short(&last.term),
            why: None,
            tone: Tone::Muted,
            warning_icon: false,
        }],
        _ => Vec::new(),
    };
    facts.push(Fact {
        label: last_label,
        why: None,
        value,
        value_said,
        hint,
    });
    let best_label = w.t("grades.best");
    let (value, value_said) = figure(number_or_dash(w, projection.best_ipk), &best_label);
    facts.push(Fact {
        why: Some(if projection.variable_sks > 0.0 {
            w.tv("grades.bestHint", &[("sks", n(projection.variable_sks))])
        } else {
            w.t("grades.bestNone")
        }),
        label: best_label,
        value,
        value_said,
        hint: Vec::new(),
    });
    let label = w.t("grades.ipkNow");
    let ipk_name = w.t("grades.chart.ipk");
    let (ipk_text, ipk_said) = if ipk.is_some() && hidden {
        (HIDDEN_FIGURE.to_string(), hidden_said(w, &ipk_name))
    } else {
        let v = number_or_dash(w, ipk);
        (v.clone(), format!("{label} {v}"))
    };
    StandingVm {
        said: w.t("grades.standing"),
        label,
        ipk: ipk_text,
        ipk_said,
        eye: ipk.is_some().then(|| eye_label(w, hidden)),
        facts,
    }
}

/// A count as JavaScript prints it ("125", "2.5").
fn n_text(v: f64) -> String {
    edunex_core::json::number_to_string(v)
}

/// The IP/IPK chart (`IpkChart`): None with fewer than two points.
pub fn chart(w: &Words, projection: &Projection, target: Option<f64>) -> Option<Chart> {
    let shown: Vec<&planner::ProjectedStep> = projection
        .steps
        .iter()
        .filter(|s| s.ip.is_some() || s.ipk.is_some())
        .collect();
    if shown.len() < 2 {
        return None;
    }
    let first_estimate = shown.iter().position(|s| s.projected);
    let low = shown
        .iter()
        .flat_map(|s| [s.ip, s.ipk])
        .flatten()
        .chain([target.unwrap_or(4.0)])
        .fold(f64::INFINITY, f64::min);
    let min = if low < 2.0 { low.floor().max(0.0) } else { 2.0 };
    let marks: Vec<f64> = if min < 2.0 {
        vec![min, 2.0, 3.0, 4.0]
    } else {
        vec![2.0, 2.5, 3.0, 3.5, 4.0]
    };
    Some(Chart {
        label: w.t("grades.chartLabel"),
        columns: shown
            .iter()
            .map(|s| match s.semester {
                Some(sem) => w.tv("grades.semShort", &[("n", n(sem))]),
                None => w.t("grades.shortTerm"),
            })
            .collect(),
        min,
        max: 4.0,
        gridlines: marks.into_iter().map(|g| (g, w.f.number(g, 2))).collect(),
        ipk: shown.iter().map(|s| s.ipk).collect(),
        ip: shown.iter().map(|s| s.ip).collect(),
        estimate_from: first_estimate,
        target: target.map(|t| {
            (
                t,
                w.tv("grades.chart.target", &[("value", s(w.f.number(t, 2)))]),
            )
        }),
        ipk_name: w.t("grades.chart.ipk"),
        ip_name: w.t("grades.chart.ip"),
        estimate: first_estimate.map(|_| w.t("grades.estimate")),
    })
}

/// What a target needs this term, said positively and honestly (`NeedText`, scope "term").
pub fn need_text(w: &Words, need: Need, target: f64, sks: f64) -> Part {
    let goal = w.f.number(target, 2);
    let part = |text: String, tone| Part {
        text,
        why: None,
        tone,
        warning_icon: false,
    };
    match need {
        Need::None => part(w.t("grades.targetNone"), Tone::Muted),
        Need::Secured => part(
            w.tv("grades.targetSecured", &[("target", s(&goal))]),
            Tone::Success,
        ),
        Need::Out => part(
            w.tv("grades.targetOut", &[("target", s(&goal))]),
            Tone::Plain,
        ),
        Need::Needs(avg) if avg <= Letter::D.points() + 1e-9 => part(
            w.tv("grades.targetSafe", &[("target", s(&goal))]),
            Tone::Success,
        ),
        Need::Needs(avg) => part(
            w.tv(
                "grades.targetNeed",
                &[
                    ("avg", s(w.f.number(avg, 2))),
                    ("letter", s(letter_for_average(avg).as_str())),
                    ("sks", n(sks)),
                    ("target", s(&goal)),
                ],
            ),
            Tone::Muted,
        ),
    }
}

fn this_term(
    world: &World,
    w: &Words,
    state: &State,
    record: &StudentRecord,
    plan: &StudyPlan,
) -> Option<ThisTerm> {
    let term = record.term.as_ref()?;
    if record.this_term.is_empty() {
        return None;
    }
    let outline: BTreeMap<String, CourseOutline> =
        world.dataset("edunex.outline").unwrap_or_default();
    let term_only = planner::project(
        record,
        &StudyPlan {
            terms: Vec::new(),
            ..plan.clone()
        },
    );
    let after = term_only
        .steps
        .iter()
        .find(|s| s.term == *term)
        .and_then(|s| s.ipk);
    let goal = planner::target_of(record, plan);
    let pending = record.this_term.iter().any(|c| c.grade.is_none());
    let unpublished = record.this_term.iter().any(|c| {
        c.grade.is_none()
            && outline
                .get(&c.code)
                .and_then(|o| o.grade.as_ref())
                .is_none()
    });
    let need_label = w.t("grades.whatNeed");
    let rows = record
        .this_term
        .iter()
        .map(|course| {
            let published = outline.get(&course.code).and_then(|o| o.grade.as_ref());
            let sks = w.tv("curriculum.sks", &[("sks", n(course.sks))]);
            let edunex = published.map_or(String::new(), |g| {
                w.tv(
                    "grades.edunexGrade",
                    &[
                        ("total", s(w.f.number(g.total, 1))),
                        ("letter", s(&g.letter)),
                    ],
                )
            });
            TermCourseRow {
                code: course.code.clone(),
                name: course.name.clone(),
                meta: meta_line(&[&sks, &edunex]),
                need_said: format!("{need_label} {}", course.code),
                grade: match course.grade {
                    Some(g) => GradeCell::Six {
                        grade: g.as_str().into(),
                        said: w.t("grades.sixGrade"),
                    },
                    None => {
                        let value = planner::expected_grade(record, plan, &course.code);
                        GradeCell::Select {
                            value: LETTERS.iter().position(|l| *l == value).unwrap_or(0),
                            guess: !plan.expected.contains_key(&course.code),
                            label: w.tv("grades.expectedOf", &[("code", s(&course.code))]),
                            masked: false,
                        }
                    }
                },
            }
        })
        .collect();
    let calendar: Option<AcademicCalendar> = world.dataset("itb.calendar");
    let of = |kind: CalendarKind| {
        pending
            .then(|| {
                calendar.as_ref().and_then(|c| {
                    c.events
                        .iter()
                        .find(|e| {
                            e.kind == kind && e.term.as_ref() == Some(term) && e.end > world.now
                        })
                        .cloned()
                })
            })
            .flatten()
    };
    let questionnaire = of(CalendarKind::Questionnaire);
    let deadline = of(CalendarKind::GradeDeadline);
    let during = questionnaire.as_ref().is_some_and(|q| q.start <= world.now);
    let mut notes = Vec::new();
    if let Some(q) = questionnaire.as_ref().filter(|_| !during) {
        notes.push(TermNote {
            icon: "clipboard",
            text: w.tv(
                "grades.questionnaireSoon",
                &[
                    ("start", s(w.f.day_month(q.start))),
                    ("end", s(w.f.day_month(q.end - 1.0))),
                ],
            ),
            why: w.t("grades.questionnaireWhy"),
        });
    }
    if let Some(d) = &deadline {
        let date = w.f.day_month(d.start);
        notes.push(TermNote {
            icon: "calendar",
            text: w.tv("grades.gradeDeadline", &[("date", s(&date))]),
            why: w.tv("grades.gradeDeadlineWhy", &[("date", s(&date))]),
        });
    }
    Some(ThisTerm {
        title: w.t("grades.thisTerm"),
        description: pending.then(|| w.t("grades.whatIf")),
        need_label,
        rows,
        ipk_after_label: w.t("grades.ipkAfter"),
        ipk_after: number_or_dash(w, after),
        target: target_control(w, state, goal),
        need: need_text(w, term_only.need(goal), goal, record.in_progress_sks),
        edunex_note: unpublished.then(|| w.t("grades.edunexNote")),
        questionnaire_now: questionnaire.filter(|_| during).map(|q| {
            (
                w.tv(
                    "grades.questionnaireNow",
                    &[("date", s(w.f.day_month(q.end - 1.0)))],
                ),
                w.t("grades.openSix"),
            )
        }),
        notes,
    })
}

/// The one IPK target: three quick picks and any other value (`TargetControl`).
pub fn target_control(w: &Words, state: &State, target: f64) -> TargetControl {
    let custom = !TARGET_PICKS.iter().any(|v| (v - target).abs() < 1e-9);
    let parsed = state.typing.as_deref().map(planner::parse_target);
    let picked = if state.typing.is_none() || !matches!(parsed, Some(Target::Ok(_))) {
        TARGET_PICKS.iter().position(|p| (p - target).abs() < 1e-9)
    } else {
        None
    };
    TargetControl {
        label: w.t("grades.target"),
        picks: TARGET_PICKS.iter().map(|p| w.f.number(*p, 2)).collect(),
        picks_said: TARGET_PICKS
            .iter()
            .map(|p| w.tv("grades.targetOf", &[("value", s(w.f.number(*p, 2)))]))
            .collect(),
        picked,
        other_placeholder: w.t("grades.targetOtherShort"),
        other_said: w.t("grades.targetOther"),
        other_text: state.typing.clone().unwrap_or_else(|| {
            if custom {
                w.f.number(target, 2)
            } else {
                String::new()
            }
        }),
        invalid: matches!(parsed, Some(Target::Invalid)).then(|| w.t("grades.targetRange")),
    }
}

fn transcript_terms(w: &Words, state: &State, record: &StudentRecord) -> Vec<TranscriptTerm> {
    let transcript = record.transcript.as_ref().expect("transcript");
    transcript
        .terms
        .iter()
        .filter(|t| {
            !(Some(&t.term) == record.term.as_ref()
                && shown_index(&t.ip).is_none()
                && !record.this_term.is_empty())
        })
        .map(|t| {
            let ip = shown_index(&t.ip);
            let now = Some(&t.term) == record.term.as_ref() && ip.is_none();
            TranscriptTerm {
                term: t.term.clone(),
                name: term_name(w, record, &t.term),
                disagree: (!t.ip.agrees).then(|| {
                    w.tv(
                        "grades.termDisagree",
                        &[
                            ("six", s(number_or_dash(w, t.ip.six))),
                            ("computed", s(number_or_dash(w, t.ip.computed))),
                        ],
                    )
                }),
                ip: if now {
                    w.t("grades.inProgress")
                } else {
                    format!("IP {}", number_or_dash(w, ip))
                },
                in_progress: now,
                open: state.open.as_ref() == Some(&t.term),
                courses: t
                    .courses
                    .iter()
                    .map(|c| {
                        let mut tags = Vec::new();
                        if c.attempt > 1.0 {
                            tags.push((w.t("grades.retaken"), Tone::Plain));
                        }
                        if c.standing != RowStanding::Counted {
                            let key = match c.standing {
                                RowStanding::Replaced => "replaced",
                                RowStanding::OffTranscript => "off-transcript",
                                RowStanding::Pending => "pending",
                                RowStanding::NoPoints => "no-points",
                                _ => "unknown",
                            };
                            let tone = if matches!(
                                c.standing,
                                RowStanding::Pending | RowStanding::Unknown
                            ) {
                                Tone::Plain
                            } else {
                                Tone::Warning
                            };
                            tags.push((w.t(&format!("grades.standing.{key}")), tone));
                        }
                        TranscriptCourse {
                            code: c.code.clone(),
                            name: c.name.clone(),
                            tags,
                            sks: format!("{} SKS", c.sks.map_or("-".into(), n_text)),
                            failing: matches!(c.grade.as_deref(), Some("D" | "E")),
                            struck: c.standing == RowStanding::Replaced,
                            grade: c.grade.clone(),
                        }
                    })
                    .collect(),
            }
        })
        .collect()
}

fn without_six(world: &World, w: &Words, hidden: bool) -> WithoutSix {
    let datasets = ["six.transcript", "six.progress"];
    let changed = world.changed_page(&datasets).is_some();
    let six = world.source("six");
    let signed_out = six == Connection::SignedOut;
    let connecting = matches!(six, Connection::Connecting | Connection::Live);
    let outline: BTreeMap<String, CourseOutline> =
        world.dataset("edunex.outline").unwrap_or_default();
    let any_grade = world.courses.iter().any(|c| {
        outline
            .get(&c.code)
            .and_then(|o| o.grade.as_ref())
            .is_some()
    });
    let grade_words = |text: String| {
        if hidden {
            HIDDEN_FIGURE.to_string()
        } else {
            text
        }
    };
    WithoutSix {
        six_note: if changed {
            six_note(world, w, &datasets)
        } else {
            None
        },
        needed: (!changed).then(|| SixNeeded {
            title: w.t("grades.needSix"),
            body: if connecting {
                w.t("plan.loading")
            } else if signed_out {
                w.t("grades.needSixBody")
            } else {
                w.t("plan.needSixWait")
            },
            sign_in: signed_out.then(|| w.t("plan.signInSix")),
        }),
        courses_title: w.t("grades.edunexTerm"),
        courses_hint: w.t(if any_grade {
            "grades.edunexTermHint"
        } else {
            "grades.edunexTermNoneHint"
        }),
        eye: any_grade.then(|| eye_label(w, hidden)),
        courses: world
            .courses
            .iter()
            .map(|c| {
                let grade = outline.get(&c.code).and_then(|o| o.grade.as_ref());
                EdunexRow {
                    code: c.code.clone(),
                    color: world.color(&c.code),
                    name: world.name(&c.code, None),
                    meta: match grade {
                        Some(g) => w.tv(
                            "grades.edunexGrade",
                            &[
                                ("total", s(grade_words(w.f.number(g.total, 1)))),
                                ("letter", s(grade_words(g.letter.clone()))),
                            ],
                        ),
                        None if any_grade => w.t("grades.edunexNone"),
                        None => String::new(),
                    },
                    trailing: w.t("grades.whatNeed"),
                }
            })
            .collect(),
    }
}

/// The page's figures as a screen reader and the tests read them: every visible word, in order.
#[cfg(test)]
pub fn words(g: &Grades) -> Vec<String> {
    let mut out = vec![g.title.clone()];
    match &g.page {
        Page::Record(p) => {
            if let Some(note) = &p.six_note {
                out.extend([note.title.clone(), note.body.clone(), note.button.clone()]);
            }
            out.extend(p.unread.clone());
            if let Some((t, b)) = &p.disagreement {
                out.extend([t.clone(), b.clone()]);
            }
            out.extend([p.standing.label.clone(), p.standing.ipk.clone()]);
            for f in &p.standing.facts {
                out.extend([f.label.clone(), f.value.clone()]);
                out.extend(f.why.clone());
                for h in &f.hint {
                    out.push(h.text.clone());
                    out.extend(h.why.clone());
                }
            }
            if let Some((t, b, _)) = &p.hidden_line {
                out.extend([t.clone(), b.clone()]);
            }
            if let Some(c) = &p.chart {
                out.extend([p.chart_title.clone(), p.to_planner.clone()]);
                out.extend(c.columns.clone());
                out.extend(c.target.iter().map(|t| t.1.clone()));
                out.extend([c.ipk_name.clone(), c.ip_name.clone()]);
                out.extend(c.estimate.clone());
            }
            out.extend(p.honors_sentence.clone());
            out.extend(p.without_what_ifs.clone());
            if let Some(t) = &p.this_term {
                out.push(t.title.clone());
                out.extend(t.description.clone());
                for r in &t.rows {
                    out.extend([r.code.clone(), r.name.clone(), r.meta.clone()]);
                }
                out.extend([
                    t.ipk_after_label.clone(),
                    t.ipk_after.clone(),
                    t.target.label.clone(),
                ]);
                out.extend(t.target.picks.clone());
                out.push(t.target.other_placeholder.clone());
                out.push(t.need.text.clone());
                out.extend(t.edunex_note.clone());
                for note in &t.notes {
                    out.push(note.text.clone());
                }
            }
            if !p.transcript.is_empty() {
                out.push(p.transcript_title.clone());
            }
            for t in &p.transcript {
                out.extend([t.name.clone(), t.ip.clone()]);
            }
        }
        Page::WithoutSix(p) => {
            if let Some(note) = &p.six_note {
                out.extend([note.title.clone(), note.body.clone()]);
            }
            if let Some(n) = &p.needed {
                out.extend([n.title.clone(), n.body.clone()]);
                out.extend(n.sign_in.clone());
            }
            if !p.courses.is_empty() {
                out.extend([p.courses_title.clone(), p.courses_hint.clone()]);
            }
            for r in &p.courses {
                out.extend([
                    r.code.clone(),
                    r.name.clone(),
                    r.meta.clone(),
                    r.trailing.clone(),
                ]);
            }
        }
    }
    out.retain(|w| !w.is_empty());
    out
}
