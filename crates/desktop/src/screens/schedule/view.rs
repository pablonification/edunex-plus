//! Jadwal's view model, toolkit-free (src/app/screens/schedule.tsx and schedule/{week,month,details}.tsx): the
//! header, the states above the grid, the week as a time grid with its blocks laid out as week.tsx lays them out,
//! the month as what's unusual in it, and what each block says when it's opened. Worked out from the datasets by
//! `crates/core`; every word from `src/core/strings`.

use super::world::{Words, World, facts_label, n, s};
use crate::vm::ColorId;
use edunex_core::attendance_health::{AttendanceHealth, AttendanceState, CountedIn};
use edunex_core::exams::{ExamSources, merge_exams};
use edunex_core::models::{
    AcademicCalendar, Announcement, CalendarEvent, CalendarKind, ClassSession, CourseOutline,
    Material, PresenceSession, SixStudent, Task, TaskStatus, UnreadSession,
};
use edunex_core::schedule::minute_of_day;
use edunex_core::tasks::{is_open_status, task_status};
use edunex_core::timetable::{
    EdunexCourses, EdunexMeeting, MonthGrid, MoveKind, OutsideMeeting, ScheduleDay, ScheduleInput,
    ScheduledClass, TaskWindow, clock_of, day_noon, edunex_meetings, is_empty_day, is_no_lectures,
    is_schedule_event, meetings_outside_six, month_grid, schedule_days, shift_day, side_by_side,
    task_windows, term_week, time_axis,
};
use edunex_core::wib::{day_start, week_start, wib_day};
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
/// A grid hour's height in px (week.tsx's HOUR_HEIGHT).
pub const HOUR_HEIGHT: f64 = 46.0;
/// Minutes a line of block text needs (a caption on a 15 px line).
const LINE: f64 = 15.0 * 60.0 / HOUR_HEIGHT;
const EDUNEX_WEB: &str = "https://edunex.itb.ac.id";
const SIX_WEB: &str = "https://six.itb.ac.id";

// ---------------------------------------------------------------- where the Student is

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Week,
    Month,
}

/// The view, the week's Monday and the month ("2026-10"); None = the current one.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub view: View,
    pub week: Option<String>,
    pub month: Option<String>,
}

impl Default for Place {
    fn default() -> Self {
        Place {
            view: View::Week,
            week: None,
            month: None,
        }
    }
}

/// Months from "2026-10" to "2027-01": 3.
fn months_between(from: &str, to: &str) -> i64 {
    let p = |m: &str| -> (i64, i64) {
        (
            m.get(0..4).and_then(|y| y.parse().ok()).unwrap_or(0),
            m.get(5..7).and_then(|y| y.parse().ok()).unwrap_or(0),
        )
    };
    let (a, b) = (p(from), p(to));
    (b.0 - a.0) * 12 + (b.1 - a.1)
}

// ---------------------------------------------------------------- what it shows

/// The icons the screen draws (src/app/ui/icons.tsx names), numbered as ui/screens/schedule/data.slint lists them
/// (some are there for the other screens' pieces).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Clock,
    MapPin,
    User,
    Info,
    History,
    Plus,
    Overlap,
    Hand,
    Video,
    Upload,
    CheckCircle,
    Calendar,
    BookOpen,
    Flag,
    ArrowRight,
    ArrowUpRight,
    /// The dashed ring of a meeting only Edunex announced (month cells).
    Ring,
}

/// A word's tone (Kit.tone in kit.slint): plain, muted, warning, danger, success, faint, accent, ITB.
#[allow(dead_code)] // Danger: red is for what is lost; nothing on Jadwal is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Muted,
    Warning,
    Danger,
    Success,
    Faint,
    Accent,
    Itb,
}

/// Where a button goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A screen of the app (src/core/route.ts): screen, key, tab.
    Route(String, String, String),
    /// Out of the app (Edunex, SIX, a meeting): never opened from here, only logged.
    External(String),
    /// Jadwal's week holding that day.
    Week(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub label: String,
    pub primary: bool,
    /// An icon before the words (Join's camera, Record's arrow out).
    pub icon: Option<Glyph>,
    /// The arrow on to the next thing, after the words.
    pub onward: bool,
    pub target: Target,
}

/// One fact in a block's details: an icon, its words, how loud.
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub icon: Glyph,
    pub text: String,
    pub tone: Tone,
    pub strong: bool,
    /// The room of an exam: big, as on the block.
    pub big: bool,
    /// What a dotted underline explains (Explained), when there's a reason behind it.
    pub why: Option<String>,
    /// A second line under it ("Sedang berlangsung").
    pub sub: Option<String>,
}

/// A row of a day's details (month view) or of the classes the app couldn't read.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailRow {
    /// "08:00–10:00", "23:59", "-".
    pub time: String,
    pub icon: Option<Glyph>,
    pub icon_tone: Tone,
    pub color: Option<ColorId>,
    pub code: String,
    pub title: String,
    pub strong: bool,
    pub tone: Tone,
    /// "TVST C · Berubah"; the clash after it in amber.
    pub sub: String,
    pub clash: String,
}

/// What a block says when it's opened (details.tsx), or a day of the month (DayDetails).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Details {
    /// The head: the course's code and color, what kind of thing, its title.
    pub code: String,
    pub color: Option<ColorId>,
    pub kind: String,
    pub title: String,
    /// A day's period ("Masa UTS"), under its date.
    pub period: String,
    /// A line under the title (the unread classes' hint).
    pub lead: String,
    pub facts: Vec<Fact>,
    pub rows: Vec<DetailRow>,
    /// "Presensi Edunex dibuka sampai 09:30", with its why (how long is left) and its button.
    pub presence: Option<(String, String, Action)>,
    pub actions: Vec<Action>,
    /// The panel's accessible name.
    pub said: String,
}

/// A note above the grid (SixPageNote, NeedsSix, notCovered).
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub rows: Vec<String>,
    /// 1 warning, 4 neutral (Notice tones); 5 the slim "needs SIX" line.
    pub tone: i32,
    pub button: Option<Action>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub title: String,
    pub description: String,
    pub view_label: String,
    pub week_label: String,
    pub month_label: String,
    pub week: bool,
    pub prev: String,
    pub this: String,
    pub next: String,
    /// On the current week or month: "Minggu ini" does nothing (and looks it).
    pub current: bool,
    pub export: String,
    pub export_enabled: bool,
    pub export_why: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    Class,
    Exam,
    Meeting,
}

/// A word on a block in its tone (MarkWords).
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    pub tone: Tone,
    pub strong: bool,
}

/// A block on the grid (GridBlock + ClassBlock / MeetingBlock).
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    /// Minutes after midnight, the end drawn to the next 5 minutes.
    pub from: f64,
    pub to: f64,
    pub column: usize,
    pub columns: usize,
    /// Over blocks still running when it starts: drawn above them, moved right 14 px each.
    pub depth: usize,
    /// How many 15 px lines its text has room for.
    pub lines: usize,
    pub color: Option<ColorId>,
    pub stripe_dashed: bool,
    pub stripe_faded: bool,
    pub live: bool,
    pub past: bool,
    pub uncertain: bool,
    /// Beside another block: its time fills the first line.
    pub narrow: bool,
    /// One line only (under 50 minutes): its start and code ("08:00 PL3002").
    pub short: String,
    pub start: String,
    pub end: String,
    pub code: String,
    /// The course's name (a class), or "Pertemuan 3" (a meeting); an exam's whole first line ("UTS · DK4073").
    pub name: String,
    pub room: String,
    pub room_none: bool,
    pub show_room: bool,
    /// "Belum pasti", beside the time (or the code, narrow).
    pub uncertain_word: String,
    /// The clash's other codes on its own line, narrow ("PL3032").
    pub clash_line: String,
    pub words: Vec<Word>,
    /// What's unusual as icons when the block is short: moved, extra, clash.
    pub icon_moved: bool,
    pub icon_extra: bool,
    pub icon_clash: bool,
    /// A meeting: "Daring" on its own line, the camera beside the time, "Tidak ada di SIX".
    pub online_word: String,
    pub online_icon: bool,
    pub not_in_six: String,
    pub join: Option<Action>,
    pub said: String,
    pub details: Details,
}

/// A chip in the lane under the day heads (a hand-in window or a deadline), or the unread chip under the date.
#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    /// 0 a window to hand in, 1 a window done, 2 a deadline, 3 classes the app couldn't read.
    pub kind: i32,
    /// "23:59" (a deadline).
    pub time: String,
    pub code: String,
    pub color: Option<ColorId>,
    pub text: String,
    pub said: String,
    pub details: Details,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GridDay {
    pub key: String,
    /// "Kamis, 8 Oktober": what a screen reader says for the column.
    pub said: String,
    pub weekday: String,
    pub date: String,
    pub today: bool,
    pub wide: bool,
    /// 0 none, 1 today, 2 a period without regular lectures.
    pub tone: i32,
    pub note: String,
    pub unread: Option<Chip>,
    pub lane: Vec<Chip>,
    pub blocks: Vec<Block>,
    /// Minutes after midnight now, on today's column only.
    pub now: Option<f64>,
}

