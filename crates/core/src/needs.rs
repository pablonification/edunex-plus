//! Beranda's reasoning (`src/core/needs.ts`): what needs the Student now from both systems ("Perlu perhatianmu"),
//! what today looks like, what's on now, and what changed. Pure: the screen passes in the datasets and the moment
//! ([`HomeWorld`], built by `home_world.rs`).
//!
//! "Needs you" is a list of providers, one per area (Presence, classes, exams, Tasks, announced meetings,
//! attendance, KRS and UKT). Ranking: the band first (now, soon, coming up), then the area in the providers'
//! order, then the soonest moment, so the window closing first is on top.

use crate::academic::{BillUrgency, bill_urgency, krs_windows};
use crate::attendance::{ClassResults, CountLog, is_exam_activity};
use crate::attendance_health::{
    AttendanceHealth, AttendanceInput, AttendanceState, CountedIn, PresenceActivity,
    attendance_health, first_unread_day, lecture_period, open_windows, presence_action,
};
use crate::course_meetings::{
    AnnouncedMeeting, announced_meetings, course_meetings, may_be_in_six,
};
use crate::course_page::{MaterialKind, intro_module, link_is_for, material_kind};
use crate::dates::{self, Zone};
use crate::exams::{Exam, ExamPart, ExamSources, SittingSource, exam_parts, merge_exams};
use crate::js::{locale_compare, sort_by};
use crate::models::{
    AcademicCalendar, Alert, AlertKind, AlertText, AlertTextVarsValue, Announcement, Bill,
    ClassSession, EdunexExam, ExamMark, KrsState, Material, PresenceSession, Route,
    SixCourseAttendance, SourceId, Task, TaskChange, TaskEdit, TaskStatus, UnreadSession,
};
use crate::task_edits::speaking_edit;
use crate::tasks::{
    edited_after_submit, is_open_status, not_open_yet, short_window, takes_answers, task_status,
};
use crate::timetable::{MoveKind, SlotMarks, is_task_window, slot_marks};
use crate::wib::{day_start, week_start, wib_day};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashSet};

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;

/// A class starting this soon is "now": time to go.
pub const STARTING_SOON: f64 = HOUR;
/// Tasks due within these are now / soon; later ones are coming up, as far ahead as the Student looks.
pub const DUE_NOW: f64 = DAY;
const DUE_SOON: f64 = 3.0 * DAY;
/// How far ahead "Sekarang" looks for the next class and "What changed" for a moved one, and how far back.
const AHEAD: f64 = 7.0 * DAY;
const RECENT: f64 = 7.0 * DAY;
/// The Student's default for how many whole days after today "Perlu perhatianmu" looks.
pub const NEEDS_AHEAD: i64 = 7;
/// `Number.MAX_SAFE_INTEGER`, where an item has no moment.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

fn cmp(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or(Ordering::Equal)
}

// ---------------------------------------------------------------- the inputs

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TermCourseFacts {
    pub code: String,
    /// SIX's exact count, when SIX has one.
    #[serde(default)]
    pub six: Option<SixCourseAttendance>,
    /// The Edunex course id, when the course is on Edunex.
    #[serde(default)]
    pub edunex_id: Option<f64>,
    /// The course's attendance target, percent.
    pub target: f64,
}

/// Everything Beranda reasons from. Missing datasets are empty (or None for SIX's timetable).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeWorld {
    pub now: f64,
    #[serde(default)]
    pub term: Option<String>,
    pub courses: Vec<TermCourseFacts>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub presence: BTreeMap<String, Vec<PresenceSession>>,
    #[serde(default)]
    pub materials: BTreeMap<String, Vec<Material>>,
    #[serde(default)]
    pub announcements: BTreeMap<String, Vec<Announcement>>,
    /// SIX's timetable; None while SIX isn't connected (then nothing can be "not in SIX").
    #[serde(default)]
    pub schedule: Option<Vec<ClassSession>>,
    /// The months whose own SIX timetable page was read ("2026-10").
    #[serde(default)]
    pub schedule_months: Option<Vec<String>>,
    /// SIX's meetings the app couldn't read, by day (ADR 0013).
    #[serde(default)]
    pub schedule_unread: Option<Vec<UnreadSession>>,
    #[serde(default)]
    pub exams: Option<BTreeMap<String, Vec<EdunexExam>>>,
    #[serde(default)]
    pub exam_marks: Option<Vec<ExamMark>>,
    #[serde(default)]
    pub calendar: Option<AcademicCalendar>,
    #[serde(default)]
    pub krs: Option<crate::models::KrsPlan>,
    #[serde(default)]
    pub bills: Option<Vec<Bill>>,
    /// False while signed out of SIX.
    #[serde(default)]
    pub six_connected: Option<bool>,
    #[serde(default)]
    pub count_log: Option<CountLog>,
    #[serde(default)]
    pub class_results: Option<ClassResults>,
    #[serde(default)]
    pub task_edits: Option<Vec<TaskEdit>>,
    /// How many whole days after today "Perlu perhatianmu" looks (Settings).
    #[serde(default)]
    pub needs_ahead: Option<i64>,
    /// This computer's clock, for the range's whole days and the times in change text.
    #[serde(skip)]
    pub zone: Zone,
}

/// What every provider shares, worked out once.
#[derive(Debug, Clone)]
pub struct HomeContext {
    pub world: HomeWorld,
    /// Each course's health, in the courses' order.
    pub health: Vec<(String, AttendanceHealth)>,
    /// ITB's calendar gave the last lecture day.
    pub uses_calendar: bool,
    marks: SlotMarks,
}

impl std::ops::Deref for HomeContext {
    type Target = HomeWorld;
    fn deref(&self) -> &HomeWorld {
        &self.world
    }
}

impl HomeContext {
    pub fn health_of(&self, code: &str) -> Option<&AttendanceHealth> {
        self.health.iter().find(|(c, _)| c == code).map(|(_, h)| h)
    }

    fn schedule(&self) -> &[ClassSession] {
        self.world.schedule.as_deref().unwrap_or(&[])
    }

    fn unread(&self) -> &[UnreadSession] {
        self.world.schedule_unread.as_deref().unwrap_or(&[])
    }
}

pub fn home_context(world: HomeWorld) -> HomeContext {
    let period = lecture_period(world.calendar.as_ref(), world.term.as_deref(), world.now);
    let schedule = world.schedule.as_deref().unwrap_or(&[]);
    let health = world
        .courses
        .iter()
        .map(|course| {
            let presence = world
                .presence
                .get(&course.code)
                .map_or(&[][..], Vec::as_slice);
            let health = attendance_health(AttendanceInput {
                code: &course.code,
                six: course.six.as_ref(),
                six_connected: world.six_connected != Some(false),
                presence,
                schedule,
                period: period.as_ref(),
                target: course.target,
                now: world.now,
            });
            (course.code.clone(), health)
        })
        .collect();
    let marks = slot_marks(schedule);
    HomeContext {
        uses_calendar: period.is_some(),
        health,
        marks,
        world,
    }
}

// ---------------------------------------------------------------- the items

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Band {
    Now,
    Soon,
    Later,
}

impl Band {
    pub fn key(self) -> &'static str {
        match self {
            Band::Now => "now",
            Band::Soon => "soon",
            Band::Later => "later",
        }
    }
    fn order(self) -> u8 {
        match self {
            Band::Now => 0,
            Band::Soon => 1,
            Band::Later => 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NeedSource {
    Edunex,
    Six,
    Itb,
}

impl NeedSource {
    pub fn key(self) -> &'static str {
        match self {
            NeedSource::Edunex => "edunex",
            NeedSource::Six => "six",
            NeedSource::Itb => "itb",
        }
    }
}

/// Where the browser opens a page: Edunex, SIX, or the lecturer's online-class link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Edunex,
    Six,
    Link,
}

/// The one thing to do: a screen of the app, or an official page in the browser.
#[derive(Debug, Clone, PartialEq)]
pub enum NeedAction {
    Go(Route),
    Open { url: String, via: Via },
}

