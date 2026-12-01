//! The study planner's logic as Nilai reasons with it, from `src/core/planner.ts`: the Student's record read
//! from SIX, this term's what-ifs on top of it, the IP/IPK projection Nilai and the planner share, the rules a
//! plan is checked against (Nilai says the graduation one), the one SKS count and the IPK target. The plan's
//! edits beyond the target and expected grades stay in TypeScript until Rencana studi is ported.

use crate::curriculum_slots::{
    ProgressRow, Slot, SlotInput, SlotStanding, StandingStatus, Via, WhatIf, failing_grade,
    fills_slot, slot_standings,
};
use crate::grades::{IndexSum, cumulative_index, project_ipk, round_index, term_index};
use crate::honors::{Blocked, HONORS, HonorLevel, Path, blocked_by, honor_for, nearest_letter};
use crate::models::{
    CourseCatalog, CourseKind, CoursePackage, Curriculum, CurriculumFix, Letter, PlannedCourse,
    PlannedTerm, Progress, ProgressCourseStatus, SchemeRegistrationKind, Standing, StudyPlan,
    StudyPlanNow, Transcript, WhatIfCourse,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Most SKS in a regular semester (with the advisor's approval), the normal load, and a short semester's limit.
pub const MAX_SKS: f64 = 24.0;
pub const NORMAL_SKS: f64 = 20.0;
pub const SHORT_SKS: f64 = 9.0;
const DEFAULT_GRADUATION_SKS: f64 = 144.0;
const DEFAULT_SEMESTERS: f64 = 8.0;

// ------------------------------------------------------------ terms

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermKind {
    Odd,
    Even,
    Short,
}

pub fn term_kind(term: &str) -> TermKind {
    if term.ends_with("-3") {
        TermKind::Short
    } else if term.ends_with("-1") {
        TermKind::Odd
    } else {
        TermKind::Even
    }
}

fn term_parts(term: &str) -> (i64, i64) {
    let mut parts = term.split('-').map(|p| p.parse::<i64>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0))
}

/// The term after `term`; with `short`, the short semester after an even one.
pub fn next_term(term: &str, short: bool) -> String {
    let (year, kind) = term_parts(term);
    match kind {
        1 => format!("{year}-2"),
        2 if short => format!("{year}-3"),
        _ => format!("{}-1", year + 1),
    }
}

/// The Student's semester number in a regular term (1 = the entry term); None for a short semester.
pub fn semester_of(term: &str, entry_term: Option<&str>) -> Option<f64> {
    let entry = entry_term?;
    if term_kind(term) == TermKind::Short {
        return None;
    }
    let (year, kind) = term_parts(term);
    let (entry_year, entry_kind) = term_parts(entry);
    Some(((year - entry_year) * 2 + (kind - entry_kind.min(2)) + 1) as f64)
}

// ------------------------------------------------------------ the Student's record

#[derive(Clone, Debug, PartialEq)]
pub struct CourseInfo {
    pub code: String,
    pub name: String,
    pub sks: f64,
    /// The program running it (SIX's number, "182"), when known.
    pub owner: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RequiredCourse {
    pub code: String,
    pub name: String,
    pub sks: f64,
    /// The curriculum's recommended semester.
    pub semester: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TermCourseRecord {
    pub code: String,
    pub name: String,
    pub sks: f64,
    /// The letter grade once SIX shows it.
    pub grade: Option<Letter>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MinorOption {
    /// "<program> · <name>": how the plan names it.
    pub key: String,
    pub name: String,
    pub program: String,
    pub sks: Option<f64>,
    pub note: Option<String>,
    pub courses: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Graded {
    pub name: String,
    pub sks: f64,
    pub grade: Letter,
    pub term: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Unread {
    pub code: String,
    pub name: String,
}

/// A map that keeps its keys in the order they were first set, as JavaScript's Map does.
#[derive(Clone, Debug, PartialEq)]
pub struct Ordered<V> {
    pub items: Vec<(String, V)>,
}

impl<V> Default for Ordered<V> {
    fn default() -> Self {
        Ordered { items: Vec::new() }
    }
}

impl<V> Ordered<V> {
    pub fn get(&self, key: &str) -> Option<&V> {
        self.items.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    pub fn set(&mut self, key: &str, value: V) {
        match self.items.iter_mut().find(|(k, _)| k == key) {
            Some(item) => item.1 = value,
            None => self.items.push((key.to_string(), value)),
        }
    }
    pub fn remove(&mut self, key: &str) {
        self.items.retain(|(k, _)| k != key);
    }
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|(k, _)| k.as_str())
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.items.iter().map(|(_, v)| v)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.items.iter().map(|(k, v)| (k.as_str(), v))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StudentRecord {
    /// A D fails a course in the Student's program (they said so).
    pub d_fails: bool,
    pub transcript: Option<Transcript>,
    pub progress: Option<Progress>,
    pub curriculum: Option<Curriculum>,
    /// The term in progress ("2026-1").
    pub term: Option<String>,
    pub entry_term: Option<String>,
    pub semester_now: Option<f64>,
    pub graduation_sks: f64,
    pub normal_semesters: f64,
    /// The program's code and name ("182", "Sistem dan Teknologi Informasi").
    pub program: Option<(String, String)>,
    pub this_term: Vec<TermCourseRecord>,
    pub this_term_dropped: Vec<TermCourseRecord>,
    pub this_term_added: Vec<String>,
    /// SKS passed, as SIX counts them (exempt courses included).
    pub passed_sks: f64,
    /// This term's SKS still without a grade.
    pub in_progress_sks: f64,
    /// Each course's newest grade that counts in the IPK.
    pub graded: Ordered<Graded>,
    /// Courses SIX credits without a grade.
    pub exempt: HashSet<String>,
    /// A course was already taken again: summa cum laude is out.
    pub retook_before: bool,
    pub required: Ordered<RequiredCourse>,
    pub slots: Ordered<SlotStanding>,
    pub required_left: Vec<RequiredCourse>,
    pub by_program: Vec<RequiredCourse>,
    pub elective_need: Option<f64>,
    pub elective_have: f64,
    pub elective_passed: f64,
    pub elective_in_progress: f64,
    pub specialization: Option<CoursePackage>,
    pub minors: Vec<MinorOption>,
    pub registered_minor: Option<String>,
    pub courses: HashMap<String, CourseInfo>,
    pub program_names: HashMap<String, String>,
    /// Courses whose grade or SKS SIX writes in a way the app can't read yet: left out of the app's figures.
    pub unread: Vec<Unread>,
}

/// What a record is read from.
#[derive(Default)]
pub struct RecordInput<'a> {
    pub transcript: Option<&'a Transcript>,
    pub progress: Option<&'a Progress>,
    pub curriculum: Option<&'a Curriculum>,
    pub catalog: Option<&'a CourseCatalog>,
    /// The current term as SIX says it, else the KRS's; else the transcript's latest.
    pub term: Option<String>,
    /// This term's courses when the transcript doesn't list the term yet: (code, name, sks).
    pub term_courses: Option<Vec<(String, String, f64)>>,
    pub fixes: Option<&'a BTreeMap<String, CurriculumFix>>,
    pub d_fails: bool,
}

fn letter(grade: Option<&str>) -> Option<Letter> {
    Letter::of(grade)
}

fn passed_grade(grade: Option<Letter>, d_fails: bool) -> bool {
    grade.is_some_and(|g| !failing_grade(Some(g.as_str()), d_fails))
}

/// This term's SKS still without a grade; retaking a course passed before adds none.
fn new_sks(this_term: &[TermCourseRecord], graded: &Ordered<Graded>) -> f64 {
    this_term
        .iter()
        .filter(|c| c.grade.is_none() && !passed_grade(graded.get(&c.code).map(|g| g.grade), false))
        .map(|c| c.sks)
        .sum()
}

fn is_elective(kind: CourseKind) -> bool {
    matches!(
        kind,
        CourseKind::ProgramElective | CourseKind::OutsideElective
    )
}

pub fn student_record(input: RecordInput<'_>) -> StudentRecord {
    let transcript = input.transcript;
    let progress = input.progress;
    let curriculum = input.curriculum;
    let catalog = input.catalog;
    let d_fails = input.d_fails;
    let terms: &[crate::models::TranscriptTerm] = transcript.map_or(&[], |t| &t.terms);
    let term = input
        .term
        .clone()
        .or_else(|| terms.last().map(|t| t.term.clone()));
    let entry_term = progress
        .and_then(|p| p.entry_term.clone())
        .or_else(|| terms.first().map(|t| t.term.clone()));

    let rows: Vec<&crate::models::TranscriptCourse> =
        terms.iter().flat_map(|t| &t.courses).collect();
    let progress_rows: Vec<ProgressRow> = progress
        .map(|p| {
            p.stages
                .iter()
                .flat_map(|stage| {
                    stage.semesters.iter().flat_map(|s| {
                        s.courses.iter().map(|c| ProgressRow {
                            course: c.clone(),
                            semester: s.semester,
                        })
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let exempt: HashSet<String> = progress_rows
        .iter()
        .filter(|r| r.course.status == ProgressCourseStatus::Exempt)
        .map(|r| r.course.code.clone())
        .collect();

    let mut courses: HashMap<String, CourseInfo> = HashMap::new();
    let know = |courses: &mut HashMap<String, CourseInfo>,
                code: &str,
                name: &str,
                sks: Option<f64>,
                owner: Option<String>,
                over: bool| {
        if let Some(sks) = sks
            && (over || !courses.contains_key(code))
        {
            let owner = owner.or_else(|| courses.get(code).and_then(|c| c.owner.clone()));
            courses.insert(
                code.to_string(),
                CourseInfo {
                    code: code.into(),
                    name: name.into(),
                    sks,
                    owner,
                },
            );
        }
    };
    for c in catalog.map_or(&[][..], |c| &c.courses) {
        know(
            &mut courses,
            &c.code,
            &c.name,
            Some(c.sks),
            c.owner.clone(),
            true,
        );
    }
    let program_code = curriculum.and_then(|c| c.program.code.clone());
    if let Some(cur) = curriculum {
        for c in &cur.catalog {
            know(
                &mut courses,
                &c.code,
                &c.name,
                c.sks,
                program_code.clone(),
                true,
            );
        }
        for c in &cur.required {
            let owner = courses.get(&c.code).and_then(|x| x.owner.clone());
            know(&mut courses, &c.code, &c.name, c.sks, owner, true);
        }
        for pkg in &cur.specializations {
            for c in &pkg.courses {
                know(&mut courses, &c.code, &c.name, c.sks, None, false);
            }
        }
        for pkg in &cur.minors {
            for c in &pkg.courses {
                know(&mut courses, &c.code, &c.name, c.sks, None, false);
            }
        }
    }
    for c in &rows {
        know(&mut courses, &c.code, &c.name, c.sks, None, false);
    }
    for r in &progress_rows {
        know(
            &mut courses,
            &r.course.code,
            &r.course.name,
            r.course.sks,
            None,
            false,
        );
    }
    for (code, name, sks) in input.term_courses.iter().flatten() {
        know(&mut courses, code, name, Some(*sks), None, false);
    }

    let mut unread: Vec<Unread> = Vec::new();
    let left_out = |unread: &mut Vec<Unread>, code: &str, name: &str| {
        if !unread.iter().any(|u| u.code == code) {
            unread.push(Unread {
                code: code.into(),
                name: name.into(),
            });
        }
    };
    let sks_to_count = |unread: &mut Vec<Unread>, code: &str, name: &str, sks: Option<f64>| {
        let sks = sks.or_else(|| courses.get(code).map(|c| c.sks));
        if sks.is_none() {
            left_out(unread, code, name);
        }
        sks
    };

    let in_transcript = terms.iter().find(|t| Some(&t.term) == term.as_ref());
    let raw_this_term: Vec<(String, String, Option<f64>, Option<Letter>)> = match in_transcript {
        Some(t) => t
            .courses
            .iter()
            .map(|c| {
                (
                    c.code.clone(),
                    c.name.clone(),
                    c.sks,
                    letter(c.grade.as_deref()),
                )
            })
            .collect(),
        None => input
            .term_courses
            .iter()
            .flatten()
            .map(|(code, name, sks)| (code.clone(), name.clone(), Some(*sks), None))
            .collect(),
    };
    let mut this_term = Vec::new();
    for (code, name, sks, grade) in raw_this_term {
        if let Some(sks) = sks_to_count(&mut unread, &code, &name, sks) {
            this_term.push(TermCourseRecord {
                code,
                name,
                sks,
                grade,
            });
        }
    }

    let mut graded: Ordered<Graded> = Ordered::default();
    for t in terms {
        for c in &t.courses {
            if Some(&t.term) != term.as_ref()
                && (c.standing == Standing::Unknown
                    || (c.sks.is_none() && letter(c.grade.as_deref()).is_some()))
            {
                left_out(&mut unread, &c.code, &c.name);
            }
            if c.standing == Standing::Counted
                && let (Some(g), Some(sks)) = (letter(c.grade.as_deref()), c.sks)
            {
                graded.set(
                    &c.code,
                    Graded {
                        name: c.name.clone(),
                        sks,
                        grade: g,
                        term: t.term.clone(),
                    },
                );
            }
        }
    }

    let mut required: Ordered<RequiredCourse> = Ordered::default();
    for c in curriculum.map_or(&[][..], |c| &c.required) {
        if let Some(sks) = sks_to_count(&mut unread, &c.code, &c.name, c.sks) {
            required.set(
                &c.code,
                RequiredCourse {
                    code: c.code.clone(),
                    name: c.name.clone(),
                    sks,
                    semester: c.semester,
                },
            );
        }
    }
    let slot_list: Vec<Slot> = required
        .values()
        .map(|c| Slot {
            code: c.code.clone(),
            name: c.name.clone(),
            semester: c.semester,
        })
        .collect();
    let graded_list: Vec<(String, String, String)> = graded
        .iter()
        .map(|(c, g)| (c.to_string(), g.name.clone(), g.grade.as_str().to_string()))
        .collect();
    let this_term_list: Vec<(String, String)> = this_term
        .iter()
        .map(|c| (c.code.clone(), c.name.clone()))
        .collect();
    let empty_fixes = BTreeMap::new();
    let fixes = input.fixes.unwrap_or(&empty_fixes);
    let slots = Ordered {
        items: slot_standings(&SlotInput {
            slots: &slot_list,
            rows: progress.map(|_| progress_rows.as_slice()),
            graded: &graded_list,
            this_term: &this_term_list,
            fixes,
            d_fails,
        }),
    };
    let filling: HashSet<String> = slots
        .values()
        .filter_map(|s| s.via.as_ref().map(|v| v.code.clone()))
        .collect();
    let this_term_codes: HashSet<&str> = this_term.iter().map(|c| c.code.as_str()).collect();
    let mut required_left: Vec<RequiredCourse> = Vec::new();
    if progress.is_some() {
        let corrected = |code: &str| {
            let slot = required.keys().find(|s| fills_slot(s, code));
            let standing = slot.and_then(|s| slots.get(s));
            standing.is_some_and(|s| {
                s.fix.is_some()
                    && s.status != StandingStatus::Left
                    && s.status != StandingStatus::Failed
            })
        };
        for row in &progress_rows {
            let c = &row.course;
            if c.kind != CourseKind::Required
                || required_left.iter().any(|r| r.code == c.code)
                || corrected(&c.code)
            {
                continue;
            }
            let failed = c.status == ProgressCourseStatus::Graded
                && failing_grade(c.grade.as_deref(), d_fails)
                && !this_term_codes.contains(c.code.as_str());
            if c.status != ProgressCourseStatus::NotTaken && !failed {
                continue;
            }
            if let Some(sks) = sks_to_count(&mut unread, &c.code, &c.name, c.sks) {
                required_left.push(RequiredCourse {
                    code: c.code.clone(),
                    name: c.name.clone(),
                    sks,
                    semester: row.semester,
                });
            }
        }
        for (code, standing) in slots.iter() {
            if matches!(standing.fix, Some(CurriculumFix::Mine { .. }))
                && standing.status == StandingStatus::Left
                && !required_left.iter().any(|c| c.code == code)
                && let Some(r) = required.get(code)
            {
                required_left.push(r.clone());
            }
        }
    } else {
        for c in required.values() {
            if matches!(
                slots.get(&c.code).map(|s| s.status),
                Some(StandingStatus::Left | StandingStatus::Failed)
            ) {
                required_left.push(c.clone());
            }
        }
    }

    let required_sks: Option<f64> = curriculum.map(|cur| {
        cur.required
            .iter()
            .map(|c| sks_to_count(&mut unread, &c.code, &c.name, c.sks).unwrap_or(0.0))
            .sum()
    });
    let graduation_sks = curriculum
        .and_then(|c| c.graduation_sks)
        .unwrap_or(DEFAULT_GRADUATION_SKS);
    let elective_rows: Vec<&ProgressRow> = progress_rows
        .iter()
        .filter(|r| is_elective(r.course.kind) && !filling.contains(&r.course.code))
        .collect();
    let sum_rows = |unread: &mut Vec<Unread>, list: &[&ProgressRow]| -> f64 {
        list.iter()
            .map(|r| {
                sks_to_count(unread, &r.course.code, &r.course.name, r.course.sks).unwrap_or(0.0)
            })
            .sum()
    };
    let elective_passed = if progress.is_some() {
        let list: Vec<&ProgressRow> = elective_rows
            .iter()
            .copied()
            .filter(|r| {
                r.course.status == ProgressCourseStatus::Exempt
                    || (r.course.status == ProgressCourseStatus::Graded
                        && passed_grade(letter(r.course.grade.as_deref()), d_fails))
            })
            .collect();
        sum_rows(&mut unread, &list)
    } else {
        graded
            .iter()
            .filter(|(code, g)| {
                !required.has(code)
                    && !filling.contains(*code)
                    && passed_grade(Some(g.grade), d_fails)
            })
            .map(|(code, g)| sks_to_count(&mut unread, code, &g.name, Some(g.sks)).unwrap_or(0.0))
            .sum()
    };
    let elective_in_progress = if progress.is_some() {
        let list: Vec<&ProgressRow> = elective_rows
            .iter()
            .copied()
            .filter(|r| {
                r.course.status == ProgressCourseStatus::InProgress
                    || (r.course.status == ProgressCourseStatus::Graded
                        && letter(r.course.grade.as_deref()).is_none())
            })
            .collect();
        sum_rows(&mut unread, &list)
    } else {
        0.0
    };

    let registration = |kind: SchemeRegistrationKind| {
        curriculum.and_then(|c| {
            c.registrations
                .iter()
                .find(|r| r.kind == kind)
                .map(|r| r.name.to_lowercase())
        })
    };
    let spec_name = registration(SchemeRegistrationKind::Specialization);
    let specialization = curriculum.and_then(|c| {
        c.specializations
            .iter()
            .find(|s| Some(s.name.to_lowercase()) == spec_name)
            .cloned()
    });
    let minors: Vec<MinorOption> = match curriculum.filter(|c| !c.minors.is_empty()) {
        Some(c) => c
            .minors
            .iter()
            .map(|m| MinorOption {
                key: format!("{} · {}", m.program, m.name),
                name: m.name.clone(),
                program: m.program.clone(),
                sks: m.sks,
                note: m.note.clone(),
                courses: m.courses.iter().map(|c| c.code.clone()).collect(),
            })
            .collect(),
        None => catalog
            .map(|c| {
                c.minors
                    .iter()
                    .map(|m| MinorOption {
                        key: format!("{} · {}", m.program, m.name),
                        name: m.name.clone(),
                        program: m.program.clone(),
                        sks: Some(m.sks),
                        note: None,
                        courses: m.courses.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    let minor_name = registration(SchemeRegistrationKind::Minor);
    let program_name = curriculum
        .and_then(|c| c.program.name.clone())
        .filter(|n| !n.is_empty())
        .map(|n| strip_s1(&n));
    let program_id = program_code.clone();
    let passed_sks = progress.and_then(|p| p.sks_passed).unwrap_or_else(|| {
        graded
            .values()
            .filter(|g| passed_grade(Some(g.grade), false))
            .map(|g| g.sks)
            .sum()
    });
    let in_progress_sks = new_sks(&this_term, &graded);
    let by_program: Vec<RequiredCourse> = slots
        .iter()
        .filter(|(_, s)| s.status == StandingStatus::ProgramAdds)
        .filter_map(|(code, _)| required.get(code).cloned())
        .collect();
    let mut program_names: HashMap<String, String> = catalog
        .map(|c| {
            c.programs
                .iter()
                .map(|p| (p.id.clone(), p.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    if let (Some(id), Some(name)) = (&program_id, &program_name) {
        program_names.insert(id.clone(), name.clone());
    }

    StudentRecord {
        d_fails,
        transcript: transcript.cloned(),
        progress: progress.cloned(),
        curriculum: curriculum.cloned(),
        semester_now: term
            .as_deref()
            .and_then(|t| semester_of(t, entry_term.as_deref())),
        term,
        entry_term,
        graduation_sks,
        normal_semesters: curriculum
            .and_then(|c| c.semesters)
            .unwrap_or(DEFAULT_SEMESTERS),
        program: program_id.zip(program_name),
        this_term,
        this_term_dropped: Vec::new(),
        this_term_added: Vec::new(),
        passed_sks,
        in_progress_sks,
        retook_before: rows
            .iter()
            .any(|c| c.attempt > 1.0 || c.standing == Standing::Replaced),
        graded,
        exempt,
        required,
        slots,
        required_left,
        by_program,
        elective_need: required_sks.map(|r| (graduation_sks - r).max(0.0)),
        elective_have: elective_passed + elective_in_progress,
        elective_passed,
        elective_in_progress,
        specialization,
        registered_minor: minors
            .iter()
            .find(|m| Some(m.name.to_lowercase()) == minor_name)
            .map(|m| m.key.clone()),
        minors,
        courses,
        program_names,
        unread,
    }
}

/// "S1 Sistem dan Teknologi Informasi" → "Sistem dan Teknologi Informasi".
fn strip_s1(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.starts_with("s1") {
        let rest = &name[2..];
        if rest.starts_with(char::is_whitespace) {
            return rest.trim_start().to_string();
        }
    }
    name.to_string()
}

/// The IPK the planner starts from: the app's from the rows, else SIX's.
pub fn starting_ipk(record: &StudentRecord) -> Option<f64> {
    record
        .transcript
        .as_ref()
        .and_then(|t| t.ipk.computed.or(t.ipk.six))
}

/// SKS passed as the screens show it: SIX's count, the app's own only without SIX's progress page, None when
/// SIX's can't be read.
pub fn passed_sks(record: &StudentRecord) -> Option<f64> {
    match &record.progress {
        Some(p) if p.sks_passed.is_none() => None,
        _ => Some(record.passed_sks),
    }
}

/// A course's SKS: as its row has it, else as another SIX page or ITB's catalog does.
pub fn known_sks(record: &StudentRecord, code: &str, sks: Option<f64>) -> Option<f64> {
    sks.or_else(|| record.courses.get(code).map(|c| c.sks))
}

pub fn course_info(record: &StudentRecord, code: &str) -> CourseInfo {
    record.courses.get(code).cloned().unwrap_or(CourseInfo {
        code: code.into(),
        name: code.into(),
        sks: 0.0,
        owner: None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseState {
    Passed,
    ThisTerm,
    Exempt,
    Planned,
}

pub fn course_state(record: &StudentRecord, plan: &StudyPlan, code: &str) -> Option<CourseState> {
    if record.this_term.iter().any(|c| c.code == code) {
        return Some(CourseState::ThisTerm);
    }
    if plan
        .terms
        .iter()
        .any(|t| t.courses.iter().any(|c| c.code == code))
    {
        return Some(CourseState::Planned);
    }
    if passed_grade(record.graded.get(code).map(|g| g.grade), record.d_fails) {
        return Some(CourseState::Passed);
    }
    if record.exempt.contains(code) {
        return Some(CourseState::Exempt);
    }
    None
}

// ------------------------------------------------------------ the plan

fn sorted_terms(mut terms: Vec<PlannedTerm>) -> Vec<PlannedTerm> {
    terms.sort_by(|a, b| a.term.cmp(&b.term));
    terms
}

/// The plan as it's kept: the terms still ahead, and this term's what-ifs only while it lasts.
pub fn ahead_plan(plan: &StudyPlan, record: &StudentRecord) -> StudyPlan {
    let ended = plan
        .now
        .as_ref()
        .filter(|now| Some(&now.term) != record.term.as_ref());
    let kept = match ended {
        Some(ended) => {
            let took = |code: &str| {
                record.transcript.as_ref().is_some_and(|t| {
                    t.terms
                        .iter()
                        .any(|t| t.term >= ended.term && t.courses.iter().any(|c| c.code == code))
                })
            };
            let after = record.term.clone().unwrap_or(ended.term.clone());
            ended
                .added
                .iter()
                .filter(|c| !took(&c.code))
                .fold(plan.clone(), |p, c| place_back(&p, c, &after))
        }
        None => plan.clone(),
    };
    let ahead: Vec<PlannedTerm> = match &record.term {
        Some(term) => kept
            .terms
            .iter()
            .filter(|t| t.term > *term)
            .cloned()
            .collect(),
        None => kept.terms.clone(),
    };
    StudyPlan {
        now: if ended.is_none() {
            kept.now.clone()
        } else {
            None
        },
        terms: sorted_terms(ahead),
        ..kept
    }
}

/// The plan as every figure reads it: `ahead_plan`, less what the Student has taken already.
pub fn live_plan(plan: &StudyPlan, record: &StudentRecord) -> StudyPlan {
    let ahead = ahead_plan(plan, record);
    let now: HashSet<&str> = record.this_term.iter().map(|c| c.code.as_str()).collect();
    let taken = |code: &str| {
        now.contains(code)
            || passed_grade(record.graded.get(code).map(|g| g.grade), record.d_fails)
            || record.exempt.contains(code)
    };
    let again =
        |code: &str| record.d_fails && record.graded.get(code).map(|g| g.grade) == Some(Letter::D);
    StudyPlan {
        terms: ahead
            .terms
            .iter()
            .map(|t| PlannedTerm {
                term: t.term.clone(),
                courses: t
                    .courses
                    .iter()
                    .filter(|c| c.retake || !taken(&c.code))
                    .map(|c| {
                        if !c.retake && again(&c.code) {
                            PlannedCourse {
                                retake: true,
                                ..c.clone()
                            }
                        } else {
                            c.clone()
                        }
                    })
                    .collect(),
            })
            .collect(),
        ..ahead
    }
}

/// Whether the plan's what-ifs still change this term.
pub fn has_what_ifs(plan: &StudyPlan, record: &StudentRecord) -> bool {
    let applied = with_what_if(record, plan);
    !applied.this_term_added.is_empty() || !applied.this_term_dropped.is_empty()
}

/// The plan without what-ifs SIX's record has caught up with.
pub fn prune_what_ifs(plan: &StudyPlan, record: &StudentRecord) -> StudyPlan {
    let Some(now) = &plan.now else {
        return plan.clone();
    };
    let in_krs = |code: &str| record.this_term.iter().any(|t| t.code == code);
    let added: Vec<WhatIfCourse> = now
        .added
        .iter()
        .filter(|c| !in_krs(&c.code))
        .cloned()
        .collect();
    let dropped: Vec<String> = now
        .dropped
        .iter()
        .filter(|code| {
            record
                .this_term
                .iter()
                .any(|t| t.code == **code && t.grade.is_none())
        })
        .cloned()
        .collect();
    if added.len() == now.added.len() && dropped.len() == now.dropped.len() {
        return plan.clone();
    }
    let rest = StudyPlan {
        now: None,
        ..plan.clone()
    };
    let kept = now
        .added
        .iter()
        .filter(|c| in_krs(&c.code))
        .fold(rest, |p, c| place_back(&p, c, &now.term));
    if !added.is_empty() || !dropped.is_empty() {
        StudyPlan {
            now: Some(StudyPlanNow {
                term: now.term.clone(),
                added,
                dropped,
            }),
            ..kept
        }
    } else {
        kept
    }
}

/// This term as the Student's what-ifs make it, only in the plan.
pub fn with_what_if(record: &StudentRecord, plan: &StudyPlan) -> StudentRecord {
    let Some(now) = &plan.now else {
        return record.clone();
    };
    if record.term.as_ref() != Some(&now.term) {
        return record.clone();
    }
    let dropped: Vec<TermCourseRecord> = record
        .this_term
        .iter()
        .filter(|c| c.grade.is_none() && now.dropped.contains(&c.code))
        .cloned()
        .collect();
    let added: Vec<TermCourseRecord> = now
        .added
        .iter()
        .filter(|c| !record.this_term.iter().any(|t| t.code == c.code))
        .map(|c| TermCourseRecord {
            code: c.code.clone(),
            name: c.name.clone(),
            sks: c.sks as f64,
            grade: None,
        })
        .collect();
    if dropped.is_empty() && added.is_empty() {
        return record.clone();
    }
    let gone: HashSet<&str> = dropped.iter().map(|c| c.code.as_str()).collect();
    let this_term: Vec<TermCourseRecord> = record
        .this_term
        .iter()
        .filter(|c| !gone.contains(c.code.as_str()))
        .cloned()
        .chain(added.iter().cloned())
        .collect();
    let slot_codes: Vec<String> = record.required.keys().map(String::from).collect();
    let slot_of = |code: &str| {
        slot_codes
            .iter()
            .find(|s| fills_slot(s, code))
            .or_else(|| {
                slot_codes.iter().find(|s| {
                    record
                        .slots
                        .get(s)
                        .and_then(|x| x.via.as_ref())
                        .is_some_and(|v| v.code == code)
                })
            })
            .cloned()
    };
    let mut slots = record.slots.clone();
    let mut required_left = record.required_left.clone();
    for c in &dropped {
        let Some(slot) = slot_of(&c.code) else {
            continue;
        };
        let Some(standing) = slots.get(&slot).cloned() else {
            continue;
        };
        if standing.status != StandingStatus::InProgress
            && standing.status != StandingStatus::Failed
        {
            continue;
        }
        let before = record.graded.get(&c.code);
        if let Some(before) = before
            && passed_grade(Some(before.grade), record.d_fails)
        {
            slots.set(
                &slot,
                SlotStanding {
                    status: StandingStatus::Passed,
                    grade: Some(before.grade.as_str().into()),
                    what_if: Some(WhatIf::LeftOut),
                    ..standing
                },
            );
            continue;
        }
        slots.set(
            &slot,
            match before {
                Some(before) => SlotStanding {
                    status: StandingStatus::Failed,
                    grade: Some(before.grade.as_str().into()),
                    what_if: Some(WhatIf::LeftOut),
                    ..standing
                },
                None => SlotStanding {
                    status: StandingStatus::Left,
                    grade: None,
                    via: None,
                    what_if: Some(WhatIf::LeftOut),
                    ..standing
                },
            },
        );
        if !required_left
            .iter()
            .any(|r| r.code == slot || r.code == c.code)
            && let Some(r) = record.required.get(&slot)
        {
            required_left.push(r.clone());
        }
    }
    for c in &added {
        required_left.retain(|r| r.code != c.code && !fills_slot(&r.code, &c.code));
        let Some(slot) = slot_of(&c.code) else {
            continue;
        };
        let Some(standing) = slots.get(&slot).cloned() else {
            continue;
        };
        if matches!(
            standing.status,
            StandingStatus::Left | StandingStatus::Unlisted | StandingStatus::Failed
        ) {
            slots.set(
                &slot,
                SlotStanding {
                    status: StandingStatus::InProgress,
                    grade: None,
                    via: (c.code != slot).then(|| Via {
                        code: c.code.clone(),
                        name: c.name.clone(),
                    }),
                    what_if: Some(WhatIf::Added),
                    ..standing
                },
            );
        }
    }
    let six_now: HashSet<String> = record
        .progress
        .iter()
        .flat_map(|p| &p.stages)
        .flat_map(|s| &s.semesters)
        .flat_map(|s| &s.courses)
        .filter(|c| {
            is_elective(c.kind)
                && (c.status == ProgressCourseStatus::InProgress
                    || (c.status == ProgressCourseStatus::Graded
                        && letter(c.grade.as_deref()).is_none()))
        })
        .map(|c| c.code.clone())
        .collect();
    let is_required =
        |code: &str| slot_of(code).is_some() || record.required_left.iter().any(|r| r.code == code);
    let elective_in_progress = record.elective_in_progress
        - dropped
            .iter()
            .filter(|c| six_now.contains(&c.code))
            .map(|c| c.sks)
            .sum::<f64>()
        + added
            .iter()
            .filter(|c| {
                !is_required(&c.code)
                    && !passed_grade(record.graded.get(&c.code).map(|g| g.grade), record.d_fails)
            })
            .map(|c| c.sks)
            .sum::<f64>();
    let mut courses = record.courses.clone();
    for c in &added {
        courses.entry(c.code.clone()).or_insert(CourseInfo {
            code: c.code.clone(),
            name: c.name.clone(),
            sks: c.sks,
            owner: None,
        });
    }
    StudentRecord {
        in_progress_sks: new_sks(&this_term, &record.graded),
        retook_before: record.retook_before || added.iter().any(|c| record.graded.has(&c.code)),
        this_term,
        this_term_dropped: dropped,
        this_term_added: added.iter().map(|c| c.code.clone()).collect(),
        slots,
        required_left,
        elective_in_progress,
        elective_have: record.elective_passed + elective_in_progress,
        courses,
        ..record.clone()
    }
}

/// Puts a course tried now back where it was planned.
fn place_back(plan: &StudyPlan, tried: &WhatIfCourse, after: &str) -> StudyPlan {
    let Some(from) = &tried.from else {
        return plan.clone();
    };
    if plan
        .terms
        .iter()
        .any(|t| t.courses.iter().any(|c| c.code == tried.code))
    {
        return plan.clone();
    }
    let later: Vec<&PlannedTerm> = plan
        .terms
        .iter()
        .filter(|t| t.term.as_str() > after)
        .collect();
    let back = if later.iter().any(|t| t.term == from.term) {
        from.term.clone()
    } else {
        later
            .iter()
            .filter(|t| term_kind(&t.term) != TermKind::Short)
            .next_back()
            .map(|t| t.term.clone())
            .unwrap_or_else(|| next_term(after, false))
    };
    let mut terms = plan.terms.clone();
    if !terms.iter().any(|t| t.term == back) {
        terms.push(PlannedTerm {
            term: back.clone(),
            courses: Vec::new(),
        });
        terms = sorted_terms(terms);
    }
    let course = PlannedCourse {
        code: tried.code.clone(),
        name: tried.name.clone(),
        sks: tried.sks,
        grade: from.grade,
        retake: from.retake,
    };
    for t in terms.iter_mut().filter(|t| t.term == back) {
        t.courses.push(course.clone());
    }
    StudyPlan {
        terms,
        ..plan.clone()
    }
}

/// The plan as SIX's own record reads it (Nilai): each course tried this term back where it was planned.
pub fn untried(plan: &StudyPlan) -> StudyPlan {
    match &plan.now {
        Some(now) => now
            .added
            .iter()
            .fold(plan.clone(), |p, c| place_back(&p, c, &now.term)),
        None => plan.clone(),
    }
}

/// Where each planned course sits: code → term.
pub fn planned_codes(plan: &StudyPlan) -> HashMap<String, String> {
    plan.terms
        .iter()
        .flat_map(|t| t.courses.iter().map(|c| (c.code.clone(), t.term.clone())))
        .collect()
}

/// The registered specialization, unless the Student said they aren't continuing it.
pub fn active_specialization<'a>(
    record: &'a StudentRecord,
    plan: &StudyPlan,
) -> Option<&'a CoursePackage> {
    let spec = record.specialization.as_ref()?;
    (!not_continuing(plan, "specialization", &spec.name)).then_some(spec)
}

/// The minor the plan follows, unless the Student said they aren't continuing it.
pub fn active_minor<'a>(record: &'a StudentRecord, plan: &StudyPlan) -> Option<&'a MinorOption> {
    let minor = record
        .minors
        .iter()
        .find(|m| Some(&m.key) == plan.minor.as_ref())?;
    (!not_continuing(plan, "minor", &minor.name)).then_some(minor)
}

fn not_continuing(plan: &StudyPlan, kind: &str, name: &str) -> bool {
    let key = format!("{kind}|{}", name.to_lowercase());
    plan.hidden
        .as_ref()
        .and_then(|h| h.get(&key))
        .is_some_and(|v| v.reason == crate::models::HideReason::NotContinuing)
}

/// A starting plan: the regular semesters up to the program's normal length, each required course left in its
/// recommended semester (or the next one when that has passed), and what the registered specialization still
/// needs in the first. Grades start at the Student's usual level.
pub fn default_plan(record: &StudentRecord) -> StudyPlan {
    let empty = StudyPlan {
        terms: Vec::new(),
        expected: BTreeMap::new(),
        target: None,
        minor: record.registered_minor.clone(),
        now: None,
        hidden: None,
    };
    let Some(current) = &record.term else {
        return empty;
    };
    let grade = nearest_letter(starting_ipk(record));
    let mut terms: Vec<(String, f64)> = Vec::new();
    let mut term = next_term(current, false);
    let mut semester = record.semester_now.map(|s| s + 1.0);
    loop {
        terms.push((term.clone(), semester.unwrap_or(terms.len() as f64 + 1.0)));
        term = next_term(&term, false);
        semester = semester.map(|s| s + 1.0);
        if !semester.is_some_and(|s| s <= record.normal_semesters) {
            break;
        }
    }
    let mut items: Vec<(String, Vec<PlannedCourse>)> =
        terms.iter().map(|(t, _)| (t.clone(), Vec::new())).collect();
    let place = |items: &mut Vec<(String, Vec<PlannedCourse>)>, code: &str, at: &str| {
        let info = course_info(record, code);
        if let Some((_, list)) = items.iter_mut().find(|(t, _)| t == at) {
            list.push(PlannedCourse {
                code: code.into(),
                name: info.name,
                sks: info.sks as i64,
                grade,
                retake: false,
            });
        }
    };
    for course in &record.required_left {
        let at = terms
            .iter()
            .find(|(_, s)| *s >= course.semester)
            .or(terms.last())
            .map(|(t, _)| t.clone())
            .unwrap_or_default();
        place(&mut items, &course.code, &at);
    }
    if let Some(spec) = active_specialization(record, &empty) {
        for course in &spec.courses {
            let taken = passed_grade(
                record.graded.get(&course.code).map(|g| g.grade),
                record.d_fails,
            ) || record.this_term.iter().any(|c| c.code == course.code)
                || items
                    .iter()
                    .any(|(_, list)| list.iter().any(|c| c.code == course.code));
            let Some(sks) = known_sks(record, &course.code, course.sks) else {
                continue;
            };
            if taken {
                continue;
            }
            let at = terms
                .iter()
                .find(|(t, _)| {
                    items
                        .iter()
                        .find(|(x, _)| x == t)
                        .map_or(0.0, |(_, l)| l.iter().map(|c| c.sks as f64).sum::<f64>())
                        + sks
                        <= NORMAL_SKS
                })
                .or(terms.last())
                .map(|(t, _)| t.clone())
                .unwrap_or_default();
            place(&mut items, &course.code, &at);
        }
    }
    StudyPlan {
        terms: items
            .into_iter()
            .map(|(term, courses)| PlannedTerm { term, courses })
            .collect(),
        ..empty
    }
}

// ------------------------------------------------------------ the projection

#[derive(Clone, Debug, PartialEq)]
pub struct ProjectedStep {
    pub term: String,
    pub semester: Option<f64>,
    /// SIX's total for a past term, the courses' for the others.
    pub sks: Option<f64>,
    /// The term's IP, shown as SIX shows it for past terms.
    pub ip: Option<f64>,
    /// The IPK once the term is done.
    pub ipk: Option<f64>,
    /// From expected grades.
    pub projected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need {
    /// Reached whatever the grades still to come.
    Secured,
    /// The average grade points the courses still to be graded need.
    Needs(f64),
    /// Not even straight A's reach it.
    Out,
    /// Nothing is left to grade.
    None,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Projection {
    pub steps: Vec<ProjectedStep>,
    /// The IPK at graduation, as SIX would round it.
    pub final_ipk: Option<f64>,
    /// The semester the Student graduates in.
    pub finish_semester: Option<f64>,
    pub path: Path,
    pub honor: Option<HonorLevel>,
    /// SKS still to be graded.
    pub variable_sks: f64,
    /// The highest IPK still possible: an A in everything still to be graded.
    pub best_ipk: Option<f64>,
    points: f64,
    sks: f64,
}

impl Projection {
    /// The average the rest needs for an IPK.
    pub fn need(&self, target: f64) -> Need {
        if self.variable_sks == 0.0 {
            return Need::None;
        }
        let average = (target * (self.sks + self.variable_sks) - self.points) / self.variable_sks;
        if average <= 1e-9 {
            return Need::Secured;
        }
        if average > 4.0 + 1e-9 || self.best_ipk.is_some_and(|b| b < target) {
            return Need::Out;
        }
        Need::Needs((average * 100.0 - 1e-6).ceil() / 100.0)
    }
}

/// This term's expected grade for a course: the one the Student picked, else their usual level.
pub fn expected_grade(record: &StudentRecord, plan: &StudyPlan, code: &str) -> Letter {
    plan.expected
        .get(code)
        .copied()
        .unwrap_or_else(|| nearest_letter(starting_ipk(record)))
}

fn ipk_with(record: &StudentRecord, targets: &[(String, f64, Letter)]) -> IndexSum {
    let list: Vec<(&str, f64, &str)> = targets
        .iter()
        .map(|(c, s, g)| (c.as_str(), *s, g.as_str()))
        .collect();
    match &record.transcript {
        Some(t) => project_ipk(t, &list),
        None => cumulative_index(list.iter().map(|(c, s, g)| (*c, Some(*s), Some(*g)))),
    }
}

/// The transcript, this term at the grades posted or expected, then each planned semester in order. A retake
/// replaces the older grade, exactly as SIX computes the IPK.
pub fn project(record: &StudentRecord, raw_plan: &StudyPlan) -> Projection {
    let plan = live_plan(raw_plan, record);
    let mut steps = Vec::new();
    let mut attempts: Vec<(String, Option<f64>, Option<String>)> = Vec::new();
    for t in record.transcript.iter().flat_map(|t| &t.terms) {
        if record.term.as_ref().is_some_and(|term| t.term >= *term) {
            break;
        }
        attempts.extend(
            t.courses
                .iter()
                .filter(|c| matches!(c.standing, Standing::Counted | Standing::Replaced))
                .map(|c| (c.code.clone(), c.sks, c.grade.clone())),
        );
        let Some(ip) = t.ip.six.or(t.ip.computed) else {
            continue;
        };
        let ipk = cumulative_index(
            attempts
                .iter()
                .map(|(c, s, g)| (c.as_str(), *s, g.as_deref())),
        )
        .value;
        steps.push(ProjectedStep {
            term: t.term.clone(),
            semester: semester_of(&t.term, record.entry_term.as_deref()),
            sks: t.sks,
            ip: Some(ip),
            ipk,
            projected: false,
        });
    }

    let mut targets: Vec<(String, f64, Letter)> = Vec::new();
    if let Some(term) = &record.term
        && !record.this_term.is_empty()
    {
        let now: Vec<(String, f64, Letter)> = record
            .this_term
            .iter()
            .map(|c| {
                (
                    c.code.clone(),
                    c.sks,
                    c.grade
                        .unwrap_or_else(|| expected_grade(record, &plan, &c.code)),
                )
            })
            .collect();
        targets.extend(now.iter().cloned());
        steps.push(ProjectedStep {
            term: term.clone(),
            semester: record.semester_now,
            sks: Some(now.iter().map(|c| c.1).sum()),
            ip: term_index(now.iter().map(|c| (Some(c.1), Some(c.2.as_str())))).value,
            ipk: ipk_with(record, &targets).value,
            projected: record.this_term.iter().any(|c| c.grade.is_none()),
        });
    }
    for t in &plan.terms {
        targets.extend(
            t.courses
                .iter()
                .map(|c| (c.code.clone(), c.sks as f64, c.grade)),
        );
        steps.push(ProjectedStep {
            term: t.term.clone(),
            semester: semester_of(&t.term, record.entry_term.as_deref()),
            sks: Some(t.courses.iter().map(|c| c.sks as f64).sum()),
            ip: term_index(
                t.courses
                    .iter()
                    .map(|c| (Some(c.sks as f64), Some(c.grade.as_str()))),
            )
            .value,
            ipk: ipk_with(record, &targets).value,
            projected: true,
        });
    }

    let final_ipk = if targets.is_empty() {
        starting_ipk(record)
    } else {
        ipk_with(record, &targets).value
    };
    let last_planned = plan
        .terms
        .iter()
        .rev()
        .find(|t| term_kind(&t.term) != TermKind::Short && !t.courses.is_empty());
    let finish_semester = match last_planned {
        Some(t) => semester_of(&t.term, record.entry_term.as_deref()),
        None if !record.this_term.is_empty() => record.semester_now,
        None => steps.last().and_then(|s| s.semester),
    };
    let path = Path {
        retakes: record.retook_before
            || plan
                .terms
                .iter()
                .any(|t| t.courses.iter().any(|c| c.retake)),
        semesters: finish_semester,
    };

    // Fixed: what's graded and stays. Variable: still to be graded.
    let mut fixed: Ordered<(f64, Letter)> = Ordered::default();
    for (code, g) in record.graded.iter() {
        fixed.set(code, (g.sks, g.grade));
    }
    for c in &record.this_term {
        if let Some(g) = c.grade {
            fixed.set(&c.code, (c.sks, g));
        }
    }
    let mut variable: Ordered<f64> = Ordered::default();
    for c in &record.this_term {
        if c.grade.is_none() {
            variable.set(&c.code, c.sks);
        }
    }
    for t in &plan.terms {
        for c in &t.courses {
            variable.set(&c.code, c.sks as f64);
        }
    }
    for code in variable.keys() {
        fixed.remove(code);
    }
    let (mut points, mut sks) = (0.0, 0.0);
    for (s, g) in fixed.values() {
        points += g.points() * s;
        sks += s;
    }
    let variable_sks: f64 = variable.values().sum();
    let best_ipk = if variable_sks > 0.0 {
        round_index(points + 4.0 * variable_sks, sks + variable_sks)
    } else {
        final_ipk
    };
    Projection {
        steps,
        final_ipk,
        finish_semester,
        path,
        honor: honor_for(final_ipk, path),
        variable_sks,
        best_ipk,
        points,
        sks,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutlookKind {
    Blocked(Blocked),
    Need(Need),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HonorOutlook {
    pub level: HonorLevel,
    pub min: f64,
    pub kind: OutlookKind,
}

/// Each honors level, highest first: reached, what the rest needs, out of reach, or ruled out.
pub fn honors_outlook(projection: &Projection) -> Vec<HonorOutlook> {
    HONORS
        .iter()
        .map(|&(level, min)| HonorOutlook {
            level,
            min,
            kind: match blocked_by(level, projection.path) {
                Some(reason) => OutlookKind::Blocked(reason),
                None => OutlookKind::Need(projection.need(min)),
            },
        })
        .collect()
}

// ------------------------------------------------------------ rules

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleLevel {
    Ok,
    Warn,
    Error,
}

/// What still stands between the plan and graduating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shortfall {
    pub sks: f64,
    pub required: f64,
    pub electives: f64,
    pub other: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    Total {
        level: RuleLevel,
        have: f64,
        need: f64,
    },
    Required {
        level: RuleLevel,
        missing: Vec<String>,
    },
    Electives {
        level: RuleLevel,
        have: f64,
        need: f64,
    },
    Specialization {
        level: RuleLevel,
        name: String,
        missing: Vec<String>,
    },
    Minor {
        level: RuleLevel,
        name: String,
        have: f64,
        need: f64,
    },
    Load {
        level: RuleLevel,
        term: String,
        sks: f64,
        limit: f64,
    },
    Parity {
        level: RuleLevel,
        term: String,
        code: String,
        semester: f64,
    },
    Early {
        level: RuleLevel,
        term: String,
        code: String,
        semester: f64,
    },
    Finish {
        level: RuleLevel,
        semester: f64,
        normal: f64,
        blocked: Option<Shortfall>,
    },
}

impl Rule {
    pub fn level(&self) -> RuleLevel {
        match self {
            Rule::Total { level, .. }
            | Rule::Required { level, .. }
            | Rule::Electives { level, .. }
            | Rule::Specialization { level, .. }
            | Rule::Minor { level, .. }
            | Rule::Load { level, .. }
            | Rule::Parity { level, .. }
            | Rule::Early { level, .. }
            | Rule::Finish { level, .. } => *level,
        }
    }
    pub fn id(&self) -> &'static str {
        match self {
            Rule::Total { .. } => "total",
            Rule::Required { .. } => "required",
            Rule::Electives { .. } => "electives",
            Rule::Specialization { .. } => "specialization",
            Rule::Minor { .. } => "minor",
            Rule::Load { .. } => "load",
            Rule::Parity { .. } => "parity",
            Rule::Early { .. } => "early",
            Rule::Finish { .. } => "finish",
        }
    }
}

/// SKS a minor's courses add up to for the Student: passed, this term or planned.
pub fn minor_coverage(record: &StudentRecord, plan: &StudyPlan, minor: &MinorOption) -> f64 {
    minor
        .courses
        .iter()
        .filter(|code| {
            matches!(
                course_state(record, plan, code),
                Some(CourseState::Passed | CourseState::ThisTerm | CourseState::Planned)
            )
        })
        .map(|code| course_info(record, code).sks)
        .sum()
}

pub fn minor_need(record: &StudentRecord, minor: &MinorOption) -> f64 {
    minor.sks.unwrap_or_else(|| {
        minor
            .courses
            .iter()
            .map(|c| course_info(record, c).sks)
            .sum()
    })
}

/// Every rule the plan is checked against, live.
pub fn check_plan(
    record: &StudentRecord,
    raw_plan: &StudyPlan,
    projection: &Projection,
) -> Vec<Rule> {
    let plan = live_plan(raw_plan, record);
    let planned = planned_codes(&plan);
    let sks = sks_model(record, &plan);
    let mut rules = Vec::new();
    rules.push(Rule::Total {
        level: if sks.short > 0.0 {
            RuleLevel::Error
        } else {
            RuleLevel::Ok
        },
        have: sks.total,
        need: sks.need,
    });
    let missing: Vec<String> = record
        .required_left
        .iter()
        .filter(|c| !planned.contains_key(&c.code))
        .map(|c| c.code.clone())
        .collect();
    rules.push(Rule::Required {
        level: if missing.is_empty() {
            RuleLevel::Ok
        } else {
            RuleLevel::Error
        },
        missing,
    });
    if let Some(need) = record.elective_need {
        rules.push(Rule::Electives {
            level: if sks.electives_short > 0.0 {
                RuleLevel::Error
            } else {
                RuleLevel::Ok
            },
            have: sks.electives_have,
            need,
        });
    }
    if let Some(spec) = &record.specialization {
        let covered = |code: &str| {
            passed_grade(record.graded.get(code).map(|g| g.grade), record.d_fails)
                || record.this_term.iter().any(|c| c.code == code)
                || planned.contains_key(code)
        };
        let gaps: Vec<String> = spec
            .courses
            .iter()
            .filter(|c| !covered(&c.code))
            .map(|c| c.code.clone())
            .collect();
        let covered_sks: f64 = spec
            .courses
            .iter()
            .filter(|c| covered(&c.code))
            .map(|c| known_sks(record, &c.code, c.sks).unwrap_or(0.0))
            .sum();
        let done = gaps.is_empty() || spec.sks.is_some_and(|s| covered_sks >= s);
        rules.push(Rule::Specialization {
            level: if done { RuleLevel::Ok } else { RuleLevel::Warn },
            name: spec.name.clone(),
            missing: if done { Vec::new() } else { gaps },
        });
    }
    if let Some(minor) = active_minor(record, &plan) {
        let need = minor_need(record, minor);
        let have = minor_coverage(record, &plan, minor);
        rules.push(Rule::Minor {
            level: if have >= need {
                RuleLevel::Ok
            } else {
                RuleLevel::Warn
            },
            name: minor.name.clone(),
            have,
            need,
        });
    }
    let what_if = record
        .term
        .clone()
        .filter(|_| has_what_ifs(raw_plan, record));
    let added: HashSet<&str> = record.this_term_added.iter().map(String::as_str).collect();
    let mut terms: Vec<(String, Vec<(String, f64)>)> = Vec::new();
    if let Some(term) = &what_if {
        terms.push((
            term.clone(),
            record
                .this_term
                .iter()
                .map(|c| (c.code.clone(), c.sks))
                .collect(),
        ));
    }
    for t in &plan.terms {
        terms.push((
            t.term.clone(),
            t.courses
                .iter()
                .map(|c| (c.code.clone(), c.sks as f64))
                .collect(),
        ));
    }
    for (term, courses) in &terms {
        let total: f64 = courses.iter().map(|c| c.1).sum();
        let short = term_kind(term) == TermKind::Short;
        let limit = if short { SHORT_SKS } else { MAX_SKS };
        if total > limit {
            rules.push(Rule::Load {
                level: RuleLevel::Error,
                term: term.clone(),
                sks: total,
                limit,
            });
        } else if !short && total > NORMAL_SKS {
            rules.push(Rule::Load {
                level: RuleLevel::Warn,
                term: term.clone(),
                sks: total,
                limit: NORMAL_SKS,
            });
        }
        let semester = semester_of(term, record.entry_term.as_deref());
        if short {
            continue;
        }
        for (code, _) in courses {
            if Some(term) == what_if.as_ref() && !added.contains(code.as_str()) {
                continue;
            }
            let recommended = record.required.get(code).map(|r| r.semester).or_else(|| {
                record
                    .required_left
                    .iter()
                    .find(|r| r.code == *code)
                    .map(|r| r.semester)
            });
            let Some(recommended) = recommended else {
                continue;
            };
            let odd = term_kind(term) == TermKind::Odd;
            if (recommended as i64).rem_euclid(2) != if odd { 1 } else { 0 } {
                rules.push(Rule::Parity {
                    level: RuleLevel::Warn,
                    term: term.clone(),
                    code: code.clone(),
                    semester: recommended,
                });
            } else if semester.is_some_and(|s| s < recommended) {
                rules.push(Rule::Early {
                    level: RuleLevel::Warn,
                    term: term.clone(),
                    code: code.clone(),
                    semester: recommended,
                });
            }
        }
    }
    if let Some(semester) = projection.finish_semester {
        let errors: Vec<&Rule> = rules
            .iter()
            .filter(|r| r.level() == RuleLevel::Error)
            .collect();
        let blocked = (!errors.is_empty()).then(|| {
            let mut s = Shortfall {
                sks: 0.0,
                required: 0.0,
                electives: 0.0,
                other: 0.0,
            };
            for r in &errors {
                match r {
                    Rule::Total { have, need, .. } => s.sks = need - have,
                    Rule::Required { missing, .. } => s.required = missing.len() as f64,
                    Rule::Electives { have, need, .. } => s.electives = need - have,
                    _ => s.other += 1.0,
                }
            }
            s
        });
        rules.push(Rule::Finish {
            level: if blocked.is_some() {
                RuleLevel::Error
            } else if semester <= record.normal_semesters {
                RuleLevel::Ok
            } else {
                RuleLevel::Warn
            },
            semester,
            normal: record.normal_semesters,
            blocked,
        });
    }
    rules
}

// ------------------------------------------------------------ SKS, one count for every screen

#[derive(Clone, Debug, PartialEq)]
pub struct SksModel {
    pub need: f64,
    pub passed: f64,
    pub in_progress: f64,
    pub planned: f64,
    pub by_program: f64,
    pub total: f64,
    pub short: f64,
    pub extra: f64,
    pub electives_have: f64,
    pub electives_short: f64,
}

pub fn sks_model(record: &StudentRecord, raw_plan: &StudyPlan) -> SksModel {
    let plan = live_plan(raw_plan, record);
    let planned = planned_codes(&plan);
    let fresh: Vec<&PlannedCourse> = plan
        .terms
        .iter()
        .flat_map(|t| t.courses.iter().filter(|c| !c.retake))
        .collect();
    let planned_sks: f64 = fresh.iter().map(|c| c.sks as f64).sum();
    let by_program: f64 = record
        .by_program
        .iter()
        .filter(|c| {
            !planned.contains_key(&c.code) && !record.this_term.iter().any(|t| t.code == c.code)
        })
        .map(|c| c.sks)
        .sum();
    let total = record.passed_sks + record.in_progress_sks + planned_sks + by_program;
    let left: HashSet<&str> = record
        .required_left
        .iter()
        .map(|c| c.code.as_str())
        .collect();
    let again: Vec<&PlannedCourse> = plan
        .terms
        .iter()
        .flat_map(|t| {
            t.courses.iter().filter(|c| {
                c.retake
                    && record.d_fails
                    && record.graded.get(&c.code).map(|g| g.grade) == Some(Letter::D)
            })
        })
        .collect();
    let elective_planned: f64 = fresh
        .iter()
        .chain(again.iter())
        .filter(|c| !left.contains(c.code.as_str()) && !record.required.has(&c.code))
        .map(|c| c.sks as f64)
        .sum();
    let electives_have = record.elective_have + elective_planned;
    let need = record.elective_need.unwrap_or(0.0);
    SksModel {
        need: record.graduation_sks,
        passed: record.passed_sks,
        in_progress: record.in_progress_sks,
        planned: planned_sks,
        by_program,
        total,
        short: (record.graduation_sks - total).max(0.0),
        extra: (total - record.graduation_sks).max(0.0),
        electives_have,
        electives_short: if record.elective_need.is_none() {
            0.0
        } else {
            (need - electives_have).max(0.0)
        },
    }
}

// ------------------------------------------------------------ the IPK target

pub const TARGET_MIN: f64 = 2.0;
pub const TARGET_MAX: f64 = 4.0;
/// The quick picks; any other value can be typed.
pub const TARGET_PICKS: [f64; 3] = [3.0, 3.5, 3.75];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Ok(f64),
    Empty,
    Invalid,
}

/// What the Student typed as a target ("3,5" or "3.5").
pub fn parse_target(text: &str) -> Target {
    let clean = text.trim().replacen(',', ".", 1);
    if clean.is_empty() {
        return Target::Empty;
    }
    match clean.parse::<f64>() {
        Ok(v) if v.is_finite() && v >= TARGET_MIN - 1e-9 && v <= TARGET_MAX + 1e-9 => {
            Target::Ok((v * 100.0 + 0.5).floor() / 100.0)
        }
        _ => Target::Invalid,
    }
}

/// The Student's target: theirs, else the next honors line above the IPK.
pub fn target_of(record: &StudentRecord, plan: &StudyPlan) -> f64 {
    if let Some(t) = plan.target
        && (TARGET_MIN..=TARGET_MAX).contains(&t)
    {
        return t;
    }
    let ipk = starting_ipk(record).unwrap_or(0.0);
    [3.0, 3.5, 3.75, 3.85, 4.0]
        .into_iter()
        .find(|v| *v > ipk + 1e-9)
        .unwrap_or(4.0)
}

#[cfg(test)]
mod tests;