/// ITB's period over the days it covers ("Masa UTS · 12–16 Okt").
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub from: usize,
    pub to: usize,
    pub row: usize,
    pub name: String,
    pub span: String,
    pub uncertain: String,
    pub said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Week {
    pub from: f64,
    pub to: f64,
    /// Each hour's line and its label (the last line has none).
    pub marks: Vec<(f64, String)>,
    pub lane_label: String,
    pub has_lane: bool,
    pub bands: Vec<Band>,
    pub band_rows: usize,
    pub days: Vec<GridDay>,
    /// The most blocks side by side on a wide day: each keeps room for its start and code.
    pub lanes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonthLine {
    pub icon: Option<Glyph>,
    /// An exam's activity as a tag ("UTS") in place of the icon.
    pub tag: String,
    pub text: String,
    pub full: String,
    pub tone: Tone,
    pub strong: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonthCell {
    pub day: String,
    pub number: String,
    pub in_month: bool,
    pub today: bool,
    /// ITB's period behind the day, tinted.
    pub period: bool,
    /// Its name on its first day (and each Monday it runs into).
    pub named: String,
    pub lines: Vec<MonthLine>,
    pub more: String,
    pub routine: String,
    /// A weekly clash: a quiet icon beside the count.
    pub clash_quiet: bool,
    /// A clash to choose in, in amber ("Bentrok 16:00").
    pub clash_loud: String,
    pub said: String,
    pub details: Details,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Month {
    pub weekdays: Vec<String>,
    pub cells: Vec<MonthCell>,
}

/// Everything Jadwal shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Jadwal {
    pub header: Header,
    /// SIX's timetable is on its way: the shape of a week.
    pub waiting: bool,
    pub notes: Vec<Note>,
    pub not_covered: String,
    pub week: Option<Week>,
    pub month: Option<Month>,
}

// ---------------------------------------------------------------- the data

/// What Jadwal reads (`useScheduleInput` and the ScheduleWorld), from the datasets.
pub struct Input {
    pub schedule: ScheduleInput,
    /// The months ("2026-10") whose own SIX timetable page was read.
    pub months: Vec<String>,
    /// SIX's timetable was read; else this is what Edunex knows.
    pub six: bool,
    pub tasks: Vec<Task>,
    pub outline: BTreeMap<String, CourseOutline>,
    pub presence: BTreeMap<String, Vec<PresenceSession>>,
    pub student: Option<SixStudent>,
    exam_ids: HashMap<String, String>,
    /// Each course's attendance, as Presensi works it out (the details' `AttendanceFact`).
    health: HashMap<String, AttendanceHealth>,
}

impl Input {
    /// undefined until SIX's timetable or anything from Edunex or ITB's calendar is known.
    pub fn of(world: &World) -> Option<Input> {
        let schedule: Option<Vec<ClassSession>> = world.dataset("six.schedule");
        let months: Option<Vec<String>> = world.dataset("six.scheduleMonths");
        let unread: Option<Vec<UnreadSession>> = world.dataset("six.scheduleUnread");
        let materials: Option<BTreeMap<String, Vec<Material>>> = world.dataset("edunex.materials");
        let announcements: Option<BTreeMap<String, Vec<Announcement>>> =
            world.dataset("edunex.announcements");
        let presence: Option<BTreeMap<String, Vec<PresenceSession>>> =
            world.dataset("edunex.presence");
        let tasks: Option<Vec<Task>> = world.dataset("edunex.tasks");
        let calendar: Option<AcademicCalendar> = world.dataset("itb.calendar");
        if schedule.is_none() && tasks.is_none() && presence.is_none() && calendar.is_none() {
            return None;
        }
        // Minute precision, as the window works it out.
        let now = (world.now / MINUTE).floor() * MINUTE;
        let mut codes: Vec<String> = world.courses.iter().map(|c| c.code.clone()).collect();
        for s in schedule.iter().flatten() {
            if !codes.contains(&s.course_code) {
                codes.push(s.course_code.clone());
            }
        }
        let all_tasks = tasks.clone().unwrap_or_default();
        let open: Vec<Task> = all_tasks
            .iter()
            .filter(|t| is_open_status(task_status(t, now)))
            .cloned()
            .collect();
        let edunex = EdunexCourses {
            materials: materials.as_ref(),
            announcements: announcements.as_ref(),
            presence: presence.as_ref(),
        };
        let windows = task_windows(
            presence.as_ref(),
            schedule.as_deref().unwrap_or(&[]),
            &all_tasks,
        );
        let events = calendar
            .as_ref()
            .map(|c| c.events.clone())
            .unwrap_or_default();
        let student: Option<SixStudent> = world.dataset("six.student");
        let outline: BTreeMap<String, CourseOutline> =
            world.dataset("edunex.outline").unwrap_or_default();
        let edunex_exams = world.dataset("edunex.exams");
        let exams = merge_exams(&ExamSources {
            schedule: schedule.as_deref(),
            edunex_exams: edunex_exams.as_ref(),
            tasks: tasks.as_deref(),
            outline: Some(&outline),
            calendar: calendar.as_ref(),
            term: student.as_ref().map(|s| s.term.as_str()),
            courses: (!world.courses.is_empty()).then_some(codes.as_slice()),
            now,
        });
        let exam_ids = exams
            .iter()
            .flat_map(|exam| exam.six.iter().map(|s| (s.id.clone(), exam.id.clone())))
            .collect();
        let (input, months, six) = match schedule {
            None => (
                ScheduleInput {
                    tasks: open,
                    events,
                    windows,
                    edunex: edunex_meetings(&codes, edunex),
                    ..Default::default()
                },
                Vec::new(),
                false,
            ),
            Some(schedule) => {
                let unread = unread.unwrap_or_default();
                let outside = meetings_outside_six(
                    &codes,
                    Some(&schedule),
                    months.as_deref(),
                    edunex,
                    &unread,
                );
                (
                    ScheduleInput {
                        schedule,
                        outside,
                        tasks: open,
                        events,
                        windows,
                        edunex: Vec::new(),
                        unread,
                    },
                    months.unwrap_or_default(),
                    true,
                )
            }
        };
        Some(Input {
            schedule: input,
            months,
            six,
            tasks: all_tasks,
            outline,
            presence: presence.unwrap_or_default(),
            student,
            exam_ids,
            health: crate::screens::presence::view::attendance(world)
                .map(|a| a.courses.into_iter().map(|c| (c.code, c.health)).collect())
                .unwrap_or_default(),
        })
    }

    fn lecturer(&self, code: &str) -> Option<String> {
        self.outline.get(code).and_then(|o| o.lecturer.clone())
    }
}

/// What every block reads besides its own item (the ScheduleWorld).
struct Ctx<'a> {
    w: &'a Words,
    world: &'a World,
    input: &'a Input,
    /// The real moment (not floored to the minute), as the now line and "live" read it.
    now: f64,
}

impl Ctx<'_> {
    fn t(&self, key: &str) -> String {
        self.w.t(key)
    }
    fn tv(&self, key: &str, vars: &[(&str, edunex_core::Var)]) -> String {
        self.w.tv(key, vars)
    }
    fn time(&self, ms: f64) -> String {
        self.w.f.time(ms)
    }
    fn range(&self, start: f64, end: f64) -> String {
        self.w.f.time_range(start, end)
    }
}

// ---------------------------------------------------------------- the screen

/// Jadwal at `place`, in `w`'s language.
pub fn jadwal(world: &World, w: &Words, place: &Place) -> Jadwal {
    let input = Input::of(world);
    let now = world.now;
    let today = wib_day(now);
    let this_week = week_start(&today);
    let this_month = today[..7].to_string();
    let monday = place.week.clone().unwrap_or_else(|| this_week.clone());
    let days: Vec<String> = (0..7).map(|i| shift_day(&monday, i)).collect();
    let month = month_grid(
        now,
        months_between(&this_month, place.month.as_deref().unwrap_or(&this_month)),
    );
    let week = place.view == View::Week;
    let current = if week {
        monday == this_week
    } else {
        month.month == this_month
    };
    let events = input
        .as_ref()
        .map(|i| i.schedule.events.as_slice())
        .unwrap_or(&[]);
    let range = w.f.day_range(&days[0], &days[6]);
    let description = if week {
        match input.as_ref().and_then(|_| term_week(events, &monday)) {
            Some(nth) => w.tv(
                "schedule.weekOf",
                &[("n", n(nth as f64)), ("range", s(range))],
            ),
            None => range,
        }
    } else {
        month_title(w, &month.month)
    };
    let header = header(world, w, week, current, description);
    let changed = world.changed_page(&["six.schedule"]);
    let six = world.source("six");
    let waiting = match &input {
        None => true,
        Some(i) => {
            !i.six
                && matches!(
                    six,
                    super::world::Connection::Connecting | super::world::Connection::Live
                )
                && changed.is_none()
        }
    };
    let mut out = Jadwal {
        header,
        waiting,
        notes: Vec::new(),
        not_covered: String::new(),
        week: None,
        month: None,
    };
    let Some(input) = input.filter(|_| !waiting) else {
        return out;
    };
    if let Some(note) = six_page_note(world, w, &["six.schedule"]) {
        out.notes.push(note);
    }
    if !input.six && changed.is_none() {
        out.notes.push(Note {
            title: w.t("schedule.needsSix"),
            body: w.t("schedule.needsSix.hint"),
            rows: Vec::new(),
            tone: 5,
            button: (six == super::world::Connection::SignedOut).then(|| Action {
                label: w.t("schedule.signInSix"),
                primary: false,
                icon: None,
                onward: false,
                target: Target::External("sign-in:six".into()),
            }),
        });
    }
    let visible: Vec<String> = if week {
        days.clone()
    } else {
        month
            .weeks
            .iter()
            .flatten()
            .filter(|d| d.starts_with(&month.month))
            .cloned()
            .collect()
    };
    if input.six
        && !visible
            .iter()
            .any(|d| input.months.iter().any(|m| d[..7] == *m))
    {
        out.not_covered = w.t("schedule.notCovered");
    }
    let ctx = Ctx {
        w,
        world,
        input: &input,
        now,
    };
    if week {
        out.week = Some(week_view(&ctx, &days));
    } else {
        out.month = Some(month_view(&ctx, &month));
    }
    out
}