/// How a SIX meeting differs from its course's usual weekly slot.
#[derive(Debug, Clone, PartialEq)]
pub struct SlotChange {
    /// The usual time, when this one differs: the usual slot on its own day that week.
    pub usual_start: Option<f64>,
    pub usual_end: Option<f64>,
    /// The usual room, when this one differs.
    pub usual_room: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Overlap {
    pub code: String,
    pub from: f64,
    pub to: f64,
}

/// What a class has on top of SIX's time and room.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassFacts {
    pub session: ClassSession,
    pub live: bool,
    pub counted_in: CountedIn,
    pub health: Option<AttendanceHealth>,
    pub absences_left: Option<f64>,
    pub state: AttendanceState,
    /// Different from the course's usual weekly slot.
    pub moved: Option<SlotChange>,
    /// The online-class link posted for it.
    pub link: Option<String>,
    /// Another course's class whose time overlaps this one, and the shared part.
    pub overlap: Option<Overlap>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskReason {
    Returned,
    Overdue,
    Short,
    Due,
    Edited,
}

impl TaskReason {
    pub fn key(self) -> &'static str {
        match self {
            TaskReason::Returned => "returned",
            TaskReason::Overdue => "overdue",
            TaskReason::Short => "short",
            TaskReason::Due => "due",
            TaskReason::Edited => "edited",
        }
    }
}

/// When and where an exam is sat: SIX's session (with its room) or Edunex's dated exam.
#[derive(Debug, Clone, PartialEq)]
pub struct ExamSitting {
    pub start: f64,
    /// None when Edunex gives only the start.
    pub end: Option<f64>,
    pub room: Option<String>,
    pub source: SittingSource,
}

// A screenful of items, made once per snapshot: their sizes don't matter, and boxing would only add noise.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum NeedFacts {
    Presence {
        session: PresenceSession,
        open: bool,
        activity: PresenceActivity,
        /// The Task to hand in, for Answer Assignment.
        task: Option<Task>,
        counted_in: CountedIn,
        /// The class it's for, from SIX.
        class: Option<ClassSession>,
        /// That class is off its usual slot.
        class_moved: Option<SlotChange>,
    },
    Class(Box<ClassFacts>),
    Task {
        task: Task,
        reason: TaskReason,
        draft: bool,
        /// For "edited": the edit it's about (the newest that changed something).
        edit_at: Option<f64>,
    },
    Attendance {
        health: AttendanceHealth,
    },
    Meeting {
        meeting: AnnouncedMeeting,
        /// On a day with a class SIX shows that the app couldn't read: never said to be missing from SIX.
        maybe_in_six: bool,
    },
    Exam {
        exam: Box<Exam>,
        sitting: ExamSitting,
        /// SIX and Edunex give the sitting on different days.
        disagree: bool,
        /// The take-home's deadline, when it's due on another day than SIX's sitting.
        take_home_due: Option<f64>,
        /// An Edunex exam open for days: due at its close (`sitting.end`).
        window: bool,
    },
    Krs {
        closes_at: f64,
        open: bool,
    },
    Bill {
        bill: Bill,
        overdue: bool,
    },
}

impl NeedFacts {
    pub fn kind(&self) -> &'static str {
        match self {
            NeedFacts::Presence { .. } => "presence",
            NeedFacts::Class(_) => "class",
            NeedFacts::Task { .. } => "task",
            NeedFacts::Attendance { .. } => "attendance",
            NeedFacts::Meeting { .. } => "meeting",
            NeedFacts::Exam { .. } => "exam",
            NeedFacts::Krs { .. } => "krs",
            NeedFacts::Bill { .. } => "bill",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Need {
    /// Stable, so the screen keeps its place between ticks.
    pub id: String,
    pub course: Option<String>,
    pub band: Band,
    /// 1 for the top item; 0 before ranking (a provider's draft).
    pub rank: usize,
    /// The moment it's about (closes, starts, due), for ordering and "in 3 hours".
    pub at: Option<f64>,
    pub sources: Vec<NeedSource>,
    pub action: NeedAction,
    pub facts: NeedFacts,
}

/// A provider: one area of "Needs you".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Presence,
    Class,
    Exam,
    Task,
    Meeting,
    Attendance,
    Academic,
}

/// In ranking order within a band.
pub const PROVIDERS: [Provider; 7] = [
    Provider::Presence,
    Provider::Class,
    Provider::Exam,
    Provider::Task,
    Provider::Meeting,
    Provider::Attendance,
    Provider::Academic,
];

impl Provider {
    /// The first kind it gives, for the ranking.
    pub fn area(self) -> &'static str {
        match self {
            Provider::Presence => "presence",
            Provider::Class => "class",
            Provider::Exam => "exam",
            Provider::Task => "task",
            Provider::Meeting => "meeting",
            Provider::Attendance => "attendance",
            Provider::Academic => "krs",
        }
    }

    pub fn needs(self, context: &HomeContext) -> Vec<Need> {
        match self {
            Provider::Presence => presence_needs(context),
            Provider::Class => class_needs(context),
            Provider::Exam => exam_needs(context),
            Provider::Task => task_needs(context),
            Provider::Meeting => meeting_needs(context),
            Provider::Attendance => attendance_needs(context),
            Provider::Academic => academic_needs(context),
        }
    }
}

/// Every item from every provider, ranked.
pub fn needs_you(context: &HomeContext, providers: &[Provider]) -> Vec<Need> {
    let area = |kind: &str| -> usize {
        let kind = if kind == "bill" && providers.iter().any(|p| p.area() == "krs") {
            "krs"
        } else {
            kind
        };
        providers
            .iter()
            .position(|p| p.area() == kind)
            .unwrap_or(providers.len())
    };
    let mut all: Vec<Need> = providers.iter().flat_map(|p| p.needs(context)).collect();
    sort_by(&mut all, &|a: &Need, b: &Need| {
        a.band
            .order()
            .cmp(&b.band.order())
            .then(area(a.facts.kind()).cmp(&area(b.facts.kind())))
            .then(cmp(a.at.unwrap_or(MAX_SAFE), b.at.unwrap_or(MAX_SAFE)))
            .then_with(|| locale_compare(&a.id, &b.id))
    });
    ranked(all)
}

fn ranked(needs: Vec<Need>) -> Vec<Need> {
    needs
        .into_iter()
        .enumerate()
        .map(|(i, need)| Need {
            rank: i + 1,
            ..need
        })
        .collect()
}

/// How far "Perlu perhatianmu" looks: today and `days` more, whole days on this computer's clock.
#[derive(Debug, Clone, PartialEq)]
pub struct NeedsRange {
    pub days: i64,
    /// The start of the day after its last.
    pub until: f64,
    /// The soonest thing due within it, listed there or not; None when nothing is.
    pub next: Option<f64>,
}

fn range_end(world: &HomeWorld) -> f64 {
    dates::local_day_start(
        &world.zone,
        world.now,
        world.needs_ahead.unwrap_or(NEEDS_AHEAD) + 1,
    )
}

pub fn needs_range(context: &HomeContext) -> NeedsRange {
    let now = context.now;
    let until = range_end(context);
    let to_hand_in = context.tasks.iter().filter_map(|task| {
        let status = task_status(task, now);
        matches!(
            status,
            TaskStatus::NotStarted | TaskStatus::Draft | TaskStatus::Returned
        )
        .then_some(task.due_at)
        .flatten()
    });
    let listed: Vec<f64> = exam_needs(context)
        .into_iter()
        .chain(academic_needs(context))
        .filter_map(|n| n.at)
        .collect();
    let next = to_hand_in
        .chain(listed)
        .filter(|at| *at > now && *at < until)
        .fold(None, |min: Option<f64>, at| {
            Some(min.map_or(at, |m| m.min(at)))
        });
    NeedsRange {
        days: context.needs_ahead.unwrap_or(NEEDS_AHEAD),
        until,
        next,
    }
}

// ---------------------------------------------------------------- shared facts

fn course_of<'a>(context: &'a HomeContext, code: &str) -> Option<&'a TermCourseFacts> {
    context.courses.iter().find(|c| c.code == code)
}

/// The SIX class a Presence session is for, paired as the course page pairs them: by the session's own class.
fn class_of_window(
    context: &HomeContext,
    code: &str,
    session: &PresenceSession,
) -> Option<ClassSession> {
    let presence = context.presence.get(code).map_or(&[][..], Vec::as_slice);
    course_meetings(code, presence, context.schedule.as_deref(), &[], &[], &[])
        .into_iter()
        .find(|m| m.presence.as_ref().is_some_and(|p| p.id == session.id))
        .and_then(|m| m.six)
}

