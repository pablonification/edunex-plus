//! Beranda's view model (`src/app/screens/home.tsx`): the greeting and the exam week, "Sekarang" (the card and its
//! attendance steps), "Hari ini" and tomorrow, "Perlu perhatianmu", "Yang berubah" and this term's courses, in the
//! Student's language, from the reasoning `crates/core` works out (`vm::Data::home`). Toolkit-free: `home.rs` puts it
//! on the window.

use crate::screens::presence::labels::{BarTone, Tone, action_label, budget_words};
use crate::screens::schedule::world::Words;
use crate::vm::{self, ColorId, Icon, Lang};
use edunex_core::academic::rupiah;
use edunex_core::attendance_health::{
    AttendanceState, CountedIn, PresenceActivity, clash_pick, percent,
};
use edunex_core::check_in::checking_in;
use edunex_core::exams::{PERIOD_NEAR, SittingSource};
use edunex_core::format::Format;
use edunex_core::links::{SixAddress, edunex_course_url, six_status_url, six_timetable_url};
use edunex_core::models::{
    Alert, AlertKind, CalendarKind, SixCheckIn, SixCheckInState, SixClassResultResult, SixStudent,
};
use edunex_core::needs::{
    CardState, ClassFacts, Need, NeedAction, NeedFacts, NowCard, TaskReason, TodayPlan, date_move,
    newest_edit,
};
use edunex_core::strings::{Var, translate};
use edunex_core::task_edits::{EditState, edit_view, title_only};
use edunex_core::wib::{day_start, wib_day};
use regex::Regex;
use std::sync::LazyLock;

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
/// A later class says "dalam …" only this close to its start.
const SOON: f64 = 2.0 * HOUR;
/// "Yang berubah" shows this many; the bell has the rest.
const CHANGES_SHOWN: usize = 3;

/// What a row or button does when pressed: a screen of the app, or a page in the browser (logged until the webview
/// window opens pages).
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    Route {
        screen: String,
        key: String,
        tab: String,
    },
    Open(String),
    Nothing,
}

impl Go {
    fn route(screen: &str, key: impl Into<String>, tab: &str) -> Go {
        Go::Route {
            screen: screen.into(),
            key: key.into(),
            tab: tab.into(),
        }
    }

    fn of(action: &NeedAction) -> Go {
        match action {
            NeedAction::Open { url, .. } => Go::Open(url.clone()),
            NeedAction::Go(route) => of_route(route),
        }
    }
}

/// The app's route as the window's `Route` (screen, key, tab).
pub fn of_route(route: &edunex_core::models::Route) -> Go {
    use edunex_core::models::Route as R;
    let num = edunex_core::json::number_to_string;
    match route {
        R::Home {} => Go::route("home", "", ""),
        R::Tasks { .. } => Go::route("tasks", "", ""),
        R::Task { task_id } => Go::route("task", num(*task_id), ""),
        R::Exam { exam_id } => Go::route("exam", exam_id.clone(), ""),
        R::Course { code, tab, .. } => {
            Go::route("course", code.clone(), tab.as_deref().unwrap_or(""))
        }
        R::Schedule {} => Go::route("schedule", "", ""),
        R::Presence {} => Go::route("presence", "", ""),
        R::Grades {} => Go::route("grades", "", ""),
        R::Plan { tab } => Go::route("plan", "", tab.as_deref().unwrap_or("")),
    }
}

/// One status of a class, in a few words, and what's behind it (its info button).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassStatus {
    pub key: &'static str,
    pub status: vm::Status,
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepIcon {
    Six,
    Edunex,
    /// Done (SIX's button pressed, or SIX counts): green.
    Done,
    /// Where it counts isn't SIX: a faint check.
    Faint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Secondary,
    Ghost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepButton {
    pub text: String,
    pub said: String,
    pub style: ButtonStyle,
    /// An arrow: it opens a page outside the app.
    pub arrow: bool,
    pub go: Go,
}

/// One of the card's attendance steps.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub icon: StepIcon,
    pub label: String,
    pub status: Option<String>,
    /// SIX's button is showing: said in the strong tone.
    pub status_strong: bool,
    /// The Presence window's time left, 0–1 (the countdown bar), and its name.
    pub left: Option<(f32, String)>,
    pub why: Option<String>,
    pub button: Option<StepButton>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub text: String,
    pub said: String,
    pub primary: bool,
    pub url: String,
}

/// "Sekarang"'s card.
#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub start: Option<String>,
    pub end: Option<String>,
    /// Lifted while it matters now.
    pub raised: bool,
    pub live: bool,
    /// The source is being read: the live dot and the eyebrow green.
    pub fresh: bool,
    pub eyebrow: String,
    pub title: String,
    pub code: String,
    pub color: Option<ColorId>,
    pub room: Option<String>,
    /// A window alone on the card: the class it's for.
    pub window_for: Option<String>,
    /// An exam or another activity than a lecture, said by its word.
    pub activity: Option<String>,
    /// A meeting only Edunex announced: "Pertemuan 3 (online)".
    pub meeting: Option<String>,
    pub statuses: Vec<ClassStatus>,
    /// "Hanya di Edunex", explained.
    pub not_in_six: Option<(String, String)>,
    pub join: Option<Join>,
    pub steps: Vec<Step>,
    /// A day up to the card's with a class the app couldn't read.
    pub unread: Option<String>,
    pub unread_open: String,
    pub go: Go,
}

/// "Sekarang": the card, or the quiet line when there's none.
#[derive(Clone, Debug, PartialEq)]
pub enum Now {
    /// No timetable (SIX not connected): Hari ini says how to get it.
    Hidden,
    /// A quiet week.
    Free(String),
    /// A class SIX shows that the app couldn't read.
    Unread {
        text: String,
        hint: String,
        open: String,
    },
    Card(Box<Card>),
}