fn month_title(w: &Words, month: &str) -> String {
    let m: usize = month[5..7].parse().unwrap_or(1);
    format!("{} {}", edunex_core::intl::month(w.lang, m), &month[..4])
}

fn header(world: &World, w: &Words, week: bool, current: bool, description: String) -> Header {
    let schedule: Option<Vec<ClassSession>> = world.dataset("six.schedule");
    let tasks: Option<Vec<Task>> = world.dataset("edunex.tasks");
    let calendar: Option<AcademicCalendar> = world.dataset("itb.calendar");
    let anything = schedule.is_some_and(|s| !s.is_empty())
        || tasks.is_some_and(|t| t.iter().any(|t| t.due_at.is_some()))
        || calendar.is_some_and(|c| !c.events.is_empty());
    Header {
        title: w.t("nav.schedule"),
        description,
        view_label: w.t("schedule.view"),
        week_label: w.t("schedule.view.week"),
        month_label: w.t("schedule.view.month"),
        week,
        prev: w.t(if week {
            "schedule.prevWeek"
        } else {
            "schedule.prevMonth"
        }),
        this: w.t(if week {
            "schedule.thisWeek"
        } else {
            "schedule.thisMonth"
        }),
        next: w.t(if week {
            "schedule.nextWeek"
        } else {
            "schedule.nextMonth"
        }),
        current,
        export: w.t("schedule.export"),
        export_enabled: anything,
        export_why: if anything {
            String::new()
        } else {
            w.t("schedule.export.disabled")
        },
    }
}

/// What the screen says about SIX's timetable page (SixPageNote): a page whose layout changed, else the rows
/// the app left out.
pub fn six_page_note(world: &World, w: &Words, datasets: &[&str]) -> Option<Note> {
    let student: Option<SixStudent> = world.dataset("six.student");
    let open = |name: &str| Action {
        label: w.t("sixPage.openSix"),
        primary: false,
        icon: None,
        onward: false,
        target: Target::External(match &student {
            Some(st) => edunex_core::links::six_page_of(name, &six_address(st)),
            None => SIX_WEB.into(),
        }),
    };
    if let Some(page) = world.changed_page(datasets) {
        let name = datasets
            .iter()
            .find(|d| page.iter().any(|p| p == *d))
            .copied()
            .unwrap_or(datasets[0]);
        let body = match world.fetched_at(name) {
            Some(at) => w.tv(
                "sixPage.changedSince",
                &[("when", s(w.f.day_time_word(at)))],
            ),
            None => w.t("sixPage.changedNever"),
        };
        return Some(Note {
            title: w.t("sixPage.changed"),
            body,
            rows: Vec::new(),
            tone: 1,
            button: Some(open(name)),
        });
    }
    let skipped: BTreeMap<String, Vec<edunex_core::models::SkippedRow>> =
        world.dataset("six.skipped").unwrap_or_default();
    let left: Vec<&str> = datasets
        .iter()
        .copied()
        .filter(|d| skipped.get(*d).is_some_and(|r| !r.is_empty()))
        .collect();
    let rows: Vec<&edunex_core::models::SkippedRow> =
        left.iter().flat_map(|d| skipped[*d].iter()).collect();
    if rows.is_empty() {
        return None;
    }
    let blank = rows.iter().all(|r| r.blank.unwrap_or(false));
    let count = [("count", n(rows.len() as f64))];
    Some(Note {
        title: w.tv(
            if blank {
                "skipped.blankTitle"
            } else {
                "skipped.title"
            },
            &count,
        ),
        body: w.tv(
            if blank {
                "skipped.blankBody"
            } else {
                "skipped.body"
            },
            &count,
        ),
        rows: rows.iter().map(|r| r.row.clone()).collect(),
        tone: 4,
        button: Some(open(left[0])),
    })
}

fn six_address(student: &SixStudent) -> edunex_core::links::SixAddress<'_> {
    edunex_core::links::SixAddress {
        nim: &student.nim,
        student_id: &student.student_id,
        term: &student.term,
    }
}

/// SIX's timetable on `day`'s month (OpenSixTimetable).
fn open_six_timetable(ctx: &Ctx, day: &str, primary: bool) -> Action {
    Action {
        label: ctx.t("schedule.unread.open"),
        primary,
        icon: Some(Glyph::ArrowUpRight),
        onward: false,
        target: Target::External(match &ctx.input.student {
            Some(st) => {
                edunex_core::links::six_timetable_url(&six_address(st), Some(day_noon(day)))
            }
            None => SIX_WEB.into(),
        }),
    }
}

// ---------------------------------------------------------------- the week

fn week_view(ctx: &Ctx, days: &[String]) -> Week {
    let input = ctx.input;
    let plan = schedule_days(days, &input.schedule);
    let today = wib_day(ctx.now);
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for day in &plan {
        spans.extend(day.classes.iter().map(|c| (c.session.start, c.session.end)));
        spans.extend(day.outside.iter().map(|m| (m.start, m.end)));
        spans.extend(day.edunex.iter().map(|m| (m.start, m.end)));
    }
    let hours = time_axis(&spans);
    let events: Vec<&CalendarEvent> = input
        .schedule
        .events
        .iter()
        .filter(|e| is_schedule_event(e.kind) && e.first_day <= days[6] && e.last_day >= days[0])
        .collect();
    let busy: Vec<bool> = plan
        .iter()
        .map(|day| {
            !is_empty_day(day)
                || events
                    .iter()
                    .any(|e| e.first_day == day.day && e.last_day == day.day)
        })
        .collect();
    let mut lanes = 1;
    let grid: Vec<GridDay> = plan
        .iter()
        .enumerate()
        .map(|(i, day)| {
            let at = day_start(&day.day);
            let noon = at + 12.0 * HOUR;
            let wide = i < 5 || busy[i];
            let laid = lay_out(day);
            lanes = lanes.max(laid.iter().map(|p| p.columns).max().unwrap_or(1));
            let lane: Vec<Chip> = day
                .windows
                .iter()
                .map(|w| window_chip(ctx, w))
                .chain(day.due.iter().map(|t| due_chip(ctx, t)))
                .collect();
            let note = if input.six
                && is_empty_day(day)
                && day.holiday.is_none()
                && input.months.iter().any(|m| day.day[..7] == *m)
                && i < 5
            {
                ctx.t("schedule.free")
            } else {
                String::new()
            };
            GridDay {
                key: day.day.clone(),
                said: ctx.w.f.date_long(at),
                weekday: ctx.w.f.weekday_short(noon),
                date: day.day[8..10].trim_start_matches('0').to_string(),
                today: day.day == today,
                wide,
                tone: if day.day == today {
                    1
                } else if day.events.iter().any(|e| is_no_lectures(e.kind)) {
                    2
                } else {
                    0
                },
                note,
                unread: (!day.unread.is_empty()).then(|| unread_chip(ctx, day)),
                lane,
                blocks: laid.iter().map(|p| block(ctx, p)).collect(),
                now: (day.day == today)
                    .then(|| minute_of_day(ctx.now))
                    .filter(|m| *m >= hours.from && *m <= hours.to),
            }
        })
        .collect();
    let has_lane = grid.iter().any(|d| !d.lane.is_empty());
    // Bands that share days go on separate lines.
    let mut sorted: Vec<(usize, usize, &CalendarEvent)> = events
        .iter()
        .map(|e| {
            let from = days.iter().position(|d| *d == e.first_day).unwrap_or(0);
            let to = days.iter().position(|d| *d == e.last_day).unwrap_or(6);
            (from, to, *e)
        })
        .collect();
    sorted.sort_by_key(|b| b.0);
    let mut rows: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut bands = Vec::new();
    for (from, to, e) in sorted {
        let row = match rows
            .iter()
            .position(|r| r.iter().all(|(f, t)| *t < from || *f > to))
        {
            Some(r) => r,
            None => {
                rows.push(Vec::new());
                rows.len() - 1
            }
        };
        rows[row].push((from, to));
        let short = grid[from..=to].iter().all(|d| !d.wide) && to - from + 1 < 4;
        let span = ctx.w.f.day_range(&e.first_day, &e.last_day);
        let uncertain = plan.iter().any(|d| {
            d.classes
                .iter()
                .any(|c| c.uncertain.as_ref().is_some_and(|u| u.id == e.id))
        });
        bands.push(Band {
            from,
            to,
            row,
            name: period_name(ctx.w, e),
            span: if short { String::new() } else { span.clone() },
            uncertain: if uncertain {
                ctx.t("schedule.band.uncertain")
            } else {
                String::new()
            },
            said: facts_label(&[&e.title, &span]),
        });
    }
    let mut marks = Vec::new();
    let mut minute = hours.from;
    while minute <= hours.to {
        marks.push((
            minute,
            if minute < hours.to {
                clock_of(minute)
            } else {
                String::new()
            },
        ));
        minute += 60.0;
    }
    Week {
        from: hours.from,
        to: hours.to,
        marks,
        lane_label: ctx.t("schedule.lane"),
        has_lane,
        band_rows: rows.len(),
        bands,
        days: grid,
        lanes,
    }
}