fn course_route(code: &str, tab: &str) -> NeedAction {
    NeedAction::Go(Route::Course {
        code: code.to_string(),
        tab: Some(tab.to_string()),
        module: None,
    })
}

/// The course's page in the app, or Presensi for a course only in SIX.
fn class_action(context: &HomeContext, code: &str) -> NeedAction {
    if course_of(context, code).is_some_and(|c| c.edunex_id.is_some()) {
        course_route(code, "meetings")
    } else {
        NeedAction::Go(Route::Presence {})
    }
}

/// How a SIX meeting differs from its course's usual weekly slot, by Jadwal's rule (`slotMarks`).
pub fn slot_change_in(marks: &SlotMarks, session: &ClassSession) -> Option<SlotChange> {
    let moved = marks.moved.get(&session.id)?;
    let retimed = moved.kinds.contains(&MoveKind::Time) || moved.kinds.contains(&MoveKind::Day);
    let usual_day =
        day_start(&week_start(&wib_day(session.start))) + moved.usual.weekday as f64 * DAY;
    Some(SlotChange {
        usual_start: retimed.then_some(usual_day + moved.usual.start * MINUTE),
        usual_end: retimed.then_some(usual_day + moved.usual.end * MINUTE),
        usual_room: if moved.kinds.contains(&MoveKind::Room) {
            moved.usual.room.clone()
        } else {
            None
        },
    })
}

/// `slotChange` against a whole timetable.
pub fn slot_change(session: &ClassSession, schedule: &[ClassSession]) -> Option<SlotChange> {
    slot_change_in(&slot_marks(schedule), session)
}

/// A meeting announced in Edunex text, with the moment the text was posted.
#[derive(Debug, Clone, PartialEq)]
struct Announced {
    meeting: AnnouncedMeeting,
    posted_at: Option<f64>,
}