/// The right end of a Hari ini row.
#[derive(Clone, Debug, PartialEq)]
pub struct Trailing {
    pub text: String,
    pub tone: Tone,
    pub bold: bool,
    /// "Sekarang" with its live dot (green while the source is read).
    pub live_dot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayKind {
    Unread,
    Class,
    Meeting,
    Due,
}

/// One row of Hari ini (or tomorrow).
#[derive(Clone, Debug, PartialEq)]
pub struct DayRow {
    pub key: String,
    pub kind: DayKind,
    pub start: String,
    pub end: String,
    /// The time in amber (a deadline within six hours).
    pub start_tone: Tone,
    /// A class that's over: quieter.
    pub past: bool,
    pub title: String,
    pub code: Option<String>,
    pub color: Option<ColorId>,
    /// The facts after the course: room, activity, "Tenggat", "Online".
    pub meta: Vec<String>,
    /// An exam's word, bold.
    pub activity: Option<String>,
    pub statuses: Vec<ClassStatus>,
    pub why: Option<String>,
    pub trailing: Option<Trailing>,
    /// A meeting with its online link: a camera.
    pub video: bool,
    pub snooze: Option<String>,
    pub said: String,
    pub go: Go,
}

/// One row of "Perlu perhatianmu".
#[derive(Clone, Debug, PartialEq)]
pub struct NeedRow {
    pub id: String,
    pub title: String,
    pub course: Option<(String, Option<ColorId>)>,
    pub meta: Vec<(String, Tone)>,
    pub note: Option<(String, Tone)>,
    pub when: Option<String>,
    pub when_tone: Tone,
    /// "Ingatkan nanti"'s name, where it can be put off.
    pub snooze: Option<String>,
    /// An attendance warning's why, instead of a snooze.
    pub why: Option<String>,
    pub said: String,
    pub go: Go,
}

/// "Perlu perhatianmu" with nothing listed.
#[derive(Clone, Debug, PartialEq)]
pub struct NeedsEmpty {
    pub text: String,
    pub hint: String,
    /// All clear: the green check (else nothing's left but what's put off).
    pub clear: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangeRow {
    /// Its kind's icon (`CHANGE_ICON`), by name.
    pub icon: &'static str,
    /// Said in amber: an edit after hand-in, a moved class, a meeting outside SIX.
    pub important: bool,
    pub title: String,
    pub code: Option<String>,
    pub color: Option<ColorId>,
    pub when: String,
    pub said: String,
    pub go: Go,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pip {
    /// An absence used (muted; amber once the bar is full).
    Used,
    /// One still left (a ring).
    Left,
    /// Past the limit (red, after the limit line).
    Over,
    /// The timetable alone allows it (dashed): SIX has no count yet.
    Estimate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    pub pips: Vec<Pip>,
    /// Every pip used and none left: the used ones go amber.
    pub full: bool,
    pub word: String,
    pub tone: Tone,
    pub said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CourseRow {
    pub code: String,
    pub name: String,
    pub color: Option<ColorId>,
    pub budget: Option<Budget>,
    /// "Belum ada pertemuan" before SIX counts any.
    pub quiet: Option<String>,
    /// "Tidak ada di Edunex".
    pub not_on_edunex: Option<String>,
    /// The way out (Edunex, else SIX), and its name.
    pub external: Option<(String, String)>,
    pub opens: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Beranda {
    pub greeting: String,
    pub exam_week: Option<String>,
    pub exam_week_said: Option<String>,
    /// SIX changed its timetable's page: said under the greeting.
    pub page_note: Option<String>,
    pub now_label: String,
    /// Before the term's courses are known: the card and lists wait (skeletons).
    pub loading: bool,
    pub now: Now,
    pub today_title: String,
    /// Without SIX's timetable: where today's classes come from, and the way in when signed out.
    pub no_six: Option<(String, Option<String>)>,
    pub today: Vec<DayRow>,
    pub today_empty: Option<String>,
    pub tomorrow_title: String,
    pub tomorrow: Vec<DayRow>,
    pub needs_title: String,
    pub needs_loading: bool,
    pub needs: Vec<NeedRow>,
    pub needs_empty: Option<NeedsEmpty>,
    pub changes_title: String,
    pub changes_all: String,
    pub changes: Vec<ChangeRow>,
    pub changes_empty: Option<String>,
    pub courses_title: String,
    pub courses_count: Option<usize>,
    /// "Jatah absen" over the bars, when a course is in SIX.
    pub budget_label: Option<String>,
    pub courses: Vec<CourseRow>,
    pub courses_empty: Option<String>,
}

// ---------------------------------------------------------------- the words

struct Ctx<'a> {
    data: &'a vm::Data,
    lang: Lang,
    f: Format,
    now: f64,
}

impl Ctx<'_> {
    fn t(&self, key: &str) -> String {
        asked(key);
        translate(self.lang, key, &[])
    }

    fn tv(&self, key: &str, vars: &[(&str, Var)]) -> String {
        asked(key);
        translate(self.lang, key, vars)
    }

    fn name(&self, code: &str, fallback: Option<&str>) -> String {
        self.data
            .term_courses()
            .iter()
            .find(|c| c.code == code)
            .map(|c| c.name.clone())
            .or_else(|| fallback.map(str::to_string))
            .unwrap_or_else(|| code.to_string())
    }

    fn color(&self, code: &str) -> Option<ColorId> {
        self.data.course_color_of(code)
    }

    fn fresh(&self, source: &str) -> bool {
        self.data.source_state(source) == "live"
    }
}

#[cfg(test)]
thread_local! {
    /// Every key Beranda asked for while a test ran.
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

/// `factsLabel`: the facts as one line, joined with " · ", blanks dropped.
pub fn facts_label(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Sentences for a tooltip, each ending with its full stop.
fn sentences(texts: &[Option<&str>]) -> String {
    texts
        .iter()
        .flatten()
        .filter(|t| !t.is_empty())
        .map(|t| {
            if t.ends_with(['.', '?', '!']) {
                t.to_string()
            } else {
                format!("{t}.")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// People's names as Edunex stores them can be all capitals: shown the way people write them (`displayName`).
pub fn display_name(name: &str) -> String {
    let clean = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean != clean.to_uppercase() {
        return clean;
    }
    let mut out = String::new();
    let mut start = true;
    for c in clean.to_lowercase().chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c.is_whitespace() || c == '\'' || c == '-';
    }
    out
}

/// "Kam, 8 Okt, 08:00–10:00": a class's day and time.
fn class_day_time(f: &Format, start: f64, end: f64) -> String {
    format!("{}, {}", f.relative_day(start), f.time_range(start, end))
}

static LECTURE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^kuliah$").expect("lecture"));
static EXAM_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?-u:\b)(UTS|UAS)(?-u:\b)").expect("exam"));

// ---------------------------------------------------------------- Beranda

pub fn beranda(data: &vm::Data, lang: Lang) -> Beranda {
    let c = Ctx {
        data,
        lang,
        f: data.format(lang),
        now: data.now as f64,
    };
    let home = data.home();
    let name = data.dataset("edunex.account")["name"]
        .as_str()
        .or_else(|| data.dataset("six.student")["name"].as_str())
        .map(display_name);
    let first = name
        .as_deref()
        .and_then(|n| n.split(' ').next())
        .unwrap_or_default();
    let greeting = if first.is_empty() {
        c.f.greeting()
    } else {
        format!("{}, {first}", c.f.greeting())
    };
    let (exam_week, exam_week_said) = exam_week(&c);
    let page_note = changed_page(data, "six.schedule").map(|_| c.t("sixPage.changed"));

    let mut b = Beranda {
        greeting,
        exam_week,
        exam_week_said,
        page_note,
        now_label: c.t("home.now"),
        loading: home.context.is_none(),
        now: Now::Hidden,
        today_title: c.t("home.today"),
        no_six: None,
        today: Vec::new(),
        today_empty: None,
        tomorrow_title: c.t("home.today.tomorrow"),
        tomorrow: Vec::new(),
        needs_title: c.t("home.needs"),
        needs_loading: false,
        needs: Vec::new(),
        needs_empty: None,
        changes_title: c.t("home.changes"),
        changes_all: c.t("home.changes.all"),
        changes: Vec::new(),
        changes_empty: None,
        courses_title: c.t("home.coursesThisTerm"),
        courses_count: None,
        budget_label: None,
        courses: Vec::new(),
        courses_empty: None,
    };
    courses(&c, &mut b);
    let (Some(context), Some(plan)) = (&home.context, &home.plan) else {
        return b;
    };
    let card = home.card.as_ref();
    b.now = now_view(&c, card, context.schedule.is_none());
    today(
        &c,
        &mut b,
        plan,
        &home.due,
        card,
        context.schedule.is_some(),
    );
    needs(&c, &mut b, home);
    changes(&c, &mut b, home, card, plan);
    b
}

/// The page a dataset came from changed on SIX (its table no longer reads): the dataset's changed page, if any.
fn changed_page(data: &vm::Data, dataset: &str) -> Option<String> {
    data.statuses().iter().find_map(|s| {
        s.changed_pages
            .as_ref()?
            .iter()
            .find(|p| p.datasets.iter().any(|d| d == dataset))
            .map(|p| p.detail.clone())
    })
}

/// UTS or UAS week starting within two weeks, or going on (`ExamWeek`).
fn exam_week(c: &Ctx<'_>) -> (Option<String>, Option<String>) {
    let events = c
        .data
        .typed::<edunex_core::models::AcademicCalendar>("itb.calendar")
        .map(|c| c.events)
        .unwrap_or_default();
    let exams: Vec<_> = events
        .iter()
        .filter(|e| matches!(e.kind, CalendarKind::Uts | CalendarKind::Uas))
        .collect();
    let running = exams.iter().find(|e| e.start <= c.now && c.now < e.end);
    let next = exams
        .iter()
        .find(|e| e.start > c.now && e.start - c.now <= PERIOD_NEAR);
    let Some(shown) = running.or(next) else {
        return (None, None);
    };
    let date = |at: f64| format!("{}, {}", c.f.weekday(at), c.f.day_month(at));
    let uts = shown.kind == CalendarKind::Uts;
    let pick = |a: &str, b: &str| if uts { a.to_string() } else { b.to_string() };
    let text = match (running, next) {
        (Some(r), _) => c.tv(
            &pick("home.utsNow", "home.uasNow"),
            &[("date", s(date(r.end - 1.0)))],
        ),
        (None, Some(e)) if c.f.day_offset(e.start) == 1.0 => {
            c.t(&pick("home.utsTomorrow", "home.uasTomorrow"))
        }
        (None, Some(e)) => c.tv(
            &pick("home.utsIn", "home.uasIn"),
            &[("count", n(c.f.day_offset(e.start)))],
        ),
        (None, None) => unreachable!(),
    };
    let why = next.map(|e| {
        c.tv(
            &pick("home.utsStarts", "home.uasStarts"),
            &[("date", s(date(e.start)))],
        )
    });
    (Some(text), why)
}

// ---------------------------------------------------------------- Sekarang

fn now_view(c: &Ctx<'_>, card: Option<&NowCard>, no_schedule: bool) -> Now {
    let unread = c
        .data
        .home()
        .context
        .as_ref()
        .and_then(|ctx| edunex_core::needs::unread_ahead(ctx, card));
    let Some(card) = card else {
        if no_schedule {
            return Now::Hidden;
        }
        return match unread {
            Some(day) => Now::Unread {
                text: c.tv(
                    "home.now.unread",
                    &[("day", s(c.f.relative_day(day_start(&day) + 12.0 * HOUR)))],
                ),
                hint: c.tv("schedule.unread.hint", &[("count", n(1.0))]),
                open: c.t("schedule.unread.open"),
            },
            None => Now::Free(c.t("home.now.free")),
        };
    };
    Now::Card(Box::new(now_card(c, card)))
}

fn now_card(c: &Ctx<'_>, card: &NowCard) -> Card {
    let facts = card.class.as_ref();
    let session = facts.map(|f| &f.session);
    let meeting = card.meeting.as_ref().map(|m| &m.meeting);
    let slot = session
        .map(|s| (s.start, s.end))
        .or(meeting.map(|m| (m.start, m.end)));
    let link = facts
        .and_then(|f| f.link.clone())
        .or(meeting.and_then(|m| m.link.clone()));
    let fresh = c.fresh(if meeting.is_some() { "edunex" } else { "six" });
    let code = session
        .map(|s| s.course_code.clone())
        .or(card.meeting.as_ref().map(|m| m.code.clone()))
        .or(card.presence.as_ref().map(|p| p.code.clone()))
        .unwrap_or_default();
    let window_for = match (&card.presence, session) {
        (Some(p), None) => {
            let (start, end) = p
                .class
                .as_ref()
                .map_or((p.session.start, p.session.end), |cl| (cl.start, cl.end));
            Some(class_day_time(&c.f, start, end))
        }
        _ => None,
    };
    let eyebrow = match (card.state, slot) {
        (CardState::Live, Some(_)) => c.t("home.now.live"),
        (CardState::Next, Some((start, _))) => {
            c.tv("home.now.next", &[("when", s(c.f.from_now(start)))])
        }
        (CardState::Later, Some((start, _))) => {
            c.tv("home.now.later", &[("day", s(c.f.relative_day(start)))])
        }
        _ => c.t("home.now.presenceOnly"),
    };
    let course = c.data.term_courses().iter().find(|t| t.code == code);
    let exam_id = session.and_then(|s| exam_id_of(c, &s.id));
    let go = match exam_id {
        Some(id) => Go::route("exam", id, ""),
        None if course.is_some_and(|t| t.edunex.is_some()) => {
            Go::route("course", code.clone(), "meetings")
        }
        None => Go::route("presence", "", ""),
    };
    let statuses = facts.map(|f| class_statuses(c, f)).unwrap_or_default();
    let join = link.filter(|_| {
        card.state != CardState::Later
            && card
                .presence
                .as_ref()
                .is_none_or(|p| p.edunex_only != Some(true))
    });
    Card {
        start: slot.map(|(s, _)| c.f.time(s)),
        end: slot.map(|(_, e)| c.f.time(e)),
        raised: card.state == CardState::Live || card.presence.is_some(),
        live: card.state == CardState::Live,
        fresh: card.state == CardState::Live && fresh,
        eyebrow,
        title: c.name(&code, session.map(|s| s.course_name.as_str())),
        color: c.color(&code),
        room: session.and_then(|s| s.room.clone()),
        window_for,
        activity: session
            .filter(|s| !LECTURE.is_match(&s.activity))
            .map(|s| s.activity.clone()),
        meeting: meeting.map(|m| {
            c.tv(
                if m.online {
                    "home.today.meetingOnline"
                } else {
                    "home.today.meeting"
                },
                &[("number", n(m.number))],
            )
        }),
        statuses,
        not_in_six: (meeting.is_some() && !card.meeting.as_ref().is_some_and(|m| m.maybe_in_six))
            .then(|| (c.t("home.today.notInSix"), c.t("home.today.notInSixWhy"))),
        join: join.map(|url| Join {
            text: c.t("home.today.join"),
            said: c.tv("home.today.joinLabel", &[("course", s(code.clone()))]),
            primary: card.state == CardState::Live
                || slot.is_some_and(|(start, _)| start - c.now < 15.0 * MINUTE),
            url,
        }),
        steps: steps(c, card),
        unread: card.unread_day.as_ref().map(|day| {
            c.tv(
                "home.now.unread",
                &[("day", s(c.f.relative_day(day_start(day) + 12.0 * HOUR)))],
            )
        }),
        unread_open: c.t("schedule.unread.open"),
        code,
        go,
    }
}

/// The exam page a SIX exam session opens (`useExamIds`).
fn exam_id_of(c: &Ctx<'_>, session_id: &str) -> Option<String> {
    let context = c.data.home().context.as_ref()?;
    let codes: Vec<String> = context.courses.iter().map(|c| c.code.clone()).collect();
    let calendar = context.calendar.as_ref();
    let exams = edunex_core::exams::merge_exams(&edunex_core::exams::ExamSources {
        schedule: context.schedule.as_deref(),
        edunex_exams: context.exams.as_ref(),
        tasks: Some(&context.tasks),
        calendar,
        term: context.term.as_deref(),
        courses: Some(&codes),
        now: c.now,
        ..Default::default()
    });
    exams
        .into_iter()
        .find(|e| e.six.iter().any(|s| s.id == session_id))
        .map(|e| e.id)
}

/// Where attendance counts, and the one thing to do, as steps (`Attendance`).
fn steps(c: &Ctx<'_>, card: &NowCard) -> Vec<Step> {
    let facts = card.class.as_ref();
    let presence = card.presence.as_ref();
    let counted = facts.map_or(CountedIn::Unknown, |f| f.counted_in);
    let words = Words::new(c.lang, c.now);
    let where_ = match presence {
        Some(p) if p.edunex_only == Some(true) => Some(c.t("home.now.countEdunex")),
        Some(p) if p.no_six => Some(c.t("home.now.countNoSix")),
        Some(p) if p.edunex_only.is_none() => Some(c.t("home.now.countNotKnown")),
        _ if matches!(counted, CountedIn::Six | CountedIn::Both) => Some(c.t("home.now.countSix")),
        _ if facts.is_some() => Some(c.t("home.now.countUnknown")),
        _ => None,
    };
    let via_task =
        presence.is_some_and(|p| p.activity == PresenceActivity::Assignment && p.task.is_some());
    let edunex_step = |primary: bool, why: Option<&str>| -> Option<Step> {
        let p = presence?;
        let session = &p.session;
        let action = action_label(
            &words,
            &edunex_core::attendance_health::PresenceAction {
                activity: p.activity,
                task: p.task.clone(),
                url: p.url.clone(),
            },
        );
        let left = ((session.closes_at - c.now) / (session.closes_at - session.opens_at).max(1.0))
            .clamp(0.0, 1.0) as f32;
        let bar = if session.closes_at - c.now < DAY {
            c.tv(
                "home.now.closesIn",
                &[("left", s(c.f.countdown(session.closes_at)))],
            )
        } else {
            c.tv(
                "home.now.closesWhen",
                &[("when", s(c.f.from_now(session.closes_at)))],
            )
        };
        let why_text = c.tv(
            "home.now.edunexWhy",
            &[
                ("action", s(action)),
                ("time", s(c.f.day_time(session.closes_at))),
            ],
        );
        Some(Step {
            icon: StepIcon::Edunex,
            label: c.t("home.now.edunexStep"),
            status: Some(c.tv(
                "home.need.presence.closes",
                &[("time", s(c.f.day_time(session.closes_at)))],
            )),
            status_strong: false,
            left: Some((left, bar)),
            why: Some(sentences(&[Some(&why_text), why])),
            button: Some(StepButton {
                text: if via_task {
                    c.t("home.now.openTask")
                } else {
                    c.t("presence.open.record")
                },
                said: if via_task {
                    c.t("home.now.openTask")
                } else {
                    c.tv("home.now.recordLabel", &[("course", s(p.code.clone()))])
                },
                style: if primary {
                    ButtonStyle::Primary
                } else {
                    ButtonStyle::Secondary
                },
                arrow: !via_task,
                go: match (&p.task, via_task) {
                    (Some(task), true) => {
                        Go::route("task", edunex_core::json::number_to_string(task.id), "")
                    }
                    _ => Go::Open(p.url.clone()),
                },
            }),
        })
    };
    let student: Option<SixStudent> = c.data.typed("six.student");
    let check_ins: std::collections::BTreeMap<String, SixCheckIn> =
        c.data.typed("six.checkIn").unwrap_or_default();
    if let (Some(session), Some(student)) = (facts.map(|f| &f.session), student.as_ref())
        && matches!(card.state, CardState::Live | CardState::Next)
        && checking_in(session, c.now)
    {
        let check = check_ins.get(&session.id);
        if check.is_some()
            || matches!(
                counted,
                CountedIn::Six | CountedIn::Both | CountedIn::Unknown
            )
        {
            let open = check.is_some_and(|k| k.state == SixCheckInState::Open);
            let who = SixAddress {
                nim: &student.nim,
                student_id: &student.student_id,
                term: &student.term,
            };
            let url = six_timetable_url(&who, Some(session.start));
            let mut out = vec![check_in_step(c, session, check, url)];
            out.extend(edunex_step(!open, None));
            return out;
        }
    }
    if let Some(p) = presence {
        return edunex_step(!p.no_six, where_.as_deref())
            .into_iter()
            .collect();
    }
    let Some(where_) = where_ else {
        return Vec::new();
    };
    let six = matches!(counted, CountedIn::Six | CountedIn::Both);
    vec![Step {
        icon: if six { StepIcon::Done } else { StepIcon::Faint },
        label: if six {
            c.t("home.now.whereSix")
        } else {
            where_.clone()
        },
        status: None,
        status_strong: false,
        left: None,
        why: six.then_some(where_),
        button: None,
    }]
}

/// SIX's "Tandai Hadir" for the class on now, as a step (`CheckIn`).
fn check_in_step(
    c: &Ctx<'_>,
    session: &edunex_core::models::ClassSession,
    check: Option<&SixCheckIn>,
    url: String,
) -> Step {
    let state = check.map_or(SixCheckInState::Waiting, |k| k.state);
    let pressed_at = check
        .and_then(|k| k.pressed_at)
        .filter(|_| state == SixCheckInState::Gone);
    let open = state == SixCheckInState::Open;
    Step {
        icon: if pressed_at.is_some() {
            StepIcon::Done
        } else {
            StepIcon::Six
        },
        label: c.t("home.now.sixStep"),
        status: Some(match (pressed_at, state) {
            (Some(at), _) => c.tv("home.now.sixPressed", &[("time", s(c.f.time(at)))]),
            (None, SixCheckInState::Open) => c.t("home.now.sixOpen"),
            (None, SixCheckInState::Gone) => c.t("home.now.sixGone"),
            (None, SixCheckInState::Waiting) => c.t("home.now.sixWaiting"),
        }),
        status_strong: open,
        left: None,
        why: match (pressed_at, state) {
            (Some(_), _) => None,
            (None, SixCheckInState::Open) => Some(c.tv(
                "home.now.checkInOpenHint",
                &[("time", s(c.f.time(session.end)))],
            )),
            (None, SixCheckInState::Gone) => Some(c.t("home.now.sixGoneWhy")),
            (None, SixCheckInState::Waiting) => Some(c.t("home.now.sixWaitingWhy")),
        },
        button: Some(StepButton {
            text: c.t("home.now.openSix"),
            said: c.tv(
                "home.now.openSixLabel",
                &[("course", s(session.course_code.clone()))],
            ),
            style: if open {
                ButtonStyle::Primary
            } else if state == SixCheckInState::Gone {
                ButtonStyle::Ghost
            } else {
                ButtonStyle::Secondary
            },
            arrow: true,
            go: Go::Open(url),
        }),
    }
}

/// A class's statuses, most pressing first (`classStatuses`).
fn class_statuses(c: &Ctx<'_>, facts: &ClassFacts) -> Vec<ClassStatus> {
    let mut out = Vec::new();
    let status = |key, text: String, why: String, tone, icon, explained| ClassStatus {
        key,
        status: vm::Status {
            text,
            tone,
            icon,
            explained,
        },
        why,
    };
    let health = facts.health.as_ref();
    if let Some(h) = health.filter(|_| facts.state == AttendanceState::Out) {
        out.push(status(
            "out",
            c.tv("home.today.out", &[("target", n(h.target))]),
            c.tv(
                "home.today.outWhy",
                &[("best", n(percent(h.best.unwrap_or(0.0), 1.0)))],
            ),
            vm::Tone::Danger,
            Some(Icon::Target),
            false,
        ));
    }
    if let Some(overlap) = &facts.overlap {
        let other = c
            .data
            .home()
            .context
            .as_ref()
            .and_then(|ctx| ctx.health_of(&overlap.code));
        let picked = match (health, other) {
            (Some(a), Some(b)) => {
                clash_pick(a, b).pick.as_deref() == Some(facts.session.course_code.as_str())
            }
            _ => false,
        };
        let why = c.tv(
            "home.today.overlapWhy",
            &[
                ("course", s(overlap.code.clone())),
                ("time", s(c.f.time_range(overlap.from, overlap.to))),
            ],
        );
        let pick = picked.then(|| c.t("home.today.pick"));
        out.push(status(
            "clash",
            c.t("home.today.overlap"),
            sentences(&[Some(&why), pick.as_deref()]),
            vm::Tone::Warning,
            Some(Icon::Overlap),
            false,
        ));
    }
    if let Some(moved) = &facts.moved {
        let time = match (moved.usual_start, moved.usual_end) {
            (Some(a), Some(b)) => Some(c.f.time_range(a, b)),
            _ => None,
        };
        let usual = match (&time, moved.usual_start) {
            (Some(time), Some(start))
                if c.f.day_offset(start) == c.f.day_offset(facts.session.start) =>
            {
                time.clone()
            }
            (Some(time), Some(start)) => format!("{} {time}", c.f.weekday(start)),
            _ => moved.usual_room.clone().unwrap_or_default(),
        };
        out.push(status(
            "moved",
            c.t(if time.is_some() {
                "home.today.changed"
            } else {
                "home.today.roomChanged"
            }),
            c.tv("home.today.usual", &[("usual", s(usual))]),
            vm::Tone::Muted,
            None,
            true,
        ));
    }
    if health.is_some() && facts.state == AttendanceState::None {
        out.push(status(
            "none",
            c.t("home.today.mustAttend"),
            c.t("home.today.mustAttendWhy"),
            vm::Tone::Muted,
            Some(Icon::Hand),
            false,
        ));
    }
    out
}

// ---------------------------------------------------------------- Hari ini

enum Item<'a> {
    Unread(&'a edunex_core::models::UnreadSession),
    Class(&'a ClassFacts),
    Meeting(&'a edunex_core::needs::AnnouncedSoon),
    Due(&'a edunex_core::models::Task, Option<&'a Need>),
}

impl Item<'_> {
    fn at(&self) -> f64 {
        match self {
            Item::Unread(u) => day_start(&u.day),
            Item::Class(f) => f.session.start,
            Item::Meeting(m) => m.meeting.start,
            Item::Due(t, _) => t.due_at.unwrap_or(0.0),
        }
    }
    fn key(&self) -> String {
        let num = edunex_core::json::number_to_string;
        match self {
            Item::Unread(u) => format!("unread:{}:{}", u.day, u.row),
            Item::Class(f) => format!("class:{}", f.session.id),
            Item::Meeting(m) => format!("meeting:{}:{}", m.code, num(m.meeting.start)),
            Item::Due(t, _) => format!("due:{}", num(t.id)),
        }
    }
}

/// The Hari ini row key of what the card shows.
fn card_key(card: Option<&NowCard>) -> Option<String> {
    let card = card?;
    if let Some(f) = &card.class {
        return Some(format!("class:{}", f.session.id));
    }
    card.meeting.as_ref().map(|m| {
        format!(
            "meeting:{}:{}",
            m.code,
            edunex_core::json::number_to_string(m.meeting.start)
        )
    })
}

fn today(
    c: &Ctx<'_>,
    b: &mut Beranda,
    plan: &TodayPlan,
    due: &[Need],
    card: Option<&NowCard>,
    has_schedule: bool,
) {
    let day = wib_day(c.now);
    let need_of = |task: &edunex_core::models::Task| {
        due.iter()
            .find(|n| matches!(&n.facts, NeedFacts::Task { task: t, .. } if t.id == task.id))
    };
    let mut items: Vec<Item<'_>> = plan
        .unread
        .iter()
        .map(Item::Unread)
        .chain(plan.classes.iter().map(Item::Class))
        .chain(plan.announced.iter().map(Item::Meeting))
        .chain(plan.due.iter().map(|t| Item::Due(t, need_of(t))))
        .collect();
    items.sort_by(|a, b| {
        a.at()
            .partial_cmp(&b.at())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let on_card = card_key(card);
    let shown: Vec<&Item<'_>> = items.iter().filter(|i| Some(i.key()) != on_card).collect();
    for item in shown {
        let row = day_row(c, item);
        if wib_day(item.at()) == day {
            b.today.push(row);
        } else {
            b.tomorrow.push(row);
        }
    }
    if !has_schedule {
        let signed_out = c.data.source_state("six") == "signed-out";
        b.no_six = Some((
            c.t("home.today.noSix"),
            signed_out.then(|| c.t("home.today.signInSix")),
        ));
    }
    if b.today.is_empty() && has_schedule {
        let card_today = items
            .iter()
            .any(|i| Some(i.key()) == on_card && wib_day(i.at()) == day);
        b.today_empty = Some(c.t(if card_today {
            "home.today.noneElse"
        } else {
            "home.today.none"
        }));
    }
}

fn day_row(c: &Ctx<'_>, item: &Item<'_>) -> DayRow {
    let blank = |kind| DayRow {
        key: item.key(),
        kind,
        start: String::new(),
        end: String::new(),
        start_tone: Tone::Plain,
        past: false,
        title: String::new(),
        code: None,
        color: None,
        meta: Vec::new(),
        activity: None,
        statuses: Vec::new(),
        why: None,
        trailing: None,
        video: false,
        snooze: None,
        said: String::new(),
        go: Go::Nothing,
    };
    match item {
        Item::Unread(u) => {
            let title = c.tv("schedule.unread.title", &[("count", n(1.0))]);
            DayRow {
                start: "-".into(),
                said: facts_label(&[&title, &u.row]),
                title,
                meta: vec![u.row.clone()],
                trailing: Some(Trailing {
                    text: c.t("schedule.unread.open"),
                    tone: Tone::Muted,
                    bold: false,
                    live_dot: false,
                }),
                ..blank(DayKind::Unread)
            }
        }
        Item::Due(task, need) => {
            let due = task.due_at.unwrap_or(0.0);
            let close = due - c.now <= 6.0 * HOUR;
            let tone = if close { Tone::Warning } else { Tone::Muted };
            let when = c.f.from_now(due);
            let what = c.t("home.today.due");
            DayRow {
                start: c.f.time(due),
                start_tone: if close { Tone::Warning } else { Tone::Plain },
                title: task.title.clone(),
                code: Some(task.course_code.clone()),
                color: c.color(&task.course_code),
                meta: vec![what.clone()],
                trailing: Some(Trailing {
                    text: when.clone(),
                    tone,
                    bold: close,
                    live_dot: false,
                }),
                snooze: need.map(|_| c.t("snooze.action")),
                said: facts_label(&[&c.f.time(due), &task.title, &task.course_code, &what, &when]),
                go: Go::route("task", edunex_core::json::number_to_string(task.id), ""),
                ..blank(DayKind::Due)
            }
        }
        Item::Meeting(m) => {
            let meeting = &m.meeting;
            let live = meeting.start <= c.now && c.now < meeting.end;
            let not_in_six = !m.maybe_in_six;
            let mut statuses = Vec::new();
            if not_in_six {
                statuses.push(ClassStatus {
                    key: "notInSix",
                    status: vm::Status {
                        text: c.t("home.today.notInSix"),
                        tone: vm::Tone::Muted,
                        icon: None,
                        explained: false,
                    },
                    why: String::new(),
                });
            }
            let title = c.name(&m.code, None);
            let range = c.f.time_range(meeting.start, meeting.end);
            let now_word = live.then(|| c.t("home.today.now"));
            let not_word = not_in_six.then(|| c.t("home.today.notInSix"));
            let said = match &meeting.link {
                Some(_) => facts_label(&[
                    &c.tv("home.today.joinLabel", &[("course", s(m.code.clone()))]),
                    &range,
                    now_word.as_deref().unwrap_or(""),
                    not_word.as_deref().unwrap_or(""),
                ]),
                None => facts_label(&[&range, &title, &m.code, not_word.as_deref().unwrap_or("")]),
            };
            DayRow {
                start: c.f.time(meeting.start),
                end: c.f.time(meeting.end),
                title,
                code: Some(m.code.clone()),
                color: c.color(&m.code),
                meta: if meeting.online && meeting.link.is_none() {
                    vec![c.t("home.today.online")]
                } else {
                    Vec::new()
                },
                statuses,
                why: not_in_six.then(|| c.t("home.today.notInSixWhy")),
                trailing: live.then(|| now_mark(c, "edunex")),
                video: !live && meeting.link.is_some(),
                said,
                go: match &meeting.link {
                    Some(link) => Go::Open(link.clone()),
                    None => Go::route("course", m.code.clone(), "meetings"),
                },
                ..blank(DayKind::Meeting)
            }
        }
        Item::Class(facts) => {
            let session = &facts.session;
            let past = session.end <= c.now;
            let course = c
                .data
                .term_courses()
                .iter()
                .find(|t| t.code == session.course_code);
            let exam = EXAM_WORD.is_match(&session.activity);
            let statuses: Vec<ClassStatus> = if past {
                Vec::new()
            } else {
                class_statuses(c, facts)
            };
            let result = if past {
                c.data.home().context.as_ref().and_then(|ctx| {
                    ctx.class_results
                        .as_ref()?
                        .get(&session.id)
                        .map(|r| r.result)
                })
            } else {
                None
            };
            let trailing = if facts.live {
                Some(now_mark(c, "six"))
            } else if past {
                let (key, tone, bold) = match result {
                    Some(SixClassResultResult::Counted) => {
                        ("home.today.counted", Tone::Faint, false)
                    }
                    Some(SixClassResultResult::Absent) => ("home.today.absent", Tone::Danger, true),
                    Some(SixClassResultResult::Missing) => {
                        ("home.today.notCounted", Tone::Warning, false)
                    }
                    None => ("home.today.done", Tone::Faint, false),
                };
                Some(Trailing {
                    text: c.t(key),
                    tone,
                    bold,
                    live_dot: false,
                })
            } else if session.start - c.now <= SOON {
                Some(Trailing {
                    text: c.f.from_now(session.start),
                    tone: Tone::Muted,
                    bold: false,
                    live_dot: false,
                })
            } else {
                None
            };
            let title = course.map_or_else(|| session.course_name.clone(), |t| t.name.clone());
            let shown: Vec<ClassStatus> = statuses.iter().take(2).cloned().collect();
            let words: Vec<&str> = shown.iter().map(|st| st.status.text.as_str()).collect();
            let range = format!("{}–{}", c.f.time(session.start), c.f.time(session.end));
            let activity =
                (exam || !LECTURE.is_match(&session.activity)).then(|| session.activity.clone());
            DayRow {
                start: c.f.time(session.start),
                end: c.f.time(session.end),
                past,
                said: vm::row_label(&[
                    &range,
                    &title,
                    &session.course_code,
                    session.room.as_deref().unwrap_or(""),
                    activity.as_deref().unwrap_or(""),
                    &words.join(", "),
                    trailing.as_ref().map_or("", |t| t.text.as_str()),
                ]),
                title,
                code: Some(session.course_code.clone()),
                color: c.color(&session.course_code),
                meta: session.room.iter().cloned().collect(),
                activity,
                why: (!statuses.is_empty()).then(|| {
                    sentences(
                        &statuses
                            .iter()
                            .map(|st| Some(st.why.as_str()))
                            .collect::<Vec<_>>(),
                    )
                }),
                statuses: shown,
                trailing,
                go: match exam_id_of(c, &session.id) {
                    Some(id) => Go::route("exam", id, ""),
                    None if course.is_some_and(|t| t.edunex.is_some()) => {
                        Go::route("course", session.course_code.clone(), "meetings")
                    }
                    None => Go::route("presence", "", ""),
                },
                ..blank(DayKind::Class)
            }
        }
    }
}

/// "Sekarang" on the row of a class or meeting going on: green while the source is read.
fn now_mark(c: &Ctx<'_>, source: &str) -> Trailing {
    let fresh = c.fresh(source);
    Trailing {
        text: c.t("home.today.now"),
        tone: if fresh { Tone::Success } else { Tone::Muted },
        bold: true,
        live_dot: fresh,
    }
}

// ---------------------------------------------------------------- Perlu perhatianmu

fn needs(c: &Ctx<'_>, b: &mut Beranda, home: &vm::Home) {
    let tasks_read = !c.data.dataset("edunex.tasks").is_null();
    b.needs_loading = !tasks_read && c.data.source_state("edunex") != "signed-out";
    if b.needs_loading {
        return;
    }
    b.needs = home.needs.iter().map(|need| need_row(c, need)).collect();
    if b.needs.is_empty() {
        let range = home
            .range
            .clone()
            .unwrap_or(edunex_core::needs::NeedsRange {
                days: 7,
                until: c.now,
                next: None,
            });
        let (text, hint) = match range.next {
            Some(next) => (
                c.t("home.needs.noneElse"),
                c.tv(
                    "home.needs.noneElseHint",
                    &[("when", s(c.f.day_time_word(next)))],
                ),
            ),
            None => (
                c.tv("home.needs.none", &[("count", n(range.days as f64))]),
                c.tv(
                    "home.needs.noneHint",
                    &[(
                        "day",
                        s(format!(
                            "{}, {}",
                            c.f.weekday(range.until - 1.0),
                            c.f.day_month(range.until - 1.0)
                        )),
                    )],
                ),
            ),
        };
        b.needs_empty = Some(NeedsEmpty {
            text,
            hint,
            clear: true,
        });
    }
}

fn need_row(c: &Ctx<'_>, need: &Need) -> NeedRow {
    let f = &c.f;
    let now = c.now;
    let near = |at: Option<f64>| {
        if at.is_some_and(|at| at - now <= DAY) {
            Tone::Warning
        } else {
            Tone::Plain
        }
    };
    let course = need
        .course
        .as_ref()
        .map(|code| (code.clone(), c.color(code)));
    let code = need.course.clone().unwrap_or_default();
    let mut row = NeedRow {
        id: need.id.clone(),
        title: String::new(),
        course: None,
        meta: Vec::new(),
        note: None,
        when: None,
        when_tone: Tone::Plain,
        snooze: (!matches!(need.facts, NeedFacts::Attendance { .. })).then(|| c.t("snooze.action")),
        why: None,
        said: String::new(),
        go: Go::of(&need.action),
    };
    let plain = |text: String| (text, Tone::Plain);
    match &need.facts {
        NeedFacts::Presence {
            session,
            open,
            task,
            counted_in,
            class,
            ..
        } => {
            let (start, end) = class
                .as_ref()
                .map_or((session.start, session.end), |cl| (cl.start, cl.end));
            let which = class_day_time(f, start, end);
            let closes = c.tv(
                "home.need.presence.closes",
                &[("time", s(f.day_time(session.closes_at)))],
            );
            if *open {
                row.course = course;
                row.meta = vec![plain(which.clone()), plain(closes)];
                row.when = Some(f.from_now(session.closes_at));
                if *counted_in == CountedIn::NoSix {
                    row.title = c.tv("home.need.presenceNoSix", &[("course", s(code.clone()))]);
                    row.note = Some((c.t("home.need.presenceNoSix.note"), Tone::Muted));
                } else {
                    row.title = c.tv("home.need.presence", &[("course", s(code.clone()))]);
                    row.when_tone = Tone::Warning;
                }
                row.said = facts_label(&[&row.title, &which]);
            } else {
                row.title = match task {
                    Some(task) => c.tv(
                        "home.need.presenceAhead.assignment",
                        &[("task", s(task.title.clone()))],
                    ),
                    None => c.tv("home.need.presenceAhead", &[("course", s(code.clone()))]),
                };
                row.course = course;
                let note = if f.day_offset(session.opens_at) == f.day_offset(session.closes_at) {
                    c.tv(
                        "home.need.presenceAhead.when",
                        &[
                            ("date", s(f.relative_day(session.opens_at))),
                            ("time", s(f.time_range(session.opens_at, session.closes_at))),
                        ],
                    )
                } else {
                    c.tv(
                        "home.need.presenceAhead.span",
                        &[
                            ("from", s(f.due_label(session.opens_at))),
                            ("to", s(f.day_time(session.closes_at))),
                        ],
                    )
                };
                row.note = Some((note, Tone::Muted));
                row.when = Some(f.from_now(session.opens_at));
                row.said = facts_label(&[&row.title, if task.is_some() { &code } else { "" }]);
            }
        }
        NeedFacts::Task {
            task,
            reason,
            draft,
            ..
        } => {
            let edits: Vec<edunex_core::models::TaskEdit> =
                c.data.typed("edunex.taskEdits").unwrap_or_default();
            let done: Vec<edunex_core::models::DoneEntry> =
                c.data.typed("local.done").unwrap_or_default();
            let view = edit_view(task, &edits, &done);
            row.title = task.title.clone();
            row.course = course;
            row.said = facts_label(&[&task.title, &code]);
            if *reason == TaskReason::Edited {
                row.note = Some((
                    edit_note(c, view.as_ref(), true)
                        .unwrap_or_else(|| c.t("home.need.task.edited")),
                    Tone::Warning,
                ));
                row.when_tone = Tone::Warning;
                let _ = newest_edit(task, Some(&edits));
                return row;
            }
            let edit_at = view
                .as_ref()
                .and_then(|v| v.record.as_ref().map(|r| r.at))
                .or(task.edited_at);
            let changed = view.as_ref().filter(|v| {
                edit_at.is_some_and(|at| now - at < 14.0 * DAY) && !title_only(&v.changes)
            });
            let meta = match reason {
                TaskReason::Returned => c.t("home.need.task.returned"),
                TaskReason::Overdue => c.t("home.need.task.overdue"),
                TaskReason::Short => c.tv(
                    "home.need.task.short",
                    &[(
                        "duration",
                        s(f.countdown(
                            now + (task.due_at.unwrap_or(0.0) - task.opens_at.unwrap_or(0.0)),
                        )),
                    )],
                ),
                _ => c.tv(
                    "home.need.task.due",
                    &[("when", s(f.due_label(task.due_at.unwrap_or(0.0))))],
                ),
            };
            row.meta.push((
                meta,
                if *reason == TaskReason::Overdue {
                    Tone::Danger
                } else {
                    Tone::Plain
                },
            ));
            if *draft {
                row.meta.push(plain(c.t("home.need.task.draft")));
            }
            row.note = changed
                .and_then(|v| edit_note(c, Some(v), false))
                .map(|t| (t, Tone::Muted));
            let late = *reason == TaskReason::Overdue
                || (*reason == TaskReason::Returned && task.due_at.is_some_and(|d| d < now));
            row.when = if late {
                Some(c.t("home.need.late"))
            } else {
                task.due_at.map(|d| f.from_now(d))
            };
            row.when_tone = match reason {
                TaskReason::Overdue => Tone::Danger,
                TaskReason::Returned => Tone::Warning,
                _ => near(task.due_at),
            };
        }
        NeedFacts::Exam {
            exam,
            sitting,
            disagree,
            window,
            ..
        } => {
            let closes = if *window { sitting.end } else { None };
            row.title = c.tv(
                "home.need.exam",
                &[
                    ("kind", s(c.t(&format!("exam.kind.{}", exam.kind.name())))),
                    ("course", s(c.name(&exam.course_code, None))),
                ],
            );
            match closes {
                Some(end) => row.meta.push(plain(
                    c.tv("home.need.exam.closes", &[("when", s(f.due_label(end)))]),
                )),
                None => {
                    row.meta.push(plain(f.relative_day(sitting.start)));
                    row.meta.push(plain(f.time(sitting.start)));
                }
            }
            match sitting.source {
                SittingSource::Six => row.meta.extend(sitting.room.clone().map(plain)),
                SittingSource::Edunex => row.meta.push(plain(c.t("home.need.exam.edunex"))),
            }
            if *disagree {
                row.note = Some((c.t("home.need.exam.disagree"), Tone::Warning));
            }
            let at = closes.unwrap_or(sitting.start);
            row.when = Some(f.from_now(at));
            row.when_tone = near(Some(at));
            row.said = row.title.clone();
        }
        NeedFacts::Attendance { health } => {
            let vars = [
                ("attended", n(health.attended.unwrap_or(0.0))),
                ("held", n(health.held.unwrap_or(0.0))),
                ("target", n(health.target)),
                ("best", n(percent(health.best.unwrap_or(0.0), 1.0))),
                ("course", s(code.clone())),
            ];
            let out = health.state == AttendanceState::Out;
            let tomorrow = !out && need.at.is_some();
            row.title = c.tv(
                if out {
                    "home.need.attendance.out"
                } else if tomorrow {
                    "home.need.attendance.tomorrow"
                } else {
                    "home.need.attendance.none"
                },
                &vars,
            );
            if let Some(at) = need.at.filter(|_| tomorrow) {
                row.meta.push(plain(f.time(at)));
            }
            row.meta.push((
                c.tv(
                    if out {
                        "home.need.attendance.outMeta"
                    } else {
                        "home.need.attendance.noneMeta"
                    },
                    &vars,
                ),
                if out { Tone::Danger } else { Tone::Warning },
            ));
            row.why = out.then(|| c.t("home.need.attendance.outWhy"));
            row.when_tone = if out { Tone::Danger } else { Tone::Warning };
            row.said = row.title.clone();
        }
        NeedFacts::Meeting {
            meeting,
            maybe_in_six,
        } => {
            row.title = c.tv(
                if meeting.online {
                    "home.need.meeting.online"
                } else {
                    "home.need.meeting"
                },
                &[
                    ("course", s(code.clone())),
                    ("day", s(f.relative_day(meeting.start))),
                ],
            );
            row.course = course;
            row.meta
                .push(plain(f.time_range(meeting.start, meeting.end)));
            if !maybe_in_six {
                row.meta.push(plain(c.t("home.today.notInSix")));
            }
            row.when = Some(f.from_now(meeting.start));
            row.said = match need.action {
                NeedAction::Open { .. } => {
                    c.tv("home.today.joinLabel", &[("course", s(code.clone()))])
                }
                _ => row.title.clone(),
            };
        }
        NeedFacts::Krs { closes_at, open } => {
            let at = if *open {
                closes_at - 1.0
            } else {
                need.at.unwrap_or(0.0)
            };
            let date = format!("{} {}", f.weekday_short(at), f.day_month(at));
            row.title = c.t("home.need.krs");
            row.meta.push(plain(c.tv(
                if *open {
                    "home.need.krs.closes"
                } else {
                    "home.need.krs.opens"
                },
                &[("date", s(date))],
            )));
            let when = if *open {
                *closes_at
            } else {
                need.at.unwrap_or(0.0)
            };
            row.when = Some(f.from_now(when));
            row.when_tone = if *open {
                near(Some(*closes_at))
            } else {
                Tone::Plain
            };
            row.said = row.title.clone();
        }
        NeedFacts::Bill { bill, overdue } => {
            let due = bill.next_due_at.unwrap_or(0.0);
            let date = format!("{} {}", f.weekday_short(due - 1.0), f.day_month(due - 1.0));
            let left = (bill.amount.unwrap_or(0.0) - bill.paid.unwrap_or(0.0)).max(0.0);
            row.title = c.tv("home.need.bill", &[("amount", s(rupiah(left)))]);
            row.meta.push((
                c.tv(
                    if *overdue {
                        "home.need.bill.overdue"
                    } else {
                        "home.need.bill.due"
                    },
                    &[("date", s(date))],
                ),
                if *overdue { Tone::Danger } else { Tone::Plain },
            ));
            row.when = Some(if *overdue {
                c.t("home.need.late")
            } else {
                f.from_now(due)
            });
            row.when_tone = if *overdue {
                Tone::Danger
            } else {
                near(Some(due))
            };
            row.said = row.title.clone();
        }
        NeedFacts::Class(facts) => {
            row.title = facts.session.course_name.clone();
            row.said = row.title.clone();
        }
    }
    if row.when_tone == Tone::Plain {
        row.when_tone = Tone::Muted;
    }
    row
}

/// What a Task's newest edit changed, as a row's note says it (`editNote`).
fn edit_note(
    c: &Ctx<'_>,
    view: Option<&edunex_core::task_edits::EditView>,
    after: bool,
) -> Option<String> {
    let view = view?;
    if view.checked.is_some() || view.state != EditState::Known {
        return None;
    }
    let date = |at: f64| format!("{}, {}", c.f.weekday_short(at), c.f.day_month(at));
    use edunex_core::models::TaskChange;
    if let Some(change) = date_move(&view.changes) {
        let change = match change {
            TaskChange::Deadline { to: None, .. } => c.t("home.move.deadlineRemoved"),
            TaskChange::Deadline {
                from: None,
                to: Some(to),
            } => c.tv("home.move.deadlineAdded", &[("date", s(date(*to)))]),
            TaskChange::Deadline {
                from: Some(from),
                to: Some(to),
            } => c.tv(
                if to < from {
                    "home.move.deadlineEarlier"
                } else {
                    "home.move.deadline"
                },
                &[("date", s(date(*to)))],
            ),
            TaskChange::Opens { to: None, .. } => c.t("home.move.opensNow"),
            TaskChange::Opens { to: Some(to), .. } => {
                c.tv("home.move.opens", &[("date", s(date(*to)))])
            }
            _ => return None,
        };
        return Some(c.tv(
            if after {
                "home.need.task.editedMove"
            } else {
                "home.need.task.changedMove"
            },
            &[("change", s(change))],
        ));
    }
    Some(c.tv(
        if after {
            "home.need.task.editedCount"
        } else {
            "home.need.task.changedCount"
        },
        &[("count", n(view.changes.len() as f64))],
    ))
}

// ---------------------------------------------------------------- Yang berubah

const IMPORTANT: [&str; 5] = [
    "alert.taskEdited.afterSubmit",
    "alert.handedBack",
    "alert.materialToday",
    "home.change.moved",
    "home.change.meeting",
];
const IMPORTANT_BODY: [&str; 2] = [
    "alert.taskEdited.afterSubmit.body",
    "alert.taskEdited.count.after",
];

fn change_icon(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::NewTask => "list-checks",
        AlertKind::NewMaterial => "file-text",
        AlertKind::TaskEdited => "pen-line",
        AlertKind::TaskHandedBack => "handed-back",
        AlertKind::TaskComment => "chat",
        AlertKind::ScheduleChanged => "calendar-clock",
        AlertKind::Meeting => "megaphone",
        AlertKind::Exam => "graduation-cap",
        AlertKind::Grade => "star",
        AlertKind::Krs => "shield-check",
        _ => "bell",
    }
}

fn alert_vars(text: &edunex_core::models::AlertText) -> Vec<(String, Var)> {
    text.vars
        .iter()
        .flatten()
        .map(|(k, v)| {
            (
                k.clone(),
                match v {
                    edunex_core::models::AlertTextVarsValue::Str(t) => Var::Str(t.clone()),
                    edunex_core::models::AlertTextVarsValue::Num(x) => Var::Num(*x),
                },
            )
        })
        .collect()
}

fn alert_text(c: &Ctx<'_>, text: &edunex_core::models::AlertText) -> String {
    let vars = alert_vars(text);
    let vars: Vec<(&str, Var)> = vars.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    c.tv(&text.key, &vars)
}

fn changes(
    c: &Ctx<'_>,
    b: &mut Beranda,
    home: &vm::Home,
    card: Option<&NowCard>,
    plan: &TodayPlan,
) {
    let all = &home.changes;
    // What the card or a row of Hari ini already says isn't said again.
    let moved: Vec<String> = card
        .and_then(|card| card.class.as_ref())
        .into_iter()
        .chain(plan.classes.iter().filter(|f| {
            class_statuses(c, f)
                .iter()
                .take(2)
                .any(|st| st.key == "moved")
        }))
        .map(|f| format!("schedule.moved:{}:", f.session.id))
        .collect();
    let meetings: Vec<String> = card
        .and_then(|card| card.meeting.as_ref())
        .into_iter()
        .chain(plan.announced.iter())
        .map(|m| {
            format!(
                "meeting:{}:{}",
                m.code,
                edunex_core::json::number_to_string(m.meeting.start)
            )
        })
        .collect();
    let above = |item: &Alert| {
        moved.iter().any(|p| item.id.starts_with(p.as_str())) || meetings.contains(&item.id)
    };
    let fresh: Vec<&Alert> = all.iter().filter(|a| !above(a)).collect();
    b.changes = fresh
        .iter()
        .take(CHANGES_SHOWN)
        .map(|a| change_row(c, a))
        .collect();
    if b.changes.is_empty() {
        b.changes_empty = Some(c.t(if all.is_empty() {
            "home.changes.none"
        } else {
            "home.changes.shown"
        }));
    }
}

fn change_row(c: &Ctx<'_>, item: &Alert) -> ChangeRow {
    let important = IMPORTANT.contains(&item.title.key.as_str())
        || item
            .body
            .as_ref()
            .is_some_and(|b| IMPORTANT_BODY.contains(&b.key.as_str()));
    let code = match item.title.vars.as_ref().and_then(|v| v.get("course")) {
        Some(edunex_core::models::AlertTextVarsValue::Str(code)) => Some(code.clone()),
        _ => None,
    };
    let title = alert_text(c, &item.title);
    let when = if c.f.day_offset(item.at) == 0.0 {
        c.f.time(item.at)
    } else {
        c.f.relative_day(item.at)
    };
    let body = item.body.as_ref().map(|b| alert_text(c, b));
    let whole = facts_label(&[&title, body.as_deref().unwrap_or("")]);
    ChangeRow {
        icon: change_icon(item.kind),
        important,
        color: code.as_deref().and_then(|code| c.color(code)),
        code,
        said: if body.is_some() {
            facts_label(&[&whole, &when])
        } else {
            facts_label(&[&title, &when])
        },
        title,
        when,
        go: of_route(&item.target),
    }
}

// ---------------------------------------------------------------- courses

fn courses(c: &Ctx<'_>, b: &mut Beranda) {
    let home = c.data.home();
    let Some(courses) = &home.courses else {
        let busy = ["edunex", "six"]
            .iter()
            .any(|s| matches!(c.data.source_state(s).as_str(), "connecting" | "live"));
        if !busy {
            b.courses_empty = Some(c.t("home.coursesUnavailable"));
        }
        return;
    };
    let changed = changed_page(c.data, "six.courses").is_some();
    b.courses_count = (!(changed && courses.is_empty())).then_some(courses.len());
    if courses.is_empty() {
        b.courses_empty = Some(c.t("home.noCourses"));
        return;
    }
    if courses.iter().any(|t| t.in_six) {
        b.budget_label = Some(c.t("presence.bar.label"));
    }
    let student: Option<SixStudent> = c.data.typed("six.student");
    let words = Words::new(c.lang, c.now);
    b.courses = courses
        .iter()
        .map(|course| {
            let health = home
                .context
                .as_ref()
                .and_then(|ctx| ctx.health_of(&course.code));
            let (budget, quiet) = if !course.in_six {
                (None, None)
            } else if health.and_then(|h| h.held).unwrap_or(0.0) == 0.0 {
                (None, Some(c.t("course.noMeetingsYet")))
            } else {
                (health.and_then(|h| budget(&words, h)), None)
            };
            let external = match (&course.edunex, &student) {
                (Some(e), _) => Some((c.t("action.openInEdunex"), edunex_course_url(e.course_id))),
                (None, Some(st)) => Some((c.t("action.openInSix"), six_status_url(&st.nim))),
                _ => None,
            };
            CourseRow {
                code: course.code.clone(),
                name: course.name.clone(),
                color: c.color(&course.code),
                budget,
                quiet,
                not_on_edunex: course.edunex.is_none().then(|| c.t("course.notOnEdunex")),
                external,
                opens: course.edunex.is_some(),
            }
        })
        .collect();
}

/// The course's absences in one line: the bar and its word (`AbsenceBudget` place="line").
fn budget(
    words: &Words,
    health: &edunex_core::attendance_health::AttendanceHealth,
) -> Option<Budget> {
    let w = budget_words(words, health, false)?;
    let bar = w.bar?;
    let mut pips = Vec::new();
    if bar.estimate {
        pips.extend(std::iter::repeat_n(
            Pip::Estimate,
            bar.allowed.max(0.0) as usize,
        ));
    } else {
        pips.extend(std::iter::repeat_n(Pip::Used, bar.used.max(0.0) as usize));
        pips.extend(std::iter::repeat_n(
            Pip::Left,
            (bar.allowed - bar.used).max(0.0) as usize,
        ));
        pips.extend(std::iter::repeat_n(Pip::Over, bar.over.max(0.0) as usize));
    }
    Some(Budget {
        full: !bar.estimate && bar.allowed > 0.0 && bar.used >= bar.allowed,
        pips,
        word: w.bold,
        tone: match w.tone {
            BarTone::Neutral => Tone::Plain,
            BarTone::Warning => Tone::Warning,
            BarTone::Danger => Tone::Danger,
        },
        said: w.label,
    })
}