/// "Masa UTS", "Libur Hari Raya Natal": the period a day falls in, in a few words.
pub fn period_name(w: &Words, event: &CalendarEvent) -> String {
    let key = match event.kind {
        CalendarKind::Uts => "uts",
        CalendarKind::Uas => "uas",
        CalendarKind::LectureStart => "lecture-start",
        CalendarKind::LectureEnd => "lecture-end",
        CalendarKind::Drs => "drs",
        CalendarKind::Urs => "urs",
        CalendarKind::Holiday => return holiday_name(&event.title),
        _ => return event.title.clone(),
    };
    w.t(&format!("calendar.kind.{key}"))
}

/// "Libur Kuliah dalam rangka Hari Raya Natal" → "Libur Hari Raya Natal": ITB's titles are long.
fn holiday_name(title: &str) -> String {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^Libur(?:\s+Kuliah)?\s+(?:dalam\s+rangka\s+)?(.+?)\s*\**\)?$")
            .expect("holiday")
    });
    static STARS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\*+\)?$").expect("stars"));
    match NAME.captures(title.trim()) {
        Some(c) => format!("Libur {}", STARS.replace(&c[1], "").trim()),
        None => title.to_string(),
    }
}

// ---------------------------------------------------------------- blocks

#[derive(Clone, Debug)]
enum Item<'a> {
    Class(&'a ScheduledClass),
    Outside(&'a OutsideMeeting),
    Edunex(&'a EdunexMeeting),
}

impl Item<'_> {
    fn start(&self) -> f64 {
        match self {
            Item::Class(c) => c.session.start,
            Item::Outside(m) => m.start,
            Item::Edunex(m) => m.start,
        }
    }
    fn end(&self) -> f64 {
        match self {
            Item::Class(c) => c.session.end,
            Item::Outside(m) => m.end,
            Item::Edunex(m) => m.end,
        }
    }
}

struct Laid<'a> {
    item: Item<'a>,
    column: usize,
    columns: usize,
    depth: usize,
    /// When a block drawn over it starts: its text stays above that.
    until: f64,
}

/// How many lines of text a block of that length holds.
pub fn lines_for(minutes: f64) -> usize {
    1.max(((minutes - 8.0 * (60.0 / HOUR_HEIGHT)) / LINE).floor() as i64) as usize
}