fn announced(context: &HomeContext, code: &str) -> Vec<Announced> {
    let materials = context.materials.get(code).map_or(&[][..], Vec::as_slice);
    let announcements = context
        .announcements
        .get(code)
        .map_or(&[][..], Vec::as_slice);
    let meetings = announced_meetings(materials, announcements);
    let posts: Vec<(Vec<AnnouncedMeeting>, Option<f64>)> = materials
        .iter()
        .filter(|m| material_kind(&m.r#type) == MaterialKind::Note)
        .map(|m| {
            (
                announced_meetings(std::slice::from_ref(m), &[]),
                m.updated_at.or(m.posted_at),
            )
        })
        .chain(announcements.iter().map(|a| {
            (
                announced_meetings(&[], std::slice::from_ref(a)),
                a.posted_at,
            )
        }))
        .collect();
    meetings
        .into_iter()
        .map(|meeting| {
            let posted_at = posts
                .iter()
                .filter(|(found, _)| found.iter().any(|m| m.start == meeting.start))
                .fold(None, |latest: Option<f64>, (_, at)| match (at, latest) {
                    (Some(at), Some(l)) if *at > l => Some(*at),
                    (Some(at), None) => Some(*at),
                    _ => latest,
                });
            Announced { meeting, posted_at }
        })
        .collect()
}

/// Announced meetings SIX's timetable doesn't list, in a month whose own SIX page was read (SIX connected only).
fn only_in_edunex(context: &HomeContext, code: &str) -> Vec<Announced> {
    let Some(schedule) = &context.schedule else {
        return Vec::new();
    };
    let read: HashSet<&str> = context
        .schedule_months
        .iter()
        .flatten()
        .map(String::as_str)
        .collect();
    let six_days: HashSet<String> = schedule
        .iter()
        .filter(|s| s.course_code == code)
        .map(|s| wib_day(s.start))
        .collect();
    announced(context, code)
        .into_iter()
        .filter(|a| {
            let day = wib_day(a.meeting.start);
            read.contains(&day[..7.min(day.len())]) && !six_days.contains(&day)
        })
        .collect()
}

/// The online-class link for a class on a day: the one posted for that meeting in Edunex text, else the newest
/// online-class material that is for that day. None otherwise.
pub fn class_link(context: &HomeContext, code: &str, start: f64) -> Option<String> {
    let day = wib_day(start);
    if let Some(found) = announced(context, code)
        .into_iter()
        .find(|a| wib_day(a.meeting.start) == day && a.meeting.link.is_some())
    {
        return found.meeting.link;
    }
    let mut vicons: Vec<&Material> = context
        .materials
        .get(code)
        .into_iter()
        .flatten()
        .filter(|m| {
            material_kind(&m.r#type) == MaterialKind::Vicon
                && m.content
                    .as_deref()
                    .is_some_and(|c| c.starts_with("https://"))
                && link_is_for(m, &day)
        })
        .collect();
    let at = |m: &Material| m.updated_at.or(m.posted_at).unwrap_or(0.0);
    sort_by(&mut vicons, &|a: &&Material, b: &&Material| {
        cmp(at(b), at(a))
    });
    vicons.first().and_then(|m| m.content.clone())
}

/// A class with what Beranda and its sheet say about it.
pub fn class_facts(context: &HomeContext, session: &ClassSession) -> ClassFacts {
    let health = context.health_of(&session.course_code);
    ClassFacts {
        session: session.clone(),
        live: session.start <= context.now && context.now < session.end,
        counted_in: health.map_or(CountedIn::Unknown, |h| h.counted_in),
        health: health.cloned(),
        absences_left: health.and_then(|h| h.absences_left),
        state: health.map_or(AttendanceState::Unknown, |h| h.state),
        moved: slot_change_in(&context.marks, session),
        link: class_link(context, &session.course_code, session.start),
        overlap: overlap_with(session, context.schedule()),
    }
}

fn overlap_with(session: &ClassSession, schedule: &[ClassSession]) -> Option<Overlap> {
    schedule
        .iter()
        .find(|s| {
            s.course_code != session.course_code && s.start < session.end && session.start < s.end
        })
        .map(|other| Overlap {
            code: other.course_code.clone(),
            from: session.start.max(other.start),
            to: session.end.min(other.end),
        })
}

fn today(context: &HomeContext) -> String {
    wib_day(context.now)
}

/// SIX's meetings today that haven't ended.
fn classes_left_today(context: &HomeContext) -> Vec<&ClassSession> {
    let day = today(context);
    context
        .schedule()
        .iter()
        .filter(|s| wib_day(s.start) == day && s.end > context.now)
        .collect()
}

/// Where a course's attendance counts. Signed out of SIX, even a course with no window closed can't be said.
fn counted_here(context: &HomeContext, code: &str) -> CountedIn {
    if context.six_connected == Some(false) {
        CountedIn::NoSix
    } else {
        context
            .health_of(code)
            .map_or(CountedIn::Unknown, |h| h.counted_in)
    }
}

/// The Tasks a Presence window open now or coming up asks to hand in: the Presence item speaks for them.
fn presence_tasks(context: &HomeContext) -> HashSet<u64> {
    let until = range_end(context);
    let mut ids = HashSet::new();
    for sessions in context.presence.values() {
        for session in sessions {
            if session.closes_at <= context.now
                || session.opens_at >= until
                || session.recorded.as_ref().is_some_and(|r| r.present)
            {
                continue;
            }
            if let Some(task) = presence_action(session, &context.tasks).task {
                ids.insert(task.id.to_bits());
            }
        }
    }
    ids
}

// ---------------------------------------------------------------- providers

/// Edunex Presence: a window open now, and a coming window that counts only by a specific action.
fn presence_needs(context: &HomeContext) -> Vec<Need> {
    let now = context.now;
    let mut out = Vec::new();
    let facts = |code: &str, session: &PresenceSession| {
        let action = presence_action(session, &context.tasks);
        let live = class_of_window(context, code, session);
        let moved = live
            .as_ref()
            .and_then(|l| slot_change_in(&context.marks, l));
        (action, live, counted_here(context, code), moved)
    };
    for (code, session) in open_windows(&context.presence, now) {
        let (action, live, counted_in, moved) = facts(&code, &session);
        out.push(Need {
            id: format!("presence:{}", num(session.id)),
            course: Some(code.clone()),
            band: Band::Now,
            rank: 0,
            at: Some(session.closes_at),
            sources: if live.is_some() {
                vec![NeedSource::Edunex, NeedSource::Six]
            } else {
                vec![NeedSource::Edunex]
            },
            action: NeedAction::Open {
                url: action.url.clone(),
                via: Via::Edunex,
            },
            facts: NeedFacts::Presence {
                session,
                open: true,
                activity: action.activity,
                task: action.task,
                counted_in,
                class: live,
                class_moved: moved,
            },
        });
    }
    let until = range_end(context);
    for (code, sessions) in &context.presence {
        for session in sessions {
            if session.opens_at <= now
                || session.opens_at >= until
                || session.recorded.as_ref().is_some_and(|r| r.present)
            {
                continue;
            }
            let (action, live, counted_in, moved) = facts(code, session);
            // Viewing the course is every week's default: said once it opens, not a week ahead.
            if action.activity == PresenceActivity::Course {
                continue;
            }
            out.push(Need {
                id: format!("presence:{}", num(session.id)),
                course: Some(code.clone()),
                band: if session.opens_at - now <= DAY {
                    Band::Soon
                } else {
                    Band::Later
                },
                rank: 0,
                at: Some(session.opens_at),
                sources: vec![NeedSource::Edunex],
                action: match &action.task {
                    Some(task) => NeedAction::Go(Route::Task { task_id: task.id }),
                    None => NeedAction::Open {
                        url: action.url.clone(),
                        via: Via::Edunex,
                    },
                },
                facts: NeedFacts::Presence {
                    session: session.clone(),
                    open: false,
                    activity: action.activity,
                    task: action.task,
                    counted_in,
                    class: live,
                    class_moved: moved,
                },
            });
        }
    }
    out
}

/// SIX's classes today: one on or starting within the hour, and one later today the Student can't afford to miss
/// or that moved from its usual slot. A class with an Edunex window open is the Presence item; an exam the exam's.
fn class_needs(context: &HomeContext) -> Vec<Need> {
    let now = context.now;
    let windows = open_windows(&context.presence, now);
    let with_window = |s: &ClassSession| {
        windows.iter().any(|(code, w)| {
            *code == s.course_code
                && class_of_window(context, code, w).is_some_and(|c| c.id == s.id)
        })
    };
    let mut out = Vec::new();
    for session in classes_left_today(context) {
        if with_window(session) || is_exam_activity(&session.activity) {
            continue;
        }
        let facts = class_facts(context, session);
        let close = session.start <= now + STARTING_SOON;
        let notable = facts.state == AttendanceState::None || facts.moved.is_some();
        if !close && !notable {
            continue;
        }
        let both =
            matches!(facts.counted_in, CountedIn::Edunex | CountedIn::Both) || facts.link.is_some();
        out.push(Need {
            id: format!("class:{}", session.id),
            course: Some(session.course_code.clone()),
            band: if close { Band::Now } else { Band::Soon },
            rank: 0,
            at: Some(session.start),
            sources: if both {
                vec![NeedSource::Six, NeedSource::Edunex]
            } else {
                vec![NeedSource::Six]
            },
            action: match &facts.link {
                Some(link) => NeedAction::Open {
                    url: link.clone(),
                    via: Via::Link,
                },
                None => class_action(context, &session.course_code),
            },
            facts: NeedFacts::Class(Box::new(facts)),
        });
    }
    out
}

/// Tasks to hand in, and a Task the lecturer edited after the Student handed it in, in the last week.
fn task_needs(context: &HomeContext) -> Vec<Need> {
    let via_presence = presence_tasks(context);
    let until = range_end(context);
    context
        .tasks
        .iter()
        .filter(|t| !via_presence.contains(&t.id.to_bits()))
        .filter_map(|t| task_need(t, context.now, context.task_edits.as_deref(), until))
        .collect()
}

/// A Task's own item, whatever else speaks for it; None when it needs nothing. `until`: where the range ends.
pub fn task_need(task: &Task, now: f64, edits: Option<&[TaskEdit]>, until: f64) -> Option<Need> {
    let status = task_status(task, now);
    let base =
        |id: String, band: Band, reason: TaskReason, draft: bool, edit_at: Option<f64>| Need {
            id,
            course: Some(task.course_code.clone()),
            band,
            rank: 0,
            at: task.due_at,
            sources: vec![NeedSource::Edunex],
            action: NeedAction::Go(Route::Task { task_id: task.id }),
            facts: NeedFacts::Task {
                task: task.clone(),
                reason,
                draft,
                edit_at,
            },
        };
    // The edit that speaks: a re-save that changed nothing compared doesn't hide the change before it.
    let speaking = speaking_edit(task, edits.unwrap_or(&[]));
    let edit_at = speaking.as_ref().map(|e| e.at).or(task.edited_at);
    if edited_after_submit(task)
        && let Some(edit_at) = edit_at
        && edit_at <= now
        && now - edit_at < RECENT
        && speaking.as_ref().is_none_or(|e| !e.changes.is_empty())
    {
        let still_open = task.due_at.is_none_or(|d| d > now) || task.late_allowed;
        let band = if still_open && !task.closed {
            Band::Now
        } else {
            Band::Soon
        };
        return Some(base(
            format!("task:{}:edited", num(task.id)),
            band,
            TaskReason::Edited,
            false,
            Some(edit_at),
        ));
    }
    if !is_open_status(status) || not_open_yet(task, now) || !takes_answers(task, now) {
        return None;
    }
    let id = format!("task:{}", num(task.id));
    let draft = status == TaskStatus::Draft;
    if status == TaskStatus::Returned {
        return Some(base(id, Band::Now, TaskReason::Returned, false, None));
    }
    if status == TaskStatus::Overdue {
        return Some(base(id, Band::Now, TaskReason::Overdue, draft, None));
    }
    let due = task.due_at?;
    let left = due - now;
    if short_window(task).is_some() && left <= DUE_SOON {
        return Some(base(id, Band::Now, TaskReason::Short, draft, None));
    }
    if due >= until {
        return None;
    }
    let band = if left <= DUE_NOW {
        Band::Now
    } else if left <= DUE_SOON {
        Band::Soon
    } else {
        Band::Later
    };
    Some(base(id, band, TaskReason::Due, draft, None))
}

/// The deadlines "Hari ini" shows (today's and tomorrow's), as the items they are in "Perlu perhatianmu".
pub fn due_items(context: &HomeContext, plan: &TodayPlan) -> Vec<Need> {
    let via_presence = presence_tasks(context);
    let until = range_end(context);
    plan.due
        .iter()
        .filter(|t| !via_presence.contains(&t.id.to_bits()))
        .filter_map(|t| task_need(t, context.now, context.task_edits.as_deref(), until))
        .collect()
}

/// Meetings announced only in Edunex text, not on SIX's timetable, within the range.
fn meeting_needs(context: &HomeContext) -> Vec<Need> {
    let now = context.now;
    let until = range_end(context);
    let mut out = Vec::new();
    for course in &context.courses {
        for a in only_in_edunex(context, &course.code) {
            let meeting = a.meeting;
            if !(meeting.end > now && meeting.start < until) {
                continue;
            }
            let band = if meeting.start <= now + STARTING_SOON {
                Band::Now
            } else if meeting.start - now <= 2.0 * DAY {
                Band::Soon
            } else {
                Band::Later
            };
            out.push(Need {
                id: format!("meeting:{}:{}", course.code, num(meeting.start)),
                course: Some(course.code.clone()),
                band,
                rank: 0,
                at: Some(meeting.start),
                sources: vec![NeedSource::Edunex],
                action: match &meeting.link {
                    Some(link) => NeedAction::Open {
                        url: link.clone(),
                        via: Via::Link,
                    },
                    None => course_route(&course.code, "meetings"),
                },
                facts: NeedFacts::Meeting {
                    maybe_in_six: may_be_in_six(context.unread(), &course.code, meeting.start),
                    meeting,
                },
            });
        }
    }
    out
}

/// The eve-of-class warning starts this long into the WIB day before the class.
const EVE_FROM: f64 = 7.0 * HOUR;

/// SIX's count leaves no absences, or the target can't be reached anymore.
fn attendance_needs(context: &HomeContext) -> Vec<Need> {
    let meets_today: HashSet<&str> = classes_left_today(context)
        .into_iter()
        .filter(|s| !is_exam_activity(&s.activity))
        .map(|s| s.course_code.as_str())
        .collect();
    let day = today(context);
    let eve = context.now >= day_start(&day) + EVE_FROM;
    let mut out = Vec::new();
    for course in &context.courses {
        let Some(health) = context.health_of(&course.code) else {
            continue;
        };
        let none = health.state == AttendanceState::None;
        if !(none || health.state == AttendanceState::Out)
            || (none && meets_today.contains(course.code.as_str()))
        {
            continue;
        }
        let next = health.left.upcoming.first().map(|u| u.start);
        if none
            && let Some(next) = next
            && !(eve && wib_day(next - DAY) == day)
        {
            continue;
        }
        out.push(Need {
            id: format!("attendance:{}:{}", course.code, state_key(health.state)),
            course: Some(course.code.clone()),
            band: Band::Soon,
            rank: 0,
            at: if none {
                next
            } else {
                health.left.next.as_ref().map(|s| s.start)
            },
            sources: if context.uses_calendar {
                vec![NeedSource::Six, NeedSource::Itb]
            } else {
                vec![NeedSource::Six]
            },
            action: NeedAction::Go(Route::Presence {}),
            facts: NeedFacts::Attendance {
                health: health.clone(),
            },
        });
    }
    out
}

/// Exams within the range, each at its next sitting.
fn exam_needs(context: &HomeContext) -> Vec<Need> {
    let now = context.now;
    let codes: Vec<String> = context.courses.iter().map(|c| c.code.clone()).collect();
    let exams = merge_exams(&ExamSources {
        schedule: Some(context.schedule()),
        edunex_exams: context.exams.as_ref(),
        tasks: Some(&context.tasks),
        courses: Some(&codes),
        now,
        ..ExamSources::default()
    });
    let until = range_end(context);
    let marks = context.exam_marks.as_deref().unwrap_or(&[]);
    let mut out = Vec::new();
    for exam in exams {
        let Some(part) = exam_parts(&exam, now, marks)
            .into_iter()
            .find(|p| !matches!(p, ExamPart::TakeHome { .. }))
        else {
            continue;
        };
        let Some(at) = part.at() else { continue };
        if at >= until {
            continue;
        }
        let (sitting, window) = match &part {
            ExamPart::Window { at, opens_at, .. } => (
                ExamSitting {
                    start: opens_at.unwrap_or(*at),
                    end: Some(*at),
                    room: None,
                    source: SittingSource::Edunex,
                },
                true,
            ),
            ExamPart::Sitting {
                at,
                end,
                source,
                room,
                ..
            } => (
                ExamSitting {
                    start: *at,
                    end: *end,
                    room: room.clone(),
                    source: *source,
                },
                false,
            ),
            ExamPart::TakeHome { .. } => continue,
        };
        let left = at - now;
        let mut sources = Vec::new();
        if !exam.six.is_empty() {
            sources.push(NeedSource::Six);
        }
        if !exam.edunex.is_empty() || !exam.tasks.is_empty() {
            sources.push(NeedSource::Edunex);
        }
        let band = if left <= DUE_NOW {
            Band::Now
        } else if left <= DUE_SOON || exam.disagree {
            Band::Soon
        } else {
            Band::Later
        };
        out.push(Need {
            id: format!("exam:{}", exam.id),
            course: Some(exam.course_code.clone()),
            band,
            rank: 0,
            at: Some(at),
            sources,
            action: NeedAction::Go(Route::Exam {
                exam_id: exam.id.clone(),
            }),
            facts: NeedFacts::Exam {
                disagree: exam.disagree,
                take_home_due: if sitting.source == SittingSource::Six {
                    exam.take_home_apart
                } else {
                    None
                },
                sitting,
                window,
                exam: Box::new(exam),
            },
        });
    }
    out
}

/// SIX's study-plan steps the Student must take: a KRS not sent while ITB's DRS window is open or opens within
/// the range, and a UKT bill overdue or due within the range.
fn academic_needs(context: &HomeContext) -> Vec<Need> {
    let now = context.now;
    let until = range_end(context);
    let mut out = Vec::new();
    if let Some(plan) = context
        .krs
        .as_ref()
        .filter(|p| p.state == KrsState::NotSent)
        && let (Some(drs), _) = krs_windows(context.calendar.as_ref(), &plan.term)
        && drs.end > now
        && drs.start < until
    {
        let open = drs.start <= now;
        out.push(Need {
            id: format!("krs:{}", plan.term),
            course: None,
            band: if open && drs.end - now <= DUE_NOW {
                Band::Now
            } else {
                Band::Soon
            },
            rank: 0,
            at: Some(if open { drs.end } else { drs.start }),
            sources: vec![NeedSource::Six],
            action: NeedAction::Go(Route::Plan {
                tab: Some("krs".into()),
            }),
            facts: NeedFacts::Krs {
                closes_at: drs.end,
                open,
            },
        });
    }
    for bill in context.bills.iter().flatten() {
        let urgency = bill_urgency(bill, now);
        let Some(due) = bill.next_due_at else {
            continue;
        };
        if matches!(urgency, BillUrgency::Paid | BillUrgency::NotBilled) || due >= until {
            continue;
        }
        let overdue = due < now;
        out.push(Need {
            id: format!("bill:{}", bill.term),
            course: None,
            band: if overdue || due - now <= DUE_NOW {
                Band::Now
            } else {
                Band::Soon
            },
            rank: 0,
            at: Some(due),
            sources: vec![NeedSource::Six],
            action: NeedAction::Go(Route::Plan {
                tab: Some("bills".into()),
            }),
            facts: NeedFacts::Bill {
                bill: bill.clone(),
                overdue,
            },
        });
    }
    out
}

// ---------------------------------------------------------------- today

/// A meeting announced only in Edunex, with its course.
#[derive(Debug, Clone, PartialEq)]
pub struct AnnouncedSoon {
    pub code: String,
    pub meeting: AnnouncedMeeting,
    pub maybe_in_six: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TodayPlan {
    /// SIX's meetings today, by start.
    pub classes: Vec<ClassFacts>,
    /// SIX's meetings today and tomorrow the app couldn't read.
    pub unread: Vec<UnreadSession>,
    /// The next class to start (today), for the countdown.
    pub next: Option<ClassSession>,
    /// Meetings announced only in Edunex today and tomorrow.
    pub announced: Vec<AnnouncedSoon>,
    /// Open Tasks due today and tomorrow, soonest first.
    pub due: Vec<Task>,
}

pub fn today_plan(context: &HomeContext) -> TodayPlan {
    let now = context.now;
    let day = today(context);
    let tomorrow = wib_day(now + DAY);
    let mut sessions: Vec<&ClassSession> = context
        .schedule()
        .iter()
        .filter(|s| wib_day(s.start) == day)
        .collect();
    sort_by(&mut sessions, &|a: &&ClassSession, b: &&ClassSession| {
        cmp(a.start, b.start)
    });
    let classes: Vec<ClassFacts> = sessions
        .into_iter()
        .map(|s| class_facts(context, s))
        .collect();
    let mut announced_soon: Vec<AnnouncedSoon> = context
        .courses
        .iter()
        .flat_map(|course| {
            only_in_edunex(context, &course.code)
                .into_iter()
                .map(|a| AnnouncedSoon {
                    code: course.code.clone(),
                    maybe_in_six: may_be_in_six(context.unread(), &course.code, a.meeting.start),
                    meeting: a.meeting,
                })
        })
        .filter(|a| {
            let d = wib_day(a.meeting.start);
            a.meeting.end > now && (d == day || d == tomorrow)
        })
        .collect();
    sort_by(
        &mut announced_soon,
        &|a: &AnnouncedSoon, b: &AnnouncedSoon| cmp(a.meeting.start, b.meeting.start),
    );
    let mut due: Vec<Task> = context
        .tasks
        .iter()
        .filter(|t| {
            t.due_at.is_some_and(|d| {
                let dd = wib_day(d);
                takes_answers(t, now) && d > now && (dd == day || dd == tomorrow)
            })
        })
        .cloned()
        .collect();
    sort_by(&mut due, &|a: &Task, b: &Task| {
        cmp(a.due_at.unwrap_or(0.0), b.due_at.unwrap_or(0.0))
    });
    let unread = context
        .unread()
        .iter()
        .filter(|u| u.day == day || u.day == tomorrow)
        .cloned()
        .collect();
    let next = classes
        .iter()
        .find(|c| c.session.start > now)
        .map(|c| c.session.clone());
    TodayPlan {
        classes,
        unread,
        next,
        announced: announced_soon,
        due,
    }
}

/// The day "Sekarang" says has a class SIX shows that the app couldn't read.
pub fn unread_ahead(context: &HomeContext, card: Option<&NowCard>) -> Option<String> {
    match card {
        Some(card) => card.unread_day.clone(),
        None => first_unread_day(
            context.unread(),
            context.schedule(),
            context.now,
            None,
            None,
        ),
    }
}

// ---------------------------------------------------------------- what changed

fn text(key: &str, vars: Vec<(&str, AlertTextVarsValue)>) -> AlertText {
    AlertText {
        key: key.to_string(),
        vars: Some(vars.into_iter().map(|(k, v)| (k.to_string(), v)).collect()),
    }
}

fn s(value: impl Into<String>) -> AlertTextVarsValue {
    AlertTextVarsValue::Str(value.into())
}

fn date_vars(zone: &Zone, ms: f64) -> Vec<(&'static str, AlertTextVarsValue)> {
    let (id, en) = dates::date_vars(zone, ms);
    vec![("dateId", s(id)), ("dateEn", s(en))]
}

/// A moved class's usual slot: its time, with its weekday when that's another day; else the usual room.
fn usual_vars(
    zone: &Zone,
    session: &ClassSession,
    change: &SlotChange,
) -> Vec<(&'static str, AlertTextVarsValue)> {
    let (Some(start), Some(end)) = (change.usual_start, change.usual_end) else {
        let room = change.usual_room.clone().unwrap_or_default();
        return vec![("usualId", s(room.clone())), ("usualEn", s(room))];
    };
    let time = dates::time_range(zone, start, end);
    if dates::same_local_day(zone, start, session.start) {
        return vec![("usualId", s(time.clone())), ("usualEn", s(time))];
    }
    let (day_id, day_en) = dates::weekday_vars(zone, start);
    vec![
        ("usualId", s(format!("{day_id} {time}"))),
        ("usualEn", s(format!("{day_en} {time}"))),
    ]
}

fn is_change_kind(kind: AlertKind) -> bool {
    use AlertKind as K;
    matches!(
        kind,
        K::NewTask
            | K::NewMaterial
            | K::TaskEdited
            | K::TaskHandedBack
            | K::TaskComment
            | K::ScheduleChanged
            | K::Meeting
            | K::Exam
            | K::Grade
            | K::Krs
    )
}

/// SIX's timetable reminders (clashes, exam weeks): alerts, not changes.
pub fn is_schedule_reminder(alert_id: &str) -> bool {
    [
        "schedule.overlap:",
        "exam.week:",
        "exam.tomorrow:",
        "exam.today:",
    ]
    .iter()
    .any(|p| alert_id.starts_with(p))
}

/// The id the change alert and the change list share for a Task edit.
pub fn task_edited_id(task: &Task) -> String {
    format!(
        "task.edited:{}:{}",
        num(task.id),
        task.edited_at.map_or("null".to_string(), num)
    )
}

pub fn material_posted_id(material: &Material) -> String {
    format!("material.posted:{}", num(material.id))
}

/// The record of a Task's newest edit, when the app saw it happen.
pub fn newest_edit<'a>(task: &Task, edits: Option<&'a [TaskEdit]>) -> Option<&'a TaskEdit> {
    let edited = task.edited_at?;
    edits?
        .iter()
        .find(|e| e.task_id == task.id && e.at == edited)
}

/// One change that is a date moving (the deadline, the opening): said by name.
pub fn date_move(changes: &[TaskChange]) -> Option<&TaskChange> {
    match changes {
        [only @ (TaskChange::Deadline { .. } | TaskChange::Opens { .. })] => Some(only),
        _ => None,
    }
}

/// The text of a Task edit, as the alert, the bell and "Yang berubah" all say it.
pub fn task_edited_text(
    zone: &Zone,
    task: &Task,
    edit: Option<&TaskEdit>,
) -> (AlertText, AlertText) {
    let after = edited_after_submit(task);
    let course = || ("course", s(task.course_code.clone()));
    let title = || ("title", s(task.title.clone()));
    if let Some(edit) = edit
        && edit.changes.is_empty()
    {
        return (
            text("alert.taskEdited.none", vec![course()]),
            text("alert.taskEdited.none.body", vec![title()]),
        );
    }
    let body = text(
        if after {
            "alert.taskEdited.afterSubmit.body"
        } else {
            "alert.plain"
        },
        vec![title()],
    );
    if let Some(change) = edit.and_then(|e| date_move(&e.changes)) {
        let at = |ms: f64| {
            let mut vars = vec![course()];
            vars.extend(date_vars(zone, ms));
            vars.push(("time", s(dates::clock(zone, ms))));
            vars
        };
        let title = match change {
            TaskChange::Deadline { to: None, .. } => {
                text("alert.taskEdited.deadlineRemoved", vec![course()])
            }
            TaskChange::Deadline {
                from: None,
                to: Some(to),
            } => text("alert.taskEdited.deadlineAdded", at(*to)),
            TaskChange::Deadline {
                from: Some(from),
                to: Some(to),
            } => text(
                if to < from {
                    "alert.taskEdited.deadlineEarlier"
                } else {
                    "alert.taskEdited.deadline"
                },
                at(*to),
            ),
            TaskChange::Opens { to: None, .. } => text("alert.taskEdited.opensNow", vec![course()]),
            TaskChange::Opens { to: Some(to), .. } => text("alert.taskEdited.opens", at(*to)),
            _ => unreachable!("date_move gives a date"),
        };
        return (title, body);
    }
    let key = if after {
        "alert.taskEdited.afterSubmit"
    } else {
        "alert.taskEdited"
    };
    match edit {
        None => (text(key, vec![course()]), body),
        Some(edit) => (
            text(key, vec![course()]),
            text(
                if after {
                    "alert.taskEdited.count.after"
                } else {
                    "alert.taskEdited.count"
                },
                vec![
                    title(),
                    ("count", AlertTextVarsValue::Num(edit.changes.len() as f64)),
                ],
            ),
        ),
    }
}

/// Each course's days with a Task window (`handInDays`): "<code>|<day>".
pub fn hand_in_days(presence: &BTreeMap<String, Vec<PresenceSession>>) -> HashSet<String> {
    presence
        .iter()
        .flat_map(|(code, sessions)| {
            sessions
                .iter()
                .filter(|p| is_task_window(p))
                .map(move |p| format!("{code}|{}", wib_day(p.opens_at)))
        })
        .collect()
}

fn var_text(text: &AlertText, name: &str) -> Option<String> {
    text.vars.as_ref()?.get(name).map(|v| match v {
        AlertTextVarsValue::Str(s) => s.clone(),
        AlertTextVarsValue::Num(n) => num(*n),
    })
}

/// A "class moved" about SIX's roomless meeting on a day the course has a Task window: SIX's copy of the hand-in.
pub fn is_hand_in_move(alert: &Alert, days: &HashSet<String>) -> bool {
    if days.is_empty() || !alert.id.starts_with("schedule.moved:") {
        return false;
    }
    let parts: Vec<&str> = alert.id.split(':').collect();
    let start = parts.get(2).map_or(f64::NAN, |p| crate::js::number(p));
    let room = parts.get(4..).map_or(String::new(), |r| r.join(":"));
    room.is_empty()
        && start.is_finite()
        && days.contains(&format!(
            "{}|{}",
            var_text(&alert.title, "course").unwrap_or_default(),
            wib_day(start)
        ))
}

/// The last week's changes in both systems, newest first: the alert history joined with what the datasets show.
pub fn recent_changes(context: &HomeContext, history: &[Alert]) -> Vec<Alert> {
    let now = context.now;
    let zone = &context.zone;
    let mut derived: Vec<Alert> = Vec::new();
    for task in &context.tasks {
        let target = Route::Task { task_id: task.id };
        if let Some(posted) = task.posted_at {
            derived.push(Alert {
                id: format!("task.new:{}", num(task.id)),
                kind: AlertKind::NewTask,
                source: SourceId::Edunex,
                at: posted,
                title: text(
                    "alert.newTask",
                    vec![("course", s(task.course_code.clone()))],
                ),
                body: Some(text("alert.plain", vec![("title", s(task.title.clone()))])),
                target: target.clone(),
                check_in: None,
            });
        }
        if let Some(edited) = task.edited_at {
            let (title, body) =
                task_edited_text(zone, task, newest_edit(task, context.task_edits.as_deref()));
            derived.push(Alert {
                id: task_edited_id(task),
                kind: AlertKind::TaskEdited,
                source: SourceId::Edunex,
                at: edited,
                title,
                body: Some(body),
                target,
                check_in: None,
            });
        }
    }
    for (code, materials) in &context.materials {
        for material in materials {
            let Some(posted) = material.posted_at else {
                continue;
            };
            derived.push(Alert {
                id: material_posted_id(material),
                kind: AlertKind::NewMaterial,
                source: SourceId::Edunex,
                at: posted,
                title: text("alert.newMaterial", vec![("course", s(code.clone()))]),
                body: Some(text(
                    "alert.plain",
                    vec![("title", s(material.title.clone()))],
                )),
                target: Route::Course {
                    code: code.clone(),
                    tab: Some("modules".into()),
                    module: Some(
                        material
                            .module_id
                            .unwrap_or_else(|| intro_module(material.course_id)),
                    ),
                },
                check_in: None,
            });
        }
    }
    for session in context.schedule() {
        if session.end <= now || session.start - now > AHEAD {
            continue;
        }
        let Some(change) = slot_change_in(&context.marks, session) else {
            continue;
        };
        let room = session.room.clone().unwrap_or_default();
        let mut vars = date_vars(zone, session.start);
        vars.push((
            "time",
            s(dates::time_range(zone, session.start, session.end)),
        ));
        vars.push(("room", s(room.clone())));
        vars.extend(usual_vars(zone, session, &change));
        derived.push(Alert {
            id: format!(
                "schedule.moved:{}:{}:{}:{room}",
                session.id,
                num(session.start),
                num(session.end)
            ),
            kind: AlertKind::ScheduleChanged,
            source: SourceId::Six,
            at: now,
            title: text(
                "home.change.moved",
                vec![("course", s(session.course_code.clone()))],
            ),
            body: Some(text(
                if change.usual_start.is_some() {
                    "home.change.moved.time"
                } else {
                    "home.change.moved.room"
                },
                vars,
            )),
            target: Route::Schedule {},
            check_in: None,
        });
    }
    for course in &context.courses {
        for a in only_in_edunex(context, &course.code) {
            let Some(posted) = a.posted_at else { continue };
            if a.meeting.end <= now - RECENT {
                continue;
            }
            let mut vars = date_vars(zone, a.meeting.start);
            vars.push((
                "time",
                s(dates::time_range(zone, a.meeting.start, a.meeting.end)),
            ));
            derived.push(Alert {
                id: format!("meeting:{}:{}", course.code, num(a.meeting.start)),
                kind: AlertKind::Meeting,
                source: SourceId::Edunex,
                at: posted,
                title: text(
                    "home.change.meeting",
                    vec![
                        ("course", s(course.code.clone())),
                        ("number", AlertTextVarsValue::Num(a.meeting.number)),
                    ],
                ),
                body: Some(text("home.change.meeting.body", vars)),
                target: Route::Course {
                    code: course.code.clone(),
                    tab: Some("meetings".into()),
                    module: None,
                },
                check_in: None,
            });
        }
    }
    // The same event from the history and the datasets shows once, the history's version first.
    let sameness = |a: &Alert| {
        format!(
            "{}|{}|{}",
            serde_json::to_value(a.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            var_text(&a.title, "course").unwrap_or_default(),
            a.body
                .as_ref()
                .and_then(|b| var_text(b, "title"))
                .unwrap_or_else(|| a.id.clone())
        )
    };
    let hand_in = hand_in_days(&context.presence);
    let mut seen_ids = HashSet::new();
    let mut seen_as = HashSet::new();
    let mut out = Vec::new();
    let from_history = history
        .iter()
        .filter(|a| is_change_kind(a.kind) && !is_schedule_reminder(&a.id))
        .cloned();
    for item in from_history.chain(derived) {
        if item.at > now
            || now - item.at > RECENT
            || seen_ids.contains(&item.id)
            || seen_as.contains(&sameness(&item))
            || is_hand_in_move(&item, &hand_in)
        {
            continue;
        }
        seen_ids.insert(item.id.clone());
        seen_as.insert(sameness(&item));
        out.push(item);
    }
    sort_by(&mut out, &|a: &Alert, b: &Alert| {
        cmp(b.at, a.at).then_with(|| locale_compare(&a.id, &b.id))
    });
    out
}

/// The bell's history: every alert the app raised, with the changes it can see in the data itself. Newest first.
pub fn alert_feed(context: &HomeContext, history: &[Alert]) -> Vec<Alert> {
    let hand_in = hand_in_days(&context.presence);
    let raised = history
        .iter()
        .filter(|a| !is_hand_in_move(a, &hand_in))
        .map(|a| (a.clone(), true));
    let derived = recent_changes(context, history).into_iter().map(|a| {
        let due = a.at <= context.now;
        (a, due)
    });
    let mut seen = HashSet::new();
    let mut out: Vec<Alert> = Vec::new();
    for (item, due) in raised.chain(derived) {
        if !due || !seen.insert(item.id.clone()) {
            continue;
        }
        out.push(item);
    }
    sort_by(&mut out, &|a: &Alert, b: &Alert| {
        cmp(b.at, a.at).then_with(|| locale_compare(&a.id, &b.id))
    });
    out
}

// ---------------------------------------------------------------- Beranda's three answers

/// An Edunex Presence window open now, and whether it's the only record.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenPresence {
    pub code: String,
    pub session: PresenceSession,
    /// The class it's for, from SIX.
    pub class: Option<ClassSession>,
    pub activity: PresenceActivity,
    pub task: Option<Task>,
    /// The Presence itself when Edunex gives its page; else where the action is done.
    pub url: String,
    /// Edunex keeps the only count. None while SIX can't say.
    pub edunex_only: Option<bool>,
    /// Signed out of SIX: said as a just-in-case.
    pub no_six: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Live,
    Next,
    Later,
    Presence,
}

impl CardState {
    pub fn key(self) -> &'static str {
        match self {
            CardState::Live => "live",
            CardState::Next => "next",
            CardState::Later => "later",
            CardState::Presence => "presence",
        }
    }
}

/// The class (or meeting) after the card's one today.
#[derive(Debug, Clone, PartialEq)]
pub enum After {
    Class(ClassSession),
    Meeting { course_code: String, start: f64 },
}

impl After {
    pub fn course_code(&self) -> &str {
        match self {
            After::Class(s) => &s.course_code,
            After::Meeting { course_code, .. } => course_code,
        }
    }
    pub fn start(&self) -> f64 {
        match self {
            After::Class(s) => s.start,
            After::Meeting { start, .. } => *start,
        }
    }
    pub fn room(&self) -> Option<&str> {
        match self {
            After::Class(s) => s.room.as_deref(),
            After::Meeting { .. } => None,
        }
    }
}

/// "Sekarang": the class going on (or the next one today, or the next one within the week), where its attendance
/// counts, and the Edunex Presence open for it. Without a class, an open Presence alone.
#[derive(Debug, Clone, PartialEq)]
pub struct NowCard {
    pub state: CardState,
    pub class: Option<ClassFacts>,
    /// The meeting shown instead of a SIX class.
    pub meeting: Option<AnnouncedSoon>,
    pub presence: Option<OpenPresence>,
    pub after: Option<After>,
    /// A day up to the card's, from today, with a class the app couldn't read.
    pub unread_day: Option<String>,
}

#[derive(Clone)]
enum CardItem {
    Class(ClassSession),
    Meeting {
        code: String,
        meeting: AnnouncedMeeting,
    },
}

impl CardItem {
    fn start(&self) -> f64 {
        match self {
            CardItem::Class(s) => s.start,
            CardItem::Meeting { meeting, .. } => meeting.start,
        }
    }
    fn end(&self) -> f64 {
        match self {
            CardItem::Class(s) => s.end,
            CardItem::Meeting { meeting, .. } => meeting.end,
        }
    }
}

pub fn now_card(context: &HomeContext) -> Option<NowCard> {
    let now = context.now;
    let mut items: Vec<CardItem> = context
        .schedule()
        .iter()
        .cloned()
        .map(CardItem::Class)
        .collect();
    for course in &context.courses {
        for a in only_in_edunex(context, &course.code) {
            if a.meeting.end > now && a.meeting.start - now <= AHEAD {
                items.push(CardItem::Meeting {
                    code: course.code.clone(),
                    meeting: a.meeting,
                });
            }
        }
    }
    // SIX's class first at the same start: it's the surer of the two (a stable sort keeps it ahead).
    sort_by(&mut items, &|a: &CardItem, b: &CardItem| {
        cmp(a.start(), b.start())
    });
    let day = today(context);
    let todays: Vec<usize> = (0..items.len())
        .filter(|&i| wib_day(items[i].start()) == day)
        .collect();
    let live = todays
        .iter()
        .copied()
        .find(|&i| items[i].start() <= now && now < items[i].end());
    let next = todays.iter().copied().find(|&i| items[i].start() > now);
    let later = if live.is_none() && next.is_none() {
        (0..items.len()).find(|&i| items[i].start() > now && items[i].start() - now <= AHEAD)
    } else {
        None
    };
    let current = live.or(next).or(later);
    let windows = open_windows(&context.presence, now);
    let edunex_only = |code: &str| -> Option<bool> {
        if course_of(context, code).is_none_or(|c| c.six.is_none())
            || context.six_connected == Some(false)
        {
            return None;
        }
        Some(
            context
                .health_of(code)
                .is_some_and(|h| h.counted_in == CountedIn::Edunex),
        )
    };
    // The class's own window, never an earlier class's still open; else, between classes, the one closing first.
    let own = match current.map(|i| &items[i]) {
        Some(CardItem::Class(session)) => windows.iter().position(|(code, w)| {
            *code == session.course_code
                && class_of_window(context, code, w).is_some_and(|c| c.id == session.id)
        }),
        _ => None,
    };
    let window = own.or(if live.is_some() || windows.is_empty() {
        None
    } else {
        Some(0)
    });
    // A window that isn't the class's own leads the card alone, about its own class.
    let lead = if window.is_some() && window != own {
        None
    } else {
        current
    };
    if lead.is_none() && window.is_none() {
        return None;
    }
    let presence = window.map(|w| {
        let (code, session) = &windows[w];
        let action = presence_action(session, &context.tasks);
        OpenPresence {
            code: code.clone(),
            session: session.clone(),
            class: class_of_window(context, code, session),
            activity: action.activity,
            task: action.task,
            url: action.url,
            edunex_only: edunex_only(code),
            no_six: context.six_connected == Some(false),
        }
    });
    let shown = lead;
    let after = shown.and_then(|s| {
        let start = items[s].start();
        if wib_day(start) != day {
            return None;
        }
        todays
            .iter()
            .copied()
            .find(|&i| items[i].start() > start)
            .map(|i| match &items[i] {
                CardItem::Class(session) => After::Class(session.clone()),
                CardItem::Meeting { code, meeting } => After::Meeting {
                    course_code: code.clone(),
                    start: meeting.start,
                },
            })
    });
    let state = match shown {
        None => CardState::Presence,
        Some(s) if Some(s) == live => CardState::Live,
        Some(s) if Some(s) == next => CardState::Next,
        Some(_) => CardState::Later,
    };
    let (class, meeting) = match shown.map(|s| &items[s]) {
        Some(CardItem::Class(session)) => (Some(class_facts(context, session)), None),
        Some(CardItem::Meeting { code, meeting }) => (
            None,
            Some(AnnouncedSoon {
                code: code.clone(),
                maybe_in_six: may_be_in_six(context.unread(), code, meeting.start),
                meeting: meeting.clone(),
            }),
        ),
        None => (None, None),
    };
    Some(NowCard {
        state,
        class,
        meeting,
        presence,
        after,
        unread_day: first_unread_day(
            context.unread(),
            context.schedule(),
            now,
            shown.map(|s| items[s].start()),
            None,
        ),
    })
}

/// The id of the meeting need the card shows, so the list doesn't repeat it.
fn card_meeting_id(card: Option<&NowCard>) -> Option<String> {
    let m = card?.meeting.as_ref()?;
    Some(format!("meeting:{}:{}", m.code, num(m.meeting.start)))
}

/// "Perlu perhatianmu": what needs the Student within the range that "Sekarang" and "Hari ini" don't show.
pub fn attention(context: &HomeContext, card: Option<&NowCard>, plan: &TodayPlan) -> Vec<Need> {
    let day = today(context);
    let tomorrow = wib_day(context.now + DAY);
    let due: HashSet<u64> = plan.due.iter().map(|t| t.id.to_bits()).collect();
    let meets_today: HashSet<&str> = plan
        .classes
        .iter()
        .filter(|c| c.session.end > context.now)
        .map(|c| c.session.course_code.as_str())
        .collect();
    let soon = |at: f64| {
        let d = wib_day(at);
        d == day || d == tomorrow
    };
    let card_presence = card.and_then(|c| c.presence.as_ref()).map(|p| p.session.id);
    let card_meeting = card_meeting_id(card);
    ranked(
        needs_you(context, &PROVIDERS)
            .into_iter()
            .filter(|need| match &need.facts {
                NeedFacts::Class(_) => false,
                NeedFacts::Presence { session, .. } => Some(session.id) != card_presence,
                NeedFacts::Meeting { meeting, .. } => {
                    !soon(meeting.start) && Some(&need.id) != card_meeting.as_ref()
                }
                NeedFacts::Task { task, reason, .. } => {
                    *reason == TaskReason::Edited || !due.contains(&task.id.to_bits())
                }
                NeedFacts::Exam { sitting, .. } => {
                    !(sitting.source == SittingSource::Six && wib_day(sitting.start) == day)
                }
                NeedFacts::Attendance { .. } => {
                    !meets_today.contains(need.course.as_deref().unwrap_or(""))
                }
                _ => true,
            })
            .collect(),
    )
}

/// "Perlu perhatianmu" where only "Sekarang" stands beside it (the tray menu): today's kept in.
pub fn attention_with_today(context: &HomeContext, card: Option<&NowCard>) -> Vec<Need> {
    let on_card = card.and_then(|c| c.class.as_ref()).map(|c| &c.session);
    let card_presence = card.and_then(|c| c.presence.as_ref()).map(|p| p.session.id);
    let card_meeting = card_meeting_id(card);
    ranked(
        needs_you(context, &PROVIDERS)
            .into_iter()
            .filter(|need| match &need.facts {
                NeedFacts::Class(_) => false,
                NeedFacts::Presence { session, .. } => Some(session.id) != card_presence,
                NeedFacts::Meeting { .. } => Some(&need.id) != card_meeting.as_ref(),
                NeedFacts::Exam { sitting, .. } => !on_card.is_some_and(|c| {
                    sitting.source == SittingSource::Six
                        && need.course.as_deref() == Some(c.course_code.as_str())
                        && sitting.start == c.start
                }),
                _ => true,
            })
            .collect(),
    )
}

/// A number as JavaScript writes it in a template string.
fn num(n: f64) -> String {
    crate::json::number_to_string(n)
}

fn state_key(state: AttendanceState) -> &'static str {
    match state {
        AttendanceState::Safe => "safe",
        AttendanceState::Risk => "risk",
        AttendanceState::None => "none",
        AttendanceState::Out => "out",
        AttendanceState::Met => "met",
        AttendanceState::Missed => "missed",
        AttendanceState::Unknown => "unknown",
    }
}

pub mod json;