/// A day's blocks laid out (`layOut`): a block that starts while another runs is drawn over it, moved right a
/// little, as in a diary; when it starts too soon after for that one to say its time and code above it, those
/// blocks go side by side instead.
fn lay_out(day: &ScheduleDay) -> Vec<Laid<'_>> {
    let mut items: Vec<Item> = day
        .classes
        .iter()
        .map(Item::Class)
        .chain(day.outside.iter().map(Item::Outside))
        .chain(day.edunex.iter().map(Item::Edunex))
        .collect();
    edunex_core::js::sort_by(&mut items, &|a: &Item, b: &Item| {
        (a.start() - b.start())
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(
                (b.end() - a.end())
                    .partial_cmp(&0.0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });
    let mut groups: Vec<Vec<Item>> = Vec::new();
    let mut end = f64::NEG_INFINITY;
    for item in items {
        if item.start() >= end {
            groups.push(Vec::new());
            end = item.end();
        } else {
            end = end.max(item.end());
        }
        groups.last_mut().expect("a group").push(item);
    }
    let mut out = Vec::new();
    for group in groups {
        let under = |i: usize| -> Vec<usize> {
            (0..i)
                .filter(|&o| group[o].end() > group[i].start())
                .collect()
        };
        let room_above = (0..group.len()).all(|i| {
            under(i)
                .iter()
                .all(|&o| lines_for((group[i].start() - group[o].start()) / MINUTE) >= 2)
        });
        if !room_above {
            let spans: Vec<(f64, f64)> = group.iter().map(|it| (it.start(), it.end())).collect();
            for p in side_by_side(&spans) {
                out.push(Laid {
                    item: group[p.index].clone(),
                    column: p.column,
                    columns: p.columns,
                    depth: 0,
                    until: group[p.index].end(),
                });
            }
            continue;
        }
        let base = out.len();
        for (i, item) in group.iter().enumerate() {
            let below = under(i);
            let mut depth = 0;
            for &o in &below {
                let other = &mut out[base + o];
                other.until = other.until.min(item.start());
                depth = depth.max(other.depth + 1);
            }
            out.push(Laid {
                item: item.clone(),
                column: 0,
                columns: 1,
                depth,
                until: item.end(),
            });
        }
    }
    out
}

/// Minutes after midnight, the end drawn to the next 5 minutes (SIX's "12:59" fills to 13:00).
fn span(start: f64, end: f64) -> (f64, f64) {
    let from = minute_of_day(start);
    let to = (24.0 * 60.0_f64).min(from + ((end - start) / MINUTE).round());
    (from, (to / 5.0).ceil() * 5.0)
}

fn block(ctx: &Ctx, p: &Laid) -> Block {
    let (from, to) = span(p.item.start(), p.item.end());
    let minutes = if p.until < p.item.end() {
        ((p.until - p.item.start()) / MINUTE).round()
    } else {
        to - from
    };
    let lines = lines_for(minutes);
    match &p.item {
        Item::Class(c) => class_block(ctx, c, from, to, lines, p),
        Item::Outside(m) => meeting_block(
            ctx,
            &Meeting::from_outside(m),
            from,
            to,
            lines,
            p,
            ctx.input.six && !m.maybe_in_six,
        ),
        Item::Edunex(m) => meeting_block(
            ctx,
            &Meeting::from_edunex(m),
            from,
            to,
            lines,
            p,
            ctx.input.six,
        ),
    }
}

fn empty_block(kind: BlockKind, from: f64, to: f64, lines: usize, p: &Laid) -> Block {
    Block {
        kind,
        from,
        to,
        column: p.column,
        columns: p.columns,
        depth: p.depth,
        lines,
        color: None,
        stripe_dashed: false,
        stripe_faded: false,
        live: false,
        past: false,
        uncertain: false,
        narrow: p.columns > 1,
        short: String::new(),
        start: String::new(),
        end: String::new(),
        code: String::new(),
        name: String::new(),
        room: String::new(),
        room_none: false,
        show_room: false,
        uncertain_word: String::new(),
        clash_line: String::new(),
        words: Vec::new(),
        icon_moved: false,
        icon_extra: false,
        icon_clash: false,
        online_word: String::new(),
        online_icon: false,
        not_in_six: String::new(),
        join: None,
        said: String::new(),
        details: Details::default(),
    }
}

fn class_block(ctx: &Ctx, c: &ScheduledClass, from: f64, to: f64, lines: usize, p: &Laid) -> Block {
    let session = &c.session;
    let code = &session.course_code;
    let live = session.start <= ctx.now && ctx.now < session.end;
    let past = session.end <= ctx.now;
    let time = ctx.range(session.start, session.end);
    let room = session
        .room
        .clone()
        .unwrap_or_else(|| ctx.t("schedule.room.none"));
    let mut marks: Vec<String> = Vec::new();
    if c.uncertain.is_some() {
        marks.push(ctx.t("schedule.uncertain.short"));
    }
    if let Some(moved) = &c.moved {
        marks.push(ctx.t(if moved.kinds == [MoveKind::Room] {
            "schedule.mark.room"
        } else {
            "schedule.mark.moved"
        }));
    }
    if c.extra {
        marks.push(ctx.t("schedule.mark.extra"));
    }
    for o in &c.overlaps {
        marks.push(ctx.tv("schedule.mark.overlap", &[("code", s(&o.code))]));
    }
    let first = if c.exam {
        format!("{} {code}", session.activity)
    } else {
        code.clone()
    };
    let mut facts: Vec<&str> = vec![first.as_str(), time.as_str(), room.as_str()];
    facts.extend(marks.iter().map(String::as_str));
    let said = facts_label(&facts);
    let narrow = p.columns > 1;
    let clash_line = narrow && !c.overlaps.is_empty();
    let room_line = if clash_line { 4 } else { 3 };
    let mut b = empty_block(
        if c.exam {
            BlockKind::Exam
        } else {
            BlockKind::Class
        },
        from,
        to,
        lines,
        p,
    );
    b.color = ctx.world.color(code);
    b.stripe_faded = c.uncertain.is_some();
    b.live = live;
    b.past = past;
    b.uncertain = c.uncertain.is_some();
    b.short = format!("{} {code}", ctx.time(session.start));
    b.start = ctx.time(session.start);
    b.end = ctx.time(session.end);
    b.code = code.clone();
    b.room = room;
    b.room_none = session.room.is_none();
    b.said = said;
    if c.exam {
        b.name = facts_label(&[&session.activity, code]);
        b.show_room = lines >= 2;
        b.details = class_details(ctx, c);
        return b;
    }
    b.name = ctx.world.name(code, Some(&session.course_name));
    b.show_room = lines >= room_line;
    if c.uncertain.is_some() {
        b.uncertain_word = ctx.t("schedule.uncertain.short");
    }
    if clash_line && lines >= 3 {
        b.clash_line = c
            .overlaps
            .iter()
            .map(|o| o.code.as_str())
            .collect::<Vec<_>>()
            .join(", ");
    }
    if !live && !narrow && lines < 4 {
        b.icon_moved = c.moved.is_some();
        b.icon_extra = c.extra;
        b.icon_clash = !c.overlaps.is_empty();
    }
    if lines > room_line {
        b.words = mark_words(ctx, c, narrow)
            .into_iter()
            .take(lines - room_line)
            .collect();
    }
    b.details = class_details(ctx, c);
    b
}

/// What's unusual about a class, in words, the clash first (MarkWords).
fn mark_words(ctx: &Ctx, c: &ScheduledClass, narrow: bool) -> Vec<Word> {
    let mut words = Vec::new();
    let quiet = |text: String| Word {
        text,
        tone: Tone::Muted,
        strong: false,
    };
    if !narrow {
        for o in &c.overlaps {
            words.push(Word {
                text: ctx.tv("schedule.mark.overlap", &[("code", s(&o.code))]),
                tone: Tone::Warning,
                strong: true,
            });
        }
    }
    match &c.moved {
        Some(moved) if moved.kinds.iter().any(|k| *k != MoveKind::Room) => {
            let usual = format!(
                "{}–{}",
                clock_of(moved.usual.start),
                clock_of(moved.usual.end)
            );
            if !narrow {
                words.push(quiet(ctx.t("schedule.mark.moved")));
            }
            words.push(quiet(
                ctx.tv("schedule.moved.short", &[("usual", s(usual))]),
            ));
        }
        Some(_) => words.push(quiet(ctx.t("schedule.mark.room"))),
        None => {}
    }
    if c.extra {
        words.push(quiet(ctx.t("schedule.mark.extra")));
    }
    words
}

/// A meeting Edunex knows, from either list.
struct Meeting {
    code: String,
    number: Option<f64>,
    start: f64,
    end: f64,
    online: bool,
    link: Option<String>,
}

impl Meeting {
    fn from_outside(m: &OutsideMeeting) -> Meeting {
        Meeting {
            code: m.code.clone(),
            number: Some(m.number),
            start: m.start,
            end: m.end,
            online: m.online,
            link: m.link.clone(),
        }
    }
    fn from_edunex(m: &EdunexMeeting) -> Meeting {
        Meeting {
            code: m.code.clone(),
            number: m.number,
            start: m.start,
            end: m.end,
            online: m.online,
            link: m.link.clone(),
        }
    }
}

fn meeting_block(
    ctx: &Ctx,
    m: &Meeting,
    from: f64,
    to: f64,
    lines: usize,
    p: &Laid,
    not_in_six: bool,
) -> Block {
    let time = ctx.range(m.start, m.end);
    let what = match m.number {
        Some(nth) => ctx.tv("schedule.meeting", &[("n", n(nth))]),
        None => ctx.world.name(&m.code, None),
    };
    let online = if m.online {
        ctx.t("schedule.online")
    } else {
        String::new()
    };
    let source = ctx.t(if not_in_six {
        "schedule.notInSix"
    } else {
        "schedule.fromEdunex"
    });
    let mut b = empty_block(BlockKind::Meeting, from, to, lines, p);
    b.said = facts_label(&[&m.code, &what, &time, &online, &source]);
    b.past = m.end <= ctx.now;
    b.color = ctx.world.color(&m.code);
    b.stripe_dashed = true;
    b.short = format!("{} {}", ctx.time(m.start), m.code);
    b.start = ctx.time(m.start);
    b.end = ctx.time(m.end);
    b.code = m.code.clone();
    b.name = what;
    let joinable = m.link.is_some() && lines >= 2;
    let where_word = m.online && !joinable;
    b.online_icon = where_word;
    if lines >= 3 && where_word {
        b.online_word = ctx.t("schedule.online");
    }
    if not_in_six && lines >= if where_word { 4 } else { 3 } {
        b.not_in_six = ctx.t("schedule.notInSix");
    }
    if joinable {
        b.join = Some(Action {
            label: ctx.t("schedule.join"),
            primary: true,
            icon: Some(Glyph::Video),
            onward: false,
            target: Target::External(m.link.clone().unwrap_or_default()),
        });
    }
    b.details = meeting_details(ctx, m, not_in_six);
    b
}

// ---------------------------------------------------------------- the lane

fn handed_in(ctx: &Ctx, w: &TaskWindow) -> bool {
    w.presence.recorded.as_ref().is_some_and(|r| r.present)
        || w.task
            .as_ref()
            .is_some_and(|t| task_status(t, ctx.now) == TaskStatus::Submitted)
}

/// "Kumpulkan Tugas 02 Bab II sebelum 23:59 untuk hadir".
fn hand_in_label(ctx: &Ctx, w: &TaskWindow) -> String {
    let time = ctx.time(w.presence.closes_at);
    match &w.task {
        Some(task) => ctx.tv(
            "schedule.handIn",
            &[("task", s(&task.title)), ("time", s(time))],
        ),
        None => ctx.tv("schedule.handIn.unknown", &[("time", s(time))]),
    }
}

fn window_chip(ctx: &Ctx, w: &TaskWindow) -> Chip {
    let done = handed_in(ctx, w);
    let text = if done {
        let task = w.task.as_ref().map_or(w.code.clone(), |t| t.title.clone());
        ctx.tv("schedule.window.done", &[("task", s(task))])
    } else {
        hand_in_label(ctx, w)
    };
    Chip {
        kind: if done { 1 } else { 0 },
        time: String::new(),
        code: w.code.clone(),
        color: ctx.world.color(&w.code),
        said: facts_label(&[&w.code, &text]),
        text,
        details: window_details(ctx, w),
    }
}

fn due_chip(ctx: &Ctx, task: &Task) -> Chip {
    let time = ctx.time(task.due_at.unwrap_or(0.0));
    Chip {
        kind: 2,
        said: facts_label(&[
            &task.course_code,
            &ctx.tv(
                "schedule.due",
                &[("time", s(&time)), ("title", s(&task.title))],
            ),
        ]),
        time,
        code: task.course_code.clone(),
        color: ctx.world.color(&task.course_code),
        text: task.title.clone(),
        details: due_details(ctx, task),
    }
}

fn unread_chip(ctx: &Ctx, day: &ScheduleDay) -> Chip {
    let text = ctx.tv(
        "schedule.unread.chip",
        &[("count", n(day.unread.len() as f64))],
    );
    Chip {
        kind: 3,
        time: String::new(),
        code: String::new(),
        color: None,
        said: text.clone(),
        text,
        details: unread_details(ctx, &day.day, &day.unread),
    }
}

// ---------------------------------------------------------------- details

fn fact(icon: Glyph, text: String) -> Fact {
    Fact {
        icon,
        text,
        tone: Tone::Plain,
        strong: false,
        big: false,
        why: None,
        sub: None,
    }
}

/// What's left of the course's absences ("Sisa jatah absen 2×"), where attendance counts behind it; where alone
/// when there's no count to say (`AttendanceFact`).
fn attendance_fact(ctx: &Ctx, code: &str) -> Option<Fact> {
    use crate::screens::presence::labels::{self, budget_label, state_tone};
    let health = ctx.input.health.get(code)?;
    if health.counted_in == CountedIn::Unknown {
        return None;
    }
    let place = ctx.t(&format!("schedule.countedIn.{}", health.counted_in.key()));
    if health.state == AttendanceState::Unknown {
        return Some(fact(Glyph::Hand, place));
    }
    Some(Fact {
        tone: match state_tone(health.state) {
            labels::Tone::Danger => Tone::Danger,
            labels::Tone::Warning => Tone::Warning,
            labels::Tone::Success => Tone::Success,
            labels::Tone::Faint => Tone::Faint,
            labels::Tone::Muted => Tone::Muted,
            labels::Tone::Plain => Tone::Plain,
        },
        strong: true,
        why: Some(format!("{place}.")),
        ..fact(Glyph::Hand, budget_label(ctx.w, health))
    })
}

fn open_course(ctx: &Ctx, code: &str, primary: bool) -> Action {
    Action {
        label: ctx.t("schedule.openCourse"),
        primary,
        icon: None,
        onward: true,
        target: Target::Route("course".into(), code.into(), String::new()),
    }
}

fn open_task(ctx: &Ctx, task: &Task, primary: bool) -> Action {
    Action {
        label: ctx.t("schedule.openTask"),
        primary,
        icon: None,
        onward: true,
        target: Target::Route(
            "task".into(),
            edunex_core::json::number_to_string(task.id),
            String::new(),
        ),
    }
}

/// The Edunex Presence window of the course open now that hasn't recorded the Student, on the day of `start`.
fn open_window<'a>(ctx: &'a Ctx, code: &str, start: f64) -> Option<&'a PresenceSession> {
    ctx.input.presence.get(code)?.iter().find(|p| {
        wib_day(p.opens_at) == wib_day(start)
            && p.opens_at <= ctx.now
            && ctx.now < p.closes_at
            && !p.recorded.as_ref().is_some_and(|r| r.present)
    })
}

/// Where a Presence window is recorded in Edunex (`presenceAction(...).url`).
fn presence_url(p: &PresenceSession, tasks: &[Task]) -> String {
    if let Some(url) = &p.url {
        return url.clone();
    }
    let course = edunex_core::json::number_to_string;
    let first = p.counts_by.first();
    if let Some(link) = first.filter(|l| l.kind == "module") {
        return format!(
            "{EDUNEX_WEB}/courses/{}/preview/{}",
            course(p.course_id),
            link.id
        );
    }
    match edunex_core::timetable::window_task(p, tasks) {
        Some(t) => match t.module_id {
            Some(module) => format!(
                "{EDUNEX_WEB}/courses/{}/preview/{}",
                course(t.course_id),
                course(module)
            ),
            None => format!("{EDUNEX_WEB}/courses/{}", course(t.course_id)),
        },
        None => format!("{EDUNEX_WEB}/courses/{}", course(p.course_id)),
    }
}

fn open_presence(ctx: &Ctx, code: &str, start: f64) -> Option<(String, String, Action)> {
    let window = open_window(ctx, code, start)?;
    Some((
        ctx.tv(
            "schedule.presenceOpen",
            &[("time", s(ctx.time(window.closes_at)))],
        ),
        ctx.tv(
            "schedule.presenceOpen.closes",
            &[("time", s(ctx.w.f.countdown(window.closes_at)))],
        ),
        Action {
            label: ctx.t("schedule.record"),
            primary: true,
            icon: Some(Glyph::ArrowUpRight),
            onward: false,
            target: Target::External(presence_url(window, &ctx.input.tasks)),
        },
    ))
}

/// A class or an exam session on SIX's timetable (ClassDetails).
fn class_details(ctx: &Ctx, c: &ScheduledClass) -> Details {
    let session = &c.session;
    let code = &session.course_code;
    let live = session.start <= ctx.now && ctx.now < session.end;
    let mut facts = Vec::new();
    let mut when = fact(
        Glyph::Clock,
        facts_label(&[
            &ctx.w.f.date_long(session.start),
            &ctx.range(session.start, session.end),
        ]),
    );
    if c.exam {
        when.text = facts_label(&[
            &when.text,
            &ctx.tv(
                "exam.length",
                &[(
                    "minutes",
                    n(((session.end - session.start) / MINUTE).round()),
                )],
            ),
        ]);
    }
    if live {
        when.sub = Some(ctx.t("schedule.live"));
    }
    facts.push(when);
    facts.push(match &session.room {
        Some(room) => Fact {
            big: c.exam,
            strong: c.exam,
            ..fact(Glyph::MapPin, room.clone())
        },
        None => Fact {
            tone: Tone::Muted,
            ..fact(Glyph::MapPin, ctx.t("schedule.room.none"))
        },
    });
    if let Some(lecturer) = ctx.input.lecturer(code) {
        facts.push(fact(Glyph::User, lecturer));
    }
    if let Some(period) = &c.uncertain {
        facts.push(Fact {
            tone: Tone::Warning,
            strong: true,
            why: Some(ctx.t("schedule.uncertain.check")),
            ..fact(
                Glyph::Info,
                ctx.tv(
                    "schedule.uncertain.during",
                    &[("period", s(period_name(ctx.w, period)))],
                ),
            )
        });
    }
    if let Some(moved) = &c.moved {
        let usual = format!(
            "{}–{}",
            clock_of(moved.usual.start),
            clock_of(moved.usual.end)
        );
        if moved.kinds.contains(&MoveKind::Time) {
            facts.push(Fact {
                tone: Tone::Warning,
                ..fact(
                    Glyph::History,
                    ctx.tv("schedule.moved.time", &[("usual", s(&usual))]),
                )
            });
        }
        if moved.kinds.contains(&MoveKind::Day) {
            // Noon WIB of that weekday this week.
            let monday = week_start(&wib_day(ctx.now));
            let day = ctx
                .w
                .f
                .weekday(day_noon(&shift_day(&monday, moved.usual.weekday)));
            facts.push(Fact {
                tone: Tone::Warning,
                ..fact(
                    Glyph::History,
                    ctx.tv(
                        "schedule.moved.day",
                        &[("day", s(day)), ("usual", s(&usual))],
                    ),
                )
            });
        }
        if let Some(room) = moved
            .usual
            .room
            .as_ref()
            .filter(|_| moved.kinds.contains(&MoveKind::Room))
        {
            facts.push(Fact {
                tone: Tone::Warning,
                ..fact(
                    Glyph::MapPin,
                    ctx.tv("schedule.moved.room", &[("room", s(room))]),
                )
            });
        }
    }
    if c.extra {
        facts.push(Fact {
            tone: Tone::Warning,
            ..fact(Glyph::Plus, ctx.t("schedule.extra"))
        });
    }
    for o in &c.overlaps {
        facts.push(Fact {
            tone: Tone::Warning,
            strong: true,
            ..fact(
                Glyph::Overlap,
                ctx.tv(
                    "schedule.overlapWith",
                    &[
                        ("code", s(&o.code)),
                        ("from", s(ctx.time(o.from))),
                        ("to", s(ctx.time(o.to))),
                    ],
                ),
            )
        });
    }
    if !c.exam
        && let Some(f) = attendance_fact(ctx, code)
    {
        facts.push(f);
    }
    let presence = if c.exam {
        None
    } else {
        open_presence(ctx, code, session.start)
    };
    let mut actions = Vec::new();
    if c.exam
        && let Some(id) = ctx.input.exam_ids.get(&session.id)
    {
        actions.push(Action {
            label: ctx.t("schedule.openExam"),
            primary: true,
            icon: None,
            onward: true,
            target: Target::Route("exam".into(), id.clone(), String::new()),
        });
    }
    actions.push(open_course(ctx, code, !c.exam && presence.is_none()));
    let title = ctx.world.name(code, Some(&session.course_name));
    // "Kuliah" is every class: only another kind (an exam, a tutorial) says something.
    let kind = if session.activity.trim().eq_ignore_ascii_case("kuliah") {
        String::new()
    } else {
        session.activity.clone()
    };
    Details {
        code: code.clone(),
        color: ctx.world.color(code),
        said: facts_label(&[code, &kind, &title]),
        kind,
        title,
        facts,
        presence,
        actions,
        ..Default::default()
    }
}

/// A meeting Edunex knows (MeetingDetails).
fn meeting_details(ctx: &Ctx, m: &Meeting, not_in_six: bool) -> Details {
    let kind = match m.number {
        Some(nth) => ctx.tv("schedule.meeting", &[("n", n(nth))]),
        None => ctx.t("schedule.meetingEdunex"),
    };
    let mut facts = vec![fact(
        Glyph::Clock,
        facts_label(&[&ctx.w.f.date_long(m.start), &ctx.range(m.start, m.end)]),
    )];
    facts.push(if m.online {
        fact(Glyph::Video, ctx.t("schedule.online"))
    } else {
        Fact {
            tone: Tone::Muted,
            ..fact(
                Glyph::MapPin,
                ctx.t(if not_in_six {
                    "schedule.room.none"
                } else {
                    "schedule.room.fromSix"
                }),
            )
        }
    });
    if let Some(lecturer) = ctx.input.lecturer(&m.code) {
        facts.push(fact(Glyph::User, lecturer));
    }
    if not_in_six {
        facts.push(Fact {
            tone: Tone::Warning,
            why: Some(ctx.t("schedule.notInSix.long")),
            ..fact(Glyph::Info, ctx.t("schedule.notInSix"))
        });
    }
    if let Some(f) = attendance_fact(ctx, &m.code) {
        facts.push(f);
    }
    let mut actions = Vec::new();
    if let Some(link) = &m.link {
        actions.push(Action {
            label: ctx.t("schedule.join"),
            primary: true,
            icon: Some(Glyph::Video),
            onward: false,
            target: Target::External(link.clone()),
        });
    }
    actions.push(open_course(ctx, &m.code, m.link.is_none()));
    let title = ctx.world.name(&m.code, None);
    Details {
        code: m.code.clone(),
        color: ctx.world.color(&m.code),
        said: facts_label(&[&m.code, &kind, &title]),
        kind,
        title,
        facts,
        presence: open_presence(ctx, &m.code, m.start),
        actions,
        ..Default::default()
    }
}

/// Presence by handing in a Task (WindowDetails).
fn window_details(ctx: &Ctx, w: &TaskWindow) -> Details {
    let status = w.task.as_ref().map(|t| task_status(t, ctx.now));
    let recorded = w.presence.recorded.as_ref().is_some_and(|r| r.present);
    let mut facts = vec![Fact {
        why: Some(ctx.t("schedule.window.only")),
        ..fact(
            Glyph::Clock,
            facts_label(&[
                &ctx.w.f.date_long(w.presence.opens_at),
                &ctx.range(w.presence.opens_at, w.presence.closes_at),
            ]),
        )
    }];
    if let Some(six) = &w.six {
        facts.push(Fact {
            tone: Tone::Muted,
            ..fact(
                Glyph::Calendar,
                ctx.tv(
                    "schedule.window.six",
                    &[("time", s(ctx.range(six.start, six.end)))],
                ),
            )
        });
    }
    if recorded {
        facts.push(Fact {
            tone: Tone::Success,
            ..fact(Glyph::CheckCircle, ctx.t("schedule.window.recorded"))
        });
    }
    if let Some(status) = status.filter(|_| !recorded) {
        facts.push(fact(
            Glyph::Upload,
            ctx.t(&format!("taskStatus.{}", status_key(status))),
        ));
    }
    let mut actions = Vec::new();
    if let Some(task) = &w.task {
        actions.push(open_task(ctx, task, status.is_some_and(is_open_status)));
    }
    actions.push(open_course(ctx, &w.code, w.task.is_none()));
    let title = hand_in_label(ctx, w);
    let kind = ctx.t("schedule.window.kind");
    Details {
        code: w.code.clone(),
        color: ctx.world.color(&w.code),
        said: facts_label(&[&w.code, &kind, &title]),
        kind,
        title,
        facts,
        actions,
        ..Default::default()
    }
}

fn status_key(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::NotStarted => "not_started",
        TaskStatus::Draft => "draft",
        TaskStatus::Submitted => "submitted",
        TaskStatus::Overdue => "overdue",
        TaskStatus::Closed => "closed",
        TaskStatus::InReview => "in_review",
        TaskStatus::Returned => "returned",
    }
}

/// A Task's deadline (DueDetails).
fn due_details(ctx: &Ctx, task: &Task) -> Details {
    let due = task.due_at.unwrap_or(0.0);
    let status = task_status(task, ctx.now);
    let mut facts = vec![
        fact(
            Glyph::Clock,
            facts_label(&[&ctx.w.f.due_label(due), &ctx.w.f.from_now(due)]),
        ),
        fact(Glyph::BookOpen, ctx.world.name(&task.course_code, None)),
    ];
    if status != TaskStatus::NotStarted {
        facts.push(fact(
            Glyph::Upload,
            ctx.t(&format!("taskStatus.{}", status_key(status))),
        ));
    }
    let kind = ctx.t("schedule.due.kind");
    Details {
        code: task.course_code.clone(),
        color: ctx.world.color(&task.course_code),
        said: facts_label(&[&task.course_code, &kind, &task.title]),
        kind,
        title: task.title.clone(),
        facts,
        actions: vec![open_task(ctx, task, true)],
        ..Default::default()
    }
}

/// A day's meetings SIX shows that the app couldn't read (UnreadDetails).
fn unread_details(ctx: &Ctx, day: &str, unread: &[UnreadSession]) -> Details {
    let count = [("count", n(unread.len() as f64))];
    let title = ctx.tv("schedule.unread.title", &count);
    Details {
        said: title.clone(),
        title,
        lead: ctx.tv("schedule.unread.hint", &count),
        rows: unread
            .iter()
            .map(|one| DetailRow {
                time: String::new(),
                icon: None,
                icon_tone: Tone::Muted,
                color: None,
                code: String::new(),
                title: one.row.clone(),
                strong: false,
                tone: Tone::Muted,
                sub: String::new(),
                clash: String::new(),
            })
            .collect(),
        actions: vec![open_six_timetable(ctx, day, true)],
        ..Default::default()
    }
}

// ---------------------------------------------------------------- the month

/// Exception lines a day cell shows before "+N".
const LINES: usize = 3;

fn month_view(ctx: &Ctx, month: &MonthGrid) -> Month {
    let days: Vec<String> = month.weeks.iter().flatten().cloned().collect();
    let plan = schedule_days(&days, &ctx.input.schedule);
    let today = wib_day(ctx.now);
    let periods: Vec<&CalendarEvent> = ctx
        .input
        .schedule
        .events
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                CalendarKind::Uts
                    | CalendarKind::Uas
                    | CalendarKind::Holiday
                    | CalendarKind::Drs
                    | CalendarKind::Urs
            )
        })
        .collect();
    let this_week: Vec<String> = month
        .weeks
        .iter()
        .find(|w| w.contains(&today))
        .cloned()
        .unwrap_or_default();
    let mut clash_days: HashMap<String, usize> = HashMap::new();
    for day in plan.iter().filter(|d| d.day.starts_with(&month.month)) {
        for c in clashes_of(ctx, day) {
            *clash_days.entry(c.pair).or_default() += 1;
        }
    }
    let cells = plan
        .iter()
        .enumerate()
        .map(|(i, day)| {
            let in_month = day.day.starts_with(&month.month);
            let period = periods
                .iter()
                .find(|e| *e.first_day <= *day.day && *day.day <= *e.last_day)
                .copied();
            let named = period.filter(|p| p.first_day == day.day || i % 7 == 0);
            let lines = if in_month {
                month_lines(ctx, day)
            } else {
                Vec::new()
            };
            let routine = if in_month {
                routine_count(ctx, day)
            } else {
                None
            };
            let clashes = if in_month {
                clashes_of(ctx, day)
            } else {
                Vec::new()
            };
            let loud = clashes.iter().any(|c| {
                this_week.contains(&day.day) || clash_days.get(&c.pair).copied().unwrap_or(0) < 2
            });
            let noon = day_noon(&day.day);
            let mut summary: Vec<String> = lines.iter().map(|l| l.full.clone()).collect();
            summary.extend(clashes.iter().map(|c| c.full.clone()));
            summary.extend(routine.clone());
            summary.extend(period.map(|p| period_name(ctx.w, p)));
            let date = ctx.w.f.date_long(noon);
            let said = if summary.is_empty() {
                date.clone()
            } else {
                format!("{date}: {}", summary.join(", "))
            };
            MonthCell {
                day: day.day.clone(),
                number: day.day[8..10].trim_start_matches('0').to_string(),
                in_month,
                today: day.day == today,
                period: period.is_some(),
                named: named.map(|p| period_name(ctx.w, p)).unwrap_or_default(),
                more: if lines.len() > LINES {
                    ctx.tv(
                        "schedule.more",
                        &[("count", n((lines.len() - LINES) as f64))],
                    )
                } else {
                    String::new()
                },
                lines: lines.into_iter().take(LINES).collect(),
                clash_quiet: !clashes.is_empty() && !loud,
                clash_loud: if loud {
                    if clashes.len() == 1 {
                        ctx.tv("schedule.month.clashAt", &[("time", s(&clashes[0].from))])
                    } else {
                        ctx.tv(
                            "schedule.month.clashes",
                            &[("count", n(clashes.len() as f64))],
                        )
                    }
                } else {
                    String::new()
                },
                routine: routine.unwrap_or_default(),
                said,
                details: day_details(ctx, day, period),
            }
        })
        .collect();
    let weekdays = days[..7]
        .iter()
        .map(|d| ctx.w.f.weekday_short(day_noon(d)))
        .collect();
    Month { weekdays, cells }
}

/// What's unusual that day, one line each, worst first (monthLines).
fn month_lines(ctx: &Ctx, day: &ScheduleDay) -> Vec<MonthLine> {
    let line =
        |icon: Option<Glyph>, text: String, full: String, tone: Tone, strong: bool| MonthLine {
            icon,
            tag: String::new(),
            text,
            full,
            tone,
            strong,
        };
    let mut lines = Vec::new();
    if !day.unread.is_empty() {
        lines.push(line(
            Some(Glyph::Info),
            ctx.t("schedule.unread.short"),
            ctx.tv(
                "schedule.unread.chip",
                &[("count", n(day.unread.len() as f64))],
            ),
            Tone::Plain,
            false,
        ));
    }
    for event in day.events.iter().filter(|e| {
        matches!(
            e.kind,
            CalendarKind::LectureStart | CalendarKind::LectureEnd
        )
    }) {
        lines.push(line(
            Some(Glyph::Flag),
            period_name(ctx.w, event),
            event.title.clone(),
            Tone::Itb,
            true,
        ));
    }
    for c in day.classes.iter().filter(|c| c.exam) {
        let session = &c.session;
        let full = facts_label(&[
            &ctx.tv(
                "schedule.month.exam",
                &[
                    ("activity", s(&session.activity)),
                    ("code", s(&session.course_code)),
                    ("time", s(ctx.time(session.start))),
                ],
            ),
            session.room.as_deref().unwrap_or(""),
        ]);
        lines.push(MonthLine {
            icon: None,
            tag: session.activity.clone(),
            text: session.course_code.clone(),
            full,
            tone: Tone::Plain,
            strong: true,
        });
    }
    for w in &day.windows {
        let done = handed_in(ctx, w);
        let task = w.task.as_ref().map_or(w.code.clone(), |t| t.title.clone());
        let full = facts_label(&[
            &w.code,
            &if done {
                ctx.tv("schedule.window.done", &[("task", s(&task))])
            } else {
                ctx.tv(
                    "schedule.handIn",
                    &[
                        ("task", s(&task)),
                        ("time", s(ctx.time(w.presence.closes_at))),
                    ],
                )
            },
        ]);
        lines.push(line(
            Some(if done {
                Glyph::CheckCircle
            } else {
                Glyph::Upload
            }),
            task,
            full,
            if done { Tone::Success } else { Tone::Accent },
            !done,
        ));
    }
    for task in &day.due {
        lines.push(line(
            Some(Glyph::Clock),
            task.title.clone(),
            ctx.tv(
                "schedule.month.due",
                &[
                    ("code", s(&task.course_code)),
                    ("title", s(&task.title)),
                    ("time", s(ctx.time(task.due_at.unwrap_or(0.0)))),
                ],
            ),
            Tone::Plain,
            false,
        ));
    }
    for c in &day.classes {
        let vars = [
            ("code", s(&c.session.course_code)),
            ("time", s(ctx.time(c.session.start))),
        ];
        if c.moved.is_some() {
            lines.push(line(
                Some(Glyph::History),
                c.session.course_code.clone(),
                ctx.tv("schedule.month.moved", &vars),
                Tone::Muted,
                false,
            ));
        }
        if c.extra {
            lines.push(line(
                Some(Glyph::Plus),
                c.session.course_code.clone(),
                ctx.tv("schedule.month.extra", &vars),
                Tone::Muted,
                false,
            ));
        }
    }
    for m in &day.outside {
        lines.push(line(
            Some(if m.online { Glyph::Video } else { Glyph::Ring }),
            format!("{} {}", m.code, ctx.time(m.start)),
            ctx.tv(
                "schedule.month.outside",
                &[("code", s(&m.code)), ("time", s(ctx.time(m.start)))],
            ),
            Tone::Muted,
            false,
        ));
    }
    lines
}

struct Clash {
    pair: String,
    full: String,
    from: String,
}

/// Classes that share time, once per pair: "Bentrok KU5014 · PL3032 · 16:00–16:30", and when it starts.
fn clashes_of(ctx: &Ctx, day: &ScheduleDay) -> Vec<Clash> {
    let mut seen: Vec<Clash> = Vec::new();
    for c in &day.classes {
        for o in &c.overlaps {
            let mut codes = [c.session.course_code.as_str(), o.code.as_str()];
            codes.sort_by(|a, b| edunex_core::json::js_cmp(a, b));
            let pair = facts_label(&codes);
            if !seen.iter().any(|s| s.pair == pair) {
                seen.push(Clash {
                    full: ctx.tv(
                        "schedule.month.overlap",
                        &[
                            ("pair", s(&pair)),
                            ("from", s(ctx.time(o.from))),
                            ("to", s(ctx.time(o.to))),
                        ],
                    ),
                    from: ctx.time(o.from),
                    pair,
                });
            }
        }
    }
    seen
}

/// The routine, quietly: "4 kuliah"; inside an exam week or a holiday, "3 kuliah belum pasti"; without SIX,
/// Edunex's meetings.
fn routine_count(ctx: &Ctx, day: &ScheduleDay) -> Option<String> {
    let lectures: Vec<&ScheduledClass> = day.classes.iter().filter(|c| !c.exam).collect();
    if !lectures.is_empty() {
        let key = if lectures.iter().any(|c| c.uncertain.is_some()) {
            "schedule.month.uncertain"
        } else {
            "schedule.month.classes"
        };
        return Some(ctx.tv(key, &[("count", n(lectures.len() as f64))]));
    }
    (!day.edunex.is_empty()).then(|| {
        ctx.tv(
            "schedule.month.meetings",
            &[("count", n(day.edunex.len() as f64))],
        )
    })
}

/// A day's details: everything on it in time order, and the way to its week (DayDetails).
fn day_details(ctx: &Ctx, day: &ScheduleDay, period: Option<&CalendarEvent>) -> Details {
    let mut rows: Vec<(f64, DetailRow)> = Vec::new();
    for c in &day.classes {
        let code = &c.session.course_code;
        let name = ctx.world.name(code, Some(&c.session.course_name));
        let note = if !c.overlaps.is_empty() {
            String::new()
        } else if c.moved.is_some() {
            ctx.t("schedule.mark.moved")
        } else if c.extra {
            ctx.t("schedule.mark.extra")
        } else {
            String::new()
        };
        rows.push((
            c.session.start,
            DetailRow {
                time: ctx.range(c.session.start, c.session.end),
                icon: None,
                icon_tone: Tone::Muted,
                color: ctx.world.color(code),
                code: code.clone(),
                title: if c.exam {
                    format!("{} {name}", c.session.activity)
                } else {
                    name
                },
                strong: c.exam,
                tone: Tone::Plain,
                sub: facts_label(&[c.session.room.as_deref().unwrap_or(""), &note]),
                clash: c
                    .overlaps
                    .first()
                    .map(|o| ctx.tv("schedule.mark.overlap", &[("code", s(&o.code))]))
                    .unwrap_or_default(),
            },
        ));
    }
    let meetings = day
        .outside
        .iter()
        .map(Meeting::from_outside)
        .chain(day.edunex.iter().map(Meeting::from_edunex));
    for m in meetings {
        rows.push((
            m.start,
            DetailRow {
                time: ctx.range(m.start, m.end),
                icon: None,
                icon_tone: Tone::Muted,
                color: ctx.world.color(&m.code),
                code: m.code.clone(),
                title: match m.number {
                    Some(nth) => ctx.tv("schedule.meeting", &[("n", n(nth))]),
                    None => ctx.t("schedule.meetingEdunex"),
                },
                strong: false,
                tone: Tone::Plain,
                sub: if m.online {
                    ctx.t("schedule.online")
                } else {
                    String::new()
                },
                clash: String::new(),
            },
        ));
    }
    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<DetailRow> = day
        .unread
        .iter()
        .map(|one| DetailRow {
            time: "-".into(),
            icon: None,
            icon_tone: Tone::Faint,
            color: None,
            code: String::new(),
            title: ctx.tv("schedule.unread.title", &[("count", n(1.0))]),
            strong: true,
            tone: Tone::Plain,
            sub: one.row.clone(),
            clash: String::new(),
        })
        .collect();
    out.extend(rows.into_iter().map(|r| r.1));
    for w in &day.windows {
        out.push(DetailRow {
            time: ctx.time(w.presence.closes_at),
            icon: Some(Glyph::Upload),
            icon_tone: Tone::Accent,
            color: None,
            code: String::new(),
            title: hand_in_label(ctx, w),
            strong: false,
            tone: Tone::Accent,
            sub: String::new(),
            clash: String::new(),
        });
    }
    for task in &day.due {
        out.push(DetailRow {
            time: ctx.time(task.due_at.unwrap_or(0.0)),
            icon: Some(Glyph::Clock),
            icon_tone: Tone::Muted,
            color: None,
            code: String::new(),
            title: ctx.tv(
                "schedule.due.short",
                &[("code", s(&task.course_code)), ("title", s(&task.title))],
            ),
            strong: false,
            tone: Tone::Plain,
            sub: String::new(),
            clash: String::new(),
        });
    }
    let mut actions = Vec::new();
    if !day.unread.is_empty() {
        actions.push(open_six_timetable(ctx, &day.day, false));
    }
    actions.push(Action {
        label: ctx.t("schedule.month.showWeek"),
        primary: true,
        icon: None,
        onward: true,
        target: Target::Week(day.day.clone()),
    });
    let title = ctx.w.f.date_long(day_noon(&day.day));
    Details {
        said: title.clone(),
        title,
        period: period.map(|p| period_name(ctx.w, p)).unwrap_or_default(),
        lead: if is_empty_day(day) {
            ctx.t("schedule.month.nothing")
        } else {
            String::new()
        },
        rows: out,
        actions,
        ..Default::default()
    }
}

/// Every fact line the screen joins with " · " (block names, details' facts, month lines): for the ledger's
/// property that none starts, ends or doubles the separator.
#[cfg(test)]
pub fn fact_lines(j: &Jadwal) -> Vec<String> {
    let mut out = Vec::new();
    let details = |d: &Details, out: &mut Vec<String>| {
        out.push(d.said.clone());
        out.extend(d.facts.iter().map(|f| f.text.clone()));
        out.extend(d.rows.iter().map(|r| r.sub.clone()));
    };
    if let Some(week) = &j.week {
        for band in &week.bands {
            out.push(band.said.clone());
        }
        for day in &week.days {
            for b in &day.blocks {
                out.push(b.said.clone());
                out.push(b.name.clone());
                details(&b.details, &mut out);
            }
            for c in day.lane.iter().chain(day.unread.iter()) {
                out.push(c.said.clone());
                details(&c.details, &mut out);
            }
        }
    }
    if let Some(month) = &j.month {
        for cell in &month.cells {
            out.extend(cell.lines.iter().map(|l| l.full.clone()));
            details(&cell.details, &mut out);
        }
    }
    out
}
