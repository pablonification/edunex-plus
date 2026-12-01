//! Presensi's view model, toolkit-free (`src/app/screens/presence.tsx` with `src/app/attendance.ts`): every
//! word, row and state the screen draws, worked out from the datasets by `crates/core`.

use super::labels::{Bar, BarTone, Tone, action_label, budget_words};
use crate::screens::schedule::world::{Connection, Words, World, facts_label, n, s};
use crate::vm::{self, Lang};
use edunex_core::attendance::{ClassResults, CountLog, is_exam_activity, result_needs_student};
use edunex_core::attendance_health::{
    AttendanceHealth, AttendanceInput, AttendanceState, ClashPick, ClashWhy, CountedIn, Day,
    DayAnswer, GROUP_ORDER, LecturePeriod, PresenceAction, PresenceActivity, PresenceGroup,
    attendance_health, clash_pick, clashes, day_answer, day_noon, first_unread_day, lecture_period,
    on_usual_slot, open_windows, percent, presence_action, presence_group, sort_group, target_for,
};
use edunex_core::check_in::checking_in;
use edunex_core::links::{SixAddress, six_timetable_url};
use edunex_core::models::{
    AcademicCalendar, CalendarEvent, CalendarKind, ClassSession, PresenceSession, SixCheckIn,
    SixCheckInState, SixClassResultResult, SixCourse, SixStudent, Task, UnreadSession,
};
use edunex_core::wib::wib_day;
use std::collections::BTreeMap;

const HOUR: f64 = 3_600_000.0;
const DAY: f64 = 24.0 * HOUR;
/// A class whose Tandai Hadir went this long ago still gets "did it go through?" on its row.
const GONE_FOR: f64 = HOUR;

/// One term course's attendance (`CourseAttendance`).
#[derive(Clone, Debug)]
pub struct CourseAttendance {
    pub code: String,
    pub name: String,
    pub color: Option<vm::ColorId>,
    pub health: AttendanceHealth,
    pub next_window: Option<(PresenceSession, PresenceAction)>,
    pub clash: Option<Clash>,
}

#[derive(Clone, Debug)]
pub struct Clash {
    pub other: String,
    pub from: f64,
    pub to: f64,
    pub pick: ClashPick,
    pub session: ClassSession,
    pub with: ClassSession,
}

#[derive(Clone, Debug)]
pub struct OpenWindow {
    pub code: String,
    pub session: PresenceSession,
    pub action: PresenceAction,
    pub health: Option<AttendanceHealth>,
}

/// Every term course's attendance (`useAttendance`).
pub struct Attendance {
    pub courses: Vec<CourseAttendance>,
    pub open: Vec<OpenWindow>,
    pub last_day: Option<String>,
    pub period: Option<LecturePeriod>,
    pub six_connected: bool,
    pub schedule: Vec<ClassSession>,
    pub count_log: CountLog,
    pub results: ClassResults,
}

/// The datasets Presensi reads.
pub struct Inputs {
    pub now: f64,
    pub student: Option<SixStudent>,
    pub check_ins: BTreeMap<String, SixCheckIn>,
    pub unread: Vec<UnreadSession>,
    pub events: Vec<CalendarEvent>,
    pub own_targets: BTreeMap<String, i64>,
}

/// `useAttendance`: None until the term's courses are known.
pub fn attendance(world: &World) -> Option<Attendance> {
    if world.courses.is_empty()
        && world.raw("edunex.courses").is_null()
        && world.raw("six.courses").is_null()
    {
        return None;
    }
    let now = (world.now / 60_000.0).floor() * 60_000.0;
    let presence: BTreeMap<String, Vec<PresenceSession>> =
        world.dataset("edunex.presence").unwrap_or_default();
    let tasks: Vec<Task> = world.dataset("edunex.tasks").unwrap_or_default();
    let calendar: Option<AcademicCalendar> = world.dataset("itb.calendar");
    let six_courses: Option<Vec<SixCourse>> = world.dataset("six.courses");
    let schedule: Vec<ClassSession> = world.dataset("six.schedule").unwrap_or_default();
    let student: Option<SixStudent> = world.dataset("six.student");
    let count_log: CountLog = world.dataset("six.countLog").unwrap_or_default();
    let saved: ClassResults = world.dataset("six.classResults").unwrap_or_default();
    let read_at = world.fetched_at("six.courses").unwrap_or(0.0);
    let settings = world.settings();
    let target = settings
        .as_ref()
        .map_or(80.0, |s| s.attendance_target as f64);
    let own = settings
        .as_ref()
        .map(|s| s.attendance_targets.clone())
        .unwrap_or_default();
    let six_connected = world.source("six") != Connection::SignedOut || six_courses.is_some();
    let period = lecture_period(
        calendar.as_ref(),
        student.as_ref().map(|s| s.term.as_str()),
        now,
    );
    let results =
        edunex_core::attendance::class_results(&saved, &count_log, &schedule, now, read_at);
    let mut base: Vec<CourseAttendance> = world
        .courses
        .iter()
        .map(|course| {
            let six = six_courses
                .as_ref()
                .and_then(|all| all.iter().find(|c| c.code == course.code))
                .and_then(|c| c.attendance.clone());
            let mine = presence.get(&course.code).cloned().unwrap_or_default();
            let health = attendance_health(AttendanceInput {
                code: &course.code,
                six: six.as_ref(),
                six_connected,
                presence: &mine,
                schedule: &schedule,
                period: period.as_ref(),
                target: target_for(target, &own, &course.code),
                now,
            });
            let mut coming: Vec<&PresenceSession> = mine
                .iter()
                .filter(|p| p.opens_at > now && !p.recorded.as_ref().is_some_and(|r| r.present))
                .collect();
            coming.sort_by(|a, b| a.opens_at.total_cmp(&b.opens_at));
            CourseAttendance {
                code: course.code.clone(),
                name: course.name.clone(),
                color: Some(course.color),
                next_window: coming
                    .first()
                    .map(|p| ((*p).clone(), presence_action(p, &tasks))),
                health,
                clash: None,
            }
        })
        .collect();
    let health_of: BTreeMap<String, AttendanceHealth> = base
        .iter()
        .map(|c| (c.code.clone(), c.health.clone()))
        .collect();
    for item in base.iter_mut() {
        let next = schedule
            .iter()
            .find(|s| {
                s.course_code == item.code
                    && s.start <= now
                    && now < s.end
                    && !is_exam_activity(&s.activity)
            })
            .cloned()
            .or(item.health.left.next.clone());
        let Some(next) = next else { continue };
        let other = clashes(next.start, next.end, &item.code, &schedule)
            .into_iter()
            .find(|s| !is_exam_activity(&s.activity) && health_of.contains_key(&s.course_code))
            .cloned();
        if let Some(other) = other {
            item.clash = Some(Clash {
                other: other.course_code.clone(),
                from: next.start.max(other.start),
                to: next.end.min(other.end),
                pick: clash_pick(&item.health, &health_of[&other.course_code]),
                session: next,
                with: other,
            });
        }
    }
    let open = open_windows(&presence, now)
        .into_iter()
        .map(|(code, session)| OpenWindow {
            action: presence_action(&session, &tasks),
            health: health_of.get(&code).cloned(),
            code,
            session,
        })
        .collect();
    Some(Attendance {
        courses: base,
        open,
        last_day: period.as_ref().map(|p| p.last_day.clone()),
        period,
        six_connected,
        schedule,
        count_log,
        results,
    })
}

// ---------------------------------------------------------------- the view

/// The absence bar as drawn: `used_tone` is the used segments' color (never red: only `over` is).
#[derive(Clone, Debug, PartialEq)]
pub struct BarView {
    pub allowed: f64,
    pub used: f64,
    pub over: f64,
    pub estimate: bool,
    pub used_tone: BarTone,
    /// One over segment's width (px): as wide as the bar's own while they all fit in half its width again.
    pub over_width: f64,
}

/// A row's end: the absences, Edunex's own tally, or how it finished.
#[derive(Clone, Debug, PartialEq)]
pub enum Side {
    None,
    Budget {
        bar: Option<BarView>,
        /// The one word that answers ("sisa 1×"), empty when the group's heading says it.
        bold: String,
        bold_tone: Tone,
        /// "target 75%" when the course has its own.
        own: String,
        /// "Kehadiran 85%", empty without a count.
        share: String,
        /// The whole count, for the share's name.
        share_said: String,
        /// The bar's name.
        label: String,
    },
    Text {
        text: String,
        danger: bool,
    },
}

/// One status on a row's line: an icon by its key, a few words, its tone.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub key: &'static str,
    pub text: String,
    pub why: String,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowAction {
    /// "Buka jadwal di SIX", opening SIX's timetable.
    Six { text: String, url: String },
    /// "Ubah target", opening the Targets panel on this course.
    Target { text: String, said: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub statuses: Vec<Status>,
    /// Every status's why, for the info button.
    pub why: String,
    pub actions: Vec<RowAction>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub code: String,
    pub name: String,
    pub color: Option<vm::ColorId>,
    /// The meta line's facts, drawn with "·" between them.
    pub meta: Vec<String>,
    /// The row's whole name for a screen reader.
    pub said: String,
    pub side: Side,
    pub line: Option<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub group: PresenceGroup,
    pub title: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SignIn {
    pub title: String,
    pub why: String,
    pub button: String,
    /// A window is open above it: its button quiet.
    pub quiet: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckIn {
    pub title: String,
    pub line: String,
    pub button: String,
    pub said: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowCard {
    /// "Isi Presensi" or the action itself.
    pub title: String,
    /// "tutup 09:30".
    pub closes: String,
    /// "PL3002", or "PL3002 · belum pasti dihitung".
    pub meta: Vec<String>,
    pub why: String,
    pub button: String,
    pub primary: bool,
    /// The button opens the Task's page (else Edunex).
    pub task: Option<f64>,
    pub url: String,
    pub opens_at: f64,
    pub closes_at: f64,
    /// "55 mnt lagi".
    pub left_label: String,
    pub said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResultNotice {
    pub danger: bool,
    pub title: String,
    pub body: String,
    pub button: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClashLine {
    pub title: String,
    /// "Pilih PL3032", its why behind it; or the why alone.
    pub answer: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyExample {
    pub bar: BarView,
    pub tone: BarTone,
    pub word: String,
    pub means: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BudgetKey {
    pub title: String,
    pub lead: String,
    pub got_it: String,
    pub examples: Vec<KeyExample>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct How {
    pub title: String,
    pub items: Vec<String>,
    pub button: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TargetRow {
    pub code: String,
    pub name: String,
    pub color: Option<vm::ColorId>,
    pub value: String,
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Targets {
    /// "Target" and "80%" (or "75–80%").
    pub label: String,
    pub value: String,
    pub title: String,
    pub hint: String,
    pub default_name: String,
    pub default_hint: String,
    pub default_value: String,
    pub own_tag: String,
    pub courses: Vec<TargetRow>,
}

/// SIX's page for these datasets changed: its data stays as last read.
#[derive(Clone, Debug, PartialEq)]
pub struct SixNote {
    pub title: String,
    pub body: String,
    pub button: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresenceView {
    pub title: String,
    pub loading: bool,
    pub day_line: String,
    pub targets: Option<Targets>,
    /// The key is closed: the header's info button opens it again ("Cara baca jatah absen").
    pub key_button: Option<String>,
    pub six_note: Option<SixNote>,
    pub now_label: String,
    /// The names of the cards for what's open now: "Presensi yang dibuka sekarang", "Tandai Hadir yang dibuka sekarang".
    pub open_label: String,
    pub check_in_label: String,
    pub sign_in: Option<SignIn>,
    pub check_ins: Vec<CheckIn>,
    pub windows: Vec<WindowCard>,
    pub results: Vec<ResultNotice>,
    pub receipt: Vec<String>,
    pub clashes: Vec<ClashLine>,
    pub week_note: Option<(String, String)>,
    pub key: Option<BudgetKey>,
    pub empty: Option<(String, String)>,
    pub groups: Vec<Group>,
    pub how: Option<How>,
    /// "Penjelasan: …": an info button's name, with its why after it.
    pub why_prefix: String,
}

/// "Kam 15 Okt" / "Thu 15 Oct".
fn day_label(w: &Words, at: f64) -> String {
    format!("{} {}", w.f.weekday_short(at), w.f.day_month(at))
}

/// "80%", or "75–80%" when courses have their own.
fn target_range(courses: &[CourseAttendance]) -> String {
    let values: Vec<f64> = courses.iter().map(|c| c.health.target).collect();
    let low = values.iter().copied().fold(f64::INFINITY, f64::min);
    let high = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if low == high {
        format!("{}%", num(low))
    } else {
        format!("{}–{}%", num(low), num(high))
    }
}

fn num(v: f64) -> String {
    edunex_core::json::number_to_string(v)
}

fn address(student: &SixStudent) -> SixAddress<'_> {
    SixAddress {
        nim: &student.nim,
        student_id: &student.student_id,
        term: &student.term,
    }
}

/// The whole screen. `key_closed`: the Student pressed "Mengerti" (or the settings say it was explained).
pub fn build(world: &World, lang: Lang, key_closed: bool) -> PresenceView {
    let w = Words::new(lang, world.now);
    let title = w.t("nav.presence");
    let why_prefix = w.tv("action.why", &[("what", s(""))]);
    let Some(att) = attendance(world) else {
        return PresenceView {
            title,
            loading: true,
            day_line: String::new(),
            targets: None,
            key_button: None,
            six_note: None,
            now_label: w.t("presence.now"),
            open_label: w.t("presence.open.title"),
            check_in_label: w.t("presence.checkIn.title"),
            sign_in: None,
            check_ins: vec![],
            windows: vec![],
            results: vec![],
            receipt: vec![],
            clashes: vec![],
            week_note: None,
            key: None,
            empty: None,
            groups: vec![],
            how: None,
            why_prefix,
        };
    };
    let now = world.now;
    let settings = world.settings();
    let explained = settings.as_ref().and_then(|s| s.budget_explained) == Some(true);
    let show_key = !explained && !key_closed;
    let inputs = Inputs {
        now,
        student: world.dataset("six.student"),
        check_ins: world.dataset("six.checkIn").unwrap_or_default(),
        unread: world.dataset("six.scheduleUnread").unwrap_or_default(),
        events: world
            .dataset::<AcademicCalendar>("itb.calendar")
            .map(|c| c.events)
            .unwrap_or_default(),
        own_targets: settings
            .as_ref()
            .map(|s| s.attendance_targets.clone())
            .unwrap_or_default(),
    };
    let signed_out = !att.six_connected;
    let has = att.six_connected && !att.courses.is_empty();
    let zone = now_zone(&att, &inputs);
    let lectures_over = att.last_day.as_ref().is_some_and(|d| wib_day(now) > *d);
    let list_changed = world.changed_page(&["six.courses"]).is_some();
    let groups = groups_of(&att.courses, signed_out);
    let ctx = RowContext {
        att: &att,
        inputs: &inputs,
        zone: &zone,
        signed_out,
        so_far: att.period.is_none(),
    };
    let target = target_range(&att.courses);
    PresenceView {
        title,
        loading: false,
        day_line: if has {
            day_line(&w, &att, &inputs)
        } else {
            String::new()
        },
        targets: has.then(|| targets(&w, &att, world, &inputs)),
        key_button: (has && !show_key).then(|| w.t("presence.key.title")),
        six_note: six_note(
            &w,
            world,
            &["six.courses", "six.schedule"],
            inputs.student.as_ref(),
        ),
        now_label: w.t("presence.now"),
        open_label: w.t("presence.open.title"),
        check_in_label: w.t("presence.checkIn.title"),
        sign_in: signed_out.then(|| SignIn {
            title: w.t("presence.answer.noSix"),
            why: format!(
                "{} {}",
                w.t("presence.noSix.hint"),
                w.t("presence.noSix.noWatch")
            ),
            button: w.t("presence.signInSix"),
            quiet: !zone.windows.is_empty(),
        }),
        check_ins: zone
            .check_ins
            .iter()
            .filter_map(|session| {
                let student = inputs.student.as_ref()?;
                Some(CheckIn {
                    title: w.t("home.now.checkInOpen"),
                    line: w.tv(
                        "presence.checkIn.class",
                        &[
                            ("code", s(&session.course_code)),
                            ("time", s(w.f.time(session.end))),
                        ],
                    ),
                    button: w.t("home.now.openSix"),
                    said: w.tv(
                        "home.now.openSixLabel",
                        &[("course", s(&session.course_code))],
                    ),
                    url: six_timetable_url(&address(student), Some(session.start)),
                })
            })
            .collect(),
        windows: zone.windows.iter().map(|o| window_card(&w, o)).collect(),
        results: zone
            .results
            .iter()
            .map(|r| six_result(&w, r, &att, inputs.student.as_ref()))
            .collect(),
        receipt: {
            let mut lines = Vec::new();
            if !zone.counted.is_empty() {
                let codes: Vec<&str> = zone.counted.iter().map(String::as_str).collect();
                lines.push(w.tv("presence.six.counted", &[("codes", s(w.f.list(&codes)))]));
            }
            for code in &zone.counted_late {
                lines.push(w.tv("presence.six.countedLate", &[("code", s(code))]));
            }
            lines
        },
        clashes: zone.clashes.iter().map(|c| clash_line(&w, c)).collect(),
        week_note: zone.week.as_ref().map(|event| {
            let period = w.t(match event.kind {
                CalendarKind::Uts => "presence.period.uts",
                CalendarKind::Uas => "presence.period.uas",
                _ => "presence.period.off",
            });
            (
                w.tv(
                    "presence.weekNote",
                    &[
                        ("period", s(period)),
                        ("range", s(w.f.day_range(&event.first_day, &event.last_day))),
                    ],
                ),
                w.t("presence.weekNoteWhy"),
            )
        }),
        key: (show_key && has).then(|| budget_key(&w, &target)),
        empty: (att.courses.is_empty() && !list_changed)
            .then(|| (w.t("presence.empty"), w.t("presence.emptyHint"))),
        groups: groups
            .into_iter()
            .map(|(group, items)| Group {
                title: group_label(&w, group, &items),
                rows: items
                    .iter()
                    .map(|item| course_row(&w, item, group, &ctx))
                    .collect(),
                group,
            })
            .collect(),
        how: (!att.courses.is_empty()).then(|| {
            how_counted(
                &w,
                &att,
                inputs.student.as_ref(),
                att.six_connected && !lectures_over,
            )
        }),
        why_prefix,
    }
}

/// The note about a SIX page that changed (`SixPageNote`), when one of `datasets`' did.
pub fn six_note(
    w: &Words,
    world: &World,
    datasets: &[&str],
    student: Option<&SixStudent>,
) -> Option<SixNote> {
    let page = world.changed_page(datasets)?;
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
    Some(SixNote {
        title: w.t("sixPage.changed"),
        body,
        button: w.t("sixPage.openSix"),
        url: student.map_or(edunex_core::links::SIX_WEB.to_string(), |st| {
            edunex_core::links::six_page_of(name, &address(st))
        }),
    })
}

fn targets(w: &Words, att: &Attendance, world: &World, inputs: &Inputs) -> Targets {
    let default = world
        .settings()
        .map_or(80.0, |s| s.attendance_target as f64);
    Targets {
        label: w.t("presence.targets.button"),
        value: target_range(&att.courses),
        title: w.t("settings.attendance.target"),
        hint: w.t("presence.target.contract"),
        default_name: w.t("presence.targets.default"),
        default_hint: w.t("settings.attendance.targetHintOwn"),
        default_value: format!("{}%", num(default)),
        own_tag: w.t("presence.targets.own"),
        courses: att
            .courses
            .iter()
            .map(|c| TargetRow {
                code: c.code.clone(),
                name: c.name.clone(),
                color: c.color,
                value: format!("{}%", num(c.health.target)),
                own: inputs.own_targets.contains_key(&c.code),
            })
            .collect(),
    }
}

fn budget_key(w: &Words, target: &str) -> BudgetKey {
    let t = || [("target", s(target))];
    let example =
        |allowed: f64, used: f64, over: f64, tone: BarTone, word: String, means: String| {
            KeyExample {
                bar: bar_view(
                    &Bar {
                        allowed,
                        used,
                        over,
                        estimate: false,
                    },
                    tone,
                ),
                tone,
                word,
                means,
            }
        };
    BudgetKey {
        title: w.t("presence.key.title"),
        lead: w.tv("presence.key.lead", &t()),
        got_it: w.t("presence.key.gotIt"),
        examples: vec![
            example(
                3.0,
                1.0,
                0.0,
                BarTone::Neutral,
                w.tv("presence.bar.left", &[("count", n(2.0))]),
                w.t("presence.key.left"),
            ),
            example(
                3.0,
                3.0,
                0.0,
                BarTone::Warning,
                w.t("presence.bar.noneLeft"),
                w.t("presence.key.none"),
            ),
            example(
                3.0,
                3.0,
                1.0,
                BarTone::Danger,
                w.tv("presence.bar.over", &[("count", n(1.0))]),
                w.tv("presence.key.over", &t()),
            ),
        ],
    }
}

/// The bar's look (`AbsenceBar`, size sm: 96 px, 2 px gaps).
pub fn bar_view(bar: &Bar, tone: BarTone) -> BarView {
    const WIDTH: f64 = 96.0;
    const GAP: f64 = 2.0;
    let own = if bar.allowed > 0.0 {
        (WIDTH - GAP * (bar.allowed - 1.0)) / bar.allowed
    } else {
        WIDTH / 4.0
    };
    let over_width = if bar.over > 0.0 {
        own.min((WIDTH / 2.0 - GAP * (bar.over - 1.0)) / bar.over)
            .max(6.0)
    } else {
        own
    };
    BarView {
        allowed: bar.allowed,
        used: if bar.estimate {
            0.0
        } else {
            bar.used.min(bar.allowed)
        },
        over: bar.over,
        estimate: bar.estimate,
        // Past the limit the bar itself is full, so amber: only what's over it is red.
        used_tone: match tone {
            BarTone::Neutral => BarTone::Neutral,
            BarTone::Warning | BarTone::Danger => BarTone::Warning,
        },
        over_width,
    }
}

// ---------------------------------------------------------------- groups

fn groups_of(
    courses: &[CourseAttendance],
    signed_out: bool,
) -> Vec<(PresenceGroup, Vec<CourseAttendance>)> {
    GROUP_ORDER
        .iter()
        .map(|group| {
            let items: Vec<CourseAttendance> = courses
                .iter()
                .filter(|c| presence_group(&c.health, signed_out) == *group)
                .cloned()
                .collect();
            let sorted = sort_group(
                *group,
                &items,
                |c| &c.health,
                |c| c.next_window.as_ref().map(|(s, _)| s.opens_at),
            );
            (*group, sorted)
        })
        .filter(|(_, items)| !items.is_empty())
        .collect()
}

fn shared_target(items: &[CourseAttendance]) -> Option<f64> {
    let first = items.first()?.health.target;
    items
        .iter()
        .all(|c| c.health.target == first)
        .then_some(first)
}

fn group_label(w: &Words, group: PresenceGroup, items: &[CourseAttendance]) -> String {
    let target = shared_target(items);
    let with = |key: &str, mixed: &str| match target {
        Some(t) => w.tv(key, &[("target", n(t))]),
        None => w.t(mixed),
    };
    match group {
        PresenceGroup::Out => with("presence.status.out", "presence.group.outMixed"),
        PresenceGroup::None => w.t("presence.group.none"),
        PresenceGroup::Edunex => w.t("presence.group.edunex"),
        PresenceGroup::Spare => w.t("presence.group.spare"),
        PresenceGroup::Unknown => w.t("presence.budget.unknown"),
        PresenceGroup::Missed => with("presence.budget.missed", "presence.group.missedMixed"),
        PresenceGroup::Met => with("presence.group.met", "presence.group.metMixed"),
        PresenceGroup::Courses => w.t("presence.courses"),
    }
}

// ---------------------------------------------------------------- the next class day

fn day_line(w: &Words, att: &Attendance, inputs: &Inputs) -> String {
    let healths: Vec<AttendanceHealth> = att.courses.iter().map(|c| c.health.clone()).collect();
    let Some(answer) = day_answer(
        &healths,
        &att.schedule,
        att.period.as_ref(),
        inputs.now,
        &inputs.unread,
    ) else {
        return String::new();
    };
    let unread_line = |count: usize| {
        if count > 0 {
            format!(
                " {}",
                w.tv("presence.day.unread", &[("count", n(count as f64))])
            )
        } else {
            String::new()
        }
    };
    match answer {
        DayAnswer::Ended { last_day } => w.tv(
            "presence.ended",
            &[("date", s(day_label(w, day_noon(&last_day))))],
        ),
        DayAnswer::Next { at, unread } => format!(
            "{}{}",
            w.tv("presence.day.next", &[("day", s(day_label(w, at)))]),
            unread_line(unread)
        ),
        DayAnswer::Day {
            day,
            count,
            spare,
            unread,
        } => {
            let count_line = w.tv(
                if day == Day::Today {
                    "presence.day.today"
                } else {
                    "presence.day.tomorrow"
                },
                &[("count", n(count as f64))],
            );
            let when = w.t(if day == Day::Today {
                "presence.day.when.today"
            } else {
                "presence.day.when.tomorrow"
            });
            let answer_line = match spare {
                None => count_line,
                Some(spare) => {
                    let codes: Vec<&str> = spare.codes.iter().map(String::as_str).collect();
                    let named = [
                        ("day", s(&when)),
                        ("codes", s(w.f.list(&codes))),
                        ("count", n(spare.codes.len() as f64)),
                    ];
                    if spare.of < spare.courses || spare.of == 1 {
                        if !spare.codes.is_empty() {
                            w.tv("presence.day.some", &named)
                        } else if spare.courses == 1 {
                            format!("{count_line} {}", w.t("presence.day.oneNone"))
                        } else {
                            count_line
                        }
                    } else if spare.codes.len() == spare.of {
                        w.tv("presence.day.all", &[("day", s(&when))])
                    } else if spare.codes.is_empty() {
                        w.tv("presence.day.none", &[("day", s(&when))])
                    } else {
                        w.tv("presence.day.only", &named)
                    }
                }
            };
            format!("{answer_line}{}", unread_line(unread))
        }
    }
}

// ---------------------------------------------------------------- what needs the Student now

pub struct ResultItem {
    pub code: String,
    pub absent: bool,
    pub start: f64,
}

pub struct ZoneClash {
    pub a: AttendanceHealth,
    pub b: AttendanceHealth,
    pub from: f64,
    pub to: f64,
}

pub struct Zone {
    pub check_ins: Vec<ClassSession>,
    pub windows: Vec<OpenWindow>,
    pub results: Vec<ResultItem>,
    pub counted: Vec<String>,
    pub counted_late: Vec<String>,
    pub clashes: Vec<ZoneClash>,
    /// Two or more courses' next class falls in one exam week (or holiday).
    pub week: Option<CalendarEvent>,
    pub week_codes: Vec<String>,
}

fn now_zone(att: &Attendance, inputs: &Inputs) -> Zone {
    let now = inputs.now;
    let today = wib_day(now);
    let health = |code: &str| {
        att.courses
            .iter()
            .find(|c| c.code == code)
            .map(|c| &c.health)
    };
    let check_ins = if inputs.student.is_some() {
        att.schedule
            .iter()
            .filter(|s| {
                inputs
                    .check_ins
                    .get(&s.id)
                    .is_some_and(|c| c.state == SixCheckInState::Open)
                    && checking_in(s, now)
            })
            .cloned()
            .collect()
    } else {
        vec![]
    };
    let mut results: Vec<ResultItem> = att
        .results
        .values()
        .filter(|r| {
            health(&r.course_code).is_some() && result_needs_student(r, &att.count_log, now)
        })
        .map(|r| ResultItem {
            code: r.course_code.clone(),
            absent: r.result == SixClassResultResult::Absent,
            start: r.start,
        })
        .collect();
    results.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut counted_today: Vec<_> = att
        .results
        .values()
        .filter(|r| {
            r.result == SixClassResultResult::Counted
                && wib_day(r.at) == today
                && health(&r.course_code).is_some()
        })
        .collect();
    counted_today.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut counted: Vec<String> = Vec::new();
    let mut counted_late: Vec<String> = Vec::new();
    for r in counted_today {
        let list = if r.was_at.is_none() {
            &mut counted
        } else {
            &mut counted_late
        };
        if !list.contains(&r.course_code) {
            list.push(r.course_code.clone());
        }
    }
    let mut todays: Vec<&ClassSession> = att
        .schedule
        .iter()
        .filter(|s| {
            wib_day(s.start) == today
                && s.end > now
                && !is_exam_activity(&s.activity)
                && health(&s.course_code).is_some()
        })
        .collect();
    todays.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut clashes: Vec<ZoneClash> = Vec::new();
    for (i, x) in todays.iter().enumerate() {
        for y in &todays[i + 1..] {
            if y.course_code != x.course_code
                && y.start < x.end
                && x.start < y.end
                && !clashes
                    .iter()
                    .any(|c| c.a.code == x.course_code && c.b.code == y.course_code)
            {
                clashes.push(ZoneClash {
                    a: health(&x.course_code).cloned().expect("known"),
                    b: health(&y.course_code).cloned().expect("known"),
                    from: x.start.max(y.start),
                    to: x.end.min(y.end),
                });
            }
        }
    }
    // The next class of each course, when it may not run, by the exam week (or holiday) it falls in.
    let mut uncertain: Vec<(CalendarEvent, Vec<String>)> = Vec::new();
    for c in &att.courses {
        let Some(first) = c.health.left.upcoming.first() else {
            continue;
        };
        if !first.uncertain || c.health.needs_uncertain {
            continue;
        }
        if let Some(event) = period_of(&inputs.events, first.start) {
            match uncertain.iter_mut().find(|(e, _)| e.id == event.id) {
                Some((_, codes)) => codes.push(c.code.clone()),
                None => uncertain.push((event.clone(), vec![c.code.clone()])),
            }
        }
    }
    let shared = uncertain.into_iter().find(|(_, codes)| codes.len() >= 2);
    Zone {
        check_ins,
        windows: att.open.clone(),
        results,
        counted,
        counted_late,
        clashes,
        week_codes: shared.as_ref().map(|s| s.1.clone()).unwrap_or_default(),
        week: shared.map(|s| s.0),
    }
}

fn period_of(events: &[CalendarEvent], at: f64) -> Option<&CalendarEvent> {
    let day = wib_day(at);
    events.iter().find(|e| {
        matches!(
            e.kind,
            CalendarKind::Uts | CalendarKind::Uas | CalendarKind::Holiday
        ) && e.first_day <= day
            && day <= e.last_day
    })
}

fn window_card(w: &Words, window: &OpenWindow) -> WindowCard {
    let no_six = window
        .health
        .as_ref()
        .is_some_and(|h| h.counted_in == CountedIn::NoSix);
    let not_known = !no_six
        && window
            .health
            .as_ref()
            .is_some_and(|h| h.counted_in == CountedIn::Unknown);
    let course = window.action.activity == PresenceActivity::Course;
    let time = w.f.time(window.session.closes_at);
    let label = action_label(w, &window.action);
    let mut why: Vec<String> = Vec::new();
    if course {
        why.push(w.tv(
            "presence.open.do",
            &[("action", s(&label)), ("time", s(&time))],
        ));
    }
    why.push(w.t(if no_six {
        "presence.open.noSixWhy"
    } else if not_known {
        "presence.open.notKnownWhy"
    } else {
        "presence.open.countsWhy"
    }));
    let task = window.action.task.as_ref().map(|t| t.id);
    let title = if course {
        w.t("presence.open.fill")
    } else {
        label
    };
    let closes = w.tv("presence.open.closes", &[("time", s(&time))]);
    let mut meta = vec![window.code.clone()];
    if no_six || not_known {
        meta.push(w.t("presence.open.maybe"));
    }
    WindowCard {
        said: facts_label(&[
            &title,
            &closes,
            &facts_label(&meta.iter().map(String::as_str).collect::<Vec<_>>()),
        ]),
        title,
        closes,
        meta,
        why: why.join(" "),
        button: w.t(if task.is_some() {
            "presence.open.task"
        } else {
            "presence.open.record"
        }),
        primary: !no_six,
        task,
        url: window.action.url.clone(),
        opens_at: window.session.opens_at,
        closes_at: window.session.closes_at,
        left_label: w.tv(
            "presence.open.left",
            &[("time", s(w.f.countdown(window.session.closes_at)))],
        ),
    }
}

fn six_result(
    w: &Words,
    r: &ResultItem,
    att: &Attendance,
    student: Option<&SixStudent>,
) -> ResultNotice {
    let today = w.f.day_offset(r.start) == 0.0;
    let vars = [("code", s(&r.code)), ("day", s(day_label(w, r.start)))];
    let title = match (r.absent, today) {
        (true, true) => w.tv("presence.six.absent", &vars),
        (true, false) => w.tv("presence.six.absentOn", &vars),
        (false, true) => w.tv("presence.six.missing", &vars),
        (false, false) => w.tv("presence.six.missingOn", &vars),
    };
    let health = att
        .courses
        .iter()
        .find(|c| c.code == r.code)
        .map(|c| &c.health);
    let body = match health {
        Some(h) if r.absent && h.state == AttendanceState::Out => w.tv(
            "presence.six.absentOut",
            &[("code", s(&r.code)), ("target", n(h.target))],
        ),
        _ => w.t("presence.six.fix"),
    };
    ResultNotice {
        danger: r.absent,
        title,
        body,
        button: student.map(|st| {
            (
                w.t("presence.checkSix"),
                six_timetable_url(&address(st), Some(r.start)),
            )
        }),
    }
}

fn clash_line(w: &Words, clash: &ZoneClash) -> ClashLine {
    let pick = clash_pick(&clash.a, &clash.b);
    let why = clash_answer(w, &clash.a, &clash.b);
    let answer = match (&pick.pick, pick.why) {
        (Some(code), _) => w.tv("presence.clash.pick", &[("code", s(code))]),
        (None, Some(ClashWhy::BothNone)) => w.t("presence.clash.ask"),
        _ => String::new(),
    };
    ClashLine {
        title: w.tv(
            "presence.clash.today",
            &[
                ("a", s(&clash.a.code)),
                ("b", s(&clash.b.code)),
                ("time", s(w.f.time_range(clash.from, clash.to))),
            ],
        ),
        answer,
        why: why.unwrap_or_default(),
    }
}

/// The clash answer in words, from `clash_pick`; None when the app can't say.
fn clash_answer(w: &Words, a: &AttendanceHealth, b: &AttendanceHealth) -> Option<String> {
    let pick = clash_pick(a, b);
    let why = pick.why?;
    let picked = if pick.pick.as_deref() == Some(a.code.as_str()) {
        a
    } else {
        b
    };
    let other = if std::ptr::eq(picked, a) { b } else { a };
    let left = |h: &AttendanceHealth| n(h.absences_left.unwrap_or(0.0));
    Some(match why {
        ClashWhy::None => w.tv("presence.clash.none", &[("code", s(&picked.code))]),
        ClashWhy::Fewer => w.tv(
            "presence.clash.fewer",
            &[
                ("code", s(&picked.code)),
                ("count", left(picked)),
                ("other", s(&other.code)),
                ("otherCount", left(other)),
            ],
        ),
        ClashWhy::NoneOut => w.tv(
            "presence.clash.noneOut",
            &[
                ("code", s(&picked.code)),
                ("other", s(&other.code)),
                ("target", n(other.target)),
            ],
        ),
        ClashWhy::SpareOut => w.tv(
            "presence.clash.spareOut",
            &[
                ("code", s(&picked.code)),
                ("count", left(picked)),
                ("other", s(&other.code)),
                ("target", n(other.target)),
            ],
        ),
        ClashWhy::BothNone => w.t("presence.clash.bothNone"),
        ClashWhy::Even => w.tv("presence.clash.even", &[("count", left(a))]),
    })
}

// ---------------------------------------------------------------- a course

struct RowContext<'a> {
    att: &'a Attendance,
    inputs: &'a Inputs,
    zone: &'a Zone,
    signed_out: bool,
    so_far: bool,
}

fn course_row(w: &Words, item: &CourseAttendance, group: PresenceGroup, ctx: &RowContext) -> Row {
    let health = &item.health;
    let meta = meta_parts(w, item, ctx);
    let words = if ctx.signed_out {
        None
    } else {
        budget_words(w, health, ctx.so_far)
    };
    let own = ctx.inputs.own_targets.contains_key(&item.code);
    let mut said: Vec<String> = vec![format!("{} {}", item.code, item.name)];
    if let Some(words) = &words {
        said.push(words.label.trim_end_matches('.').to_string());
        if own {
            said.push(w.tv("presence.row.ownTarget", &[("value", n(health.target))]));
        }
        if let Some(held) = health.held.filter(|h| *h != 0.0) {
            let attended = health.attended.unwrap_or(0.0);
            said.push(w.tv(
                "presence.row.count",
                &[
                    ("attended", n(attended)),
                    ("held", n(held)),
                    ("percent", n(percent(attended, held))),
                ],
            ));
        }
    } else {
        said.push(side_text(w, group, health));
    }
    said.extend(meta.iter().cloned());
    said.retain(|p| !p.trim().is_empty());
    Row {
        code: item.code.clone(),
        name: item.name.clone(),
        color: item.color,
        said: said.join(", "),
        side: side(w, item, group, own, ctx),
        line: exception(w, item, ctx),
        meta,
    }
}

fn side(
    w: &Words,
    item: &CourseAttendance,
    group: PresenceGroup,
    own: bool,
    ctx: &RowContext,
) -> Side {
    let health = &item.health;
    if ctx.signed_out {
        return Side::None;
    }
    if matches!(
        group,
        PresenceGroup::Out | PresenceGroup::None | PresenceGroup::Spare | PresenceGroup::Unknown
    ) {
        let Some(words) = budget_words(w, health, ctx.so_far) else {
            return Side::None;
        };
        let quiet = group == PresenceGroup::None && words.tone == BarTone::Warning;
        let (share, share_said) = match health.held.filter(|h| *h != 0.0) {
            Some(held) => {
                let attended = health.attended.unwrap_or(0.0);
                let p = percent(attended, held);
                (
                    w.tv("presence.share.short", &[("percent", n(p))]),
                    w.tv(
                        "presence.row.count",
                        &[
                            ("attended", n(attended)),
                            ("held", n(held)),
                            ("percent", n(p)),
                        ],
                    ),
                )
            }
            None => (String::new(), String::new()),
        };
        return Side::Budget {
            bar: words.bar.as_ref().map(|b| bar_view(b, words.tone)),
            bold: if quiet {
                String::new()
            } else {
                words.bold.clone()
            },
            bold_tone: match words.tone {
                BarTone::Neutral => Tone::Plain,
                BarTone::Warning => Tone::Warning,
                BarTone::Danger => Tone::Danger,
            },
            own: if own {
                w.tv("presence.row.ownTarget", &[("value", n(health.target))])
            } else {
                String::new()
            },
            share,
            share_said,
            label: words.label,
        };
    }
    let text = side_text(w, group, health);
    if text.is_empty() {
        return Side::None;
    }
    Side::Text {
        text,
        danger: group == PresenceGroup::Missed,
    }
}

fn side_text(w: &Words, group: PresenceGroup, health: &AttendanceHealth) -> String {
    if group == PresenceGroup::Edunex && health.edunex_closed > 0 {
        return w.tv(
            "presence.edunexTally",
            &[
                ("recorded", n(health.edunex_recorded as f64)),
                ("closed", n(health.edunex_closed as f64)),
            ],
        );
    }
    if matches!(group, PresenceGroup::Met | PresenceGroup::Missed)
        && let Some(held) = health.held.filter(|h| *h != 0.0)
    {
        return w.tv(
            "presence.row.final",
            &[("percent", n(percent(health.attended.unwrap_or(0.0), held)))],
        );
    }
    String::new()
}

/// The class going on now, else the next one (SIX's, else the weekly slot carried on).
fn class_of(
    item: &CourseAttendance,
    ctx: &RowContext,
) -> Option<(Option<ClassSession>, f64, bool)> {
    let now = ctx.inputs.now;
    if let Some(live) = ctx.att.schedule.iter().find(|s| {
        s.course_code == item.code
            && s.start <= now
            && now < s.end
            && !is_exam_activity(&s.activity)
    }) {
        return Some((Some(live.clone()), live.start, true));
    }
    if let Some(next) = &item.health.left.next {
        return Some((Some(next.clone()), next.start, false));
    }
    item.health
        .left
        .upcoming
        .first()
        .map(|m| (None, m.start, false))
}

fn window_when(w: &Words, session: &PresenceSession, action: &PresenceAction) -> String {
    if action.activity == PresenceActivity::Assignment {
        return w.tv(
            "presence.row.handIn",
            &[
                ("day", s(day_label(w, session.closes_at))),
                ("time", s(w.f.time(session.closes_at))),
            ],
        );
    }
    format!(
        "{}, {}",
        w.f.relative_day(session.opens_at),
        w.f.time_range(session.opens_at, session.closes_at)
    )
}

/// The meta line: on now until when, or the next class and its room; signed out, the next Edunex window.
fn meta_parts(w: &Words, item: &CourseAttendance, ctx: &RowContext) -> Vec<String> {
    let keep = |parts: Vec<String>| parts.into_iter().filter(|p| !p.trim().is_empty()).collect();
    if ctx.signed_out {
        return match &item.next_window {
            Some((session, action)) => {
                vec![w.tv(
                    "presence.row.window",
                    &[("when", s(window_when(w, session, action)))],
                )]
            }
            None => vec![],
        };
    }
    let at = class_of(item, ctx);
    if let Some((Some(session), _, true)) = &at {
        return keep(vec![
            w.tv("presence.row.now", &[("time", s(w.f.time(session.end)))]),
            session.room.clone().unwrap_or_default(),
        ]);
    }
    if let Some(day) = first_unread_day(
        &ctx.inputs.unread,
        &ctx.att.schedule,
        ctx.inputs.now,
        at.as_ref().map(|a| a.1),
        Some(&item.code),
    ) {
        return vec![w.tv(
            "home.now.unread",
            &[("day", s(w.f.relative_day(day_noon(&day))))],
        )];
    }
    let Some((session, start, _)) = at else {
        return vec![];
    };
    let time = match &session {
        Some(s) => w.f.time_range(s.start, s.end),
        None => w.f.time(start),
    };
    let when = match w.f.day_offset(start) as i64 {
        0 => w.tv("presence.row.nextToday", &[("time", s(&time))]),
        1 => w.tv("presence.row.nextTomorrow", &[("time", s(&time))]),
        _ => w.tv(
            "presence.row.nextOn",
            &[("day", s(day_label(w, start))), ("time", s(&time))],
        ),
    };
    keep(vec![when, session.and_then(|s| s.room).unwrap_or_default()])
}

fn one(key: &'static str, text: String, why: String, tone: Tone) -> Option<Line> {
    Some(Line {
        why: why.clone(),
        statuses: vec![Status {
            key,
            text,
            why,
            tone,
        }],
        actions: vec![],
    })
}

/// One line of statuses at most, the first case that applies (`Exception`).
fn exception(w: &Words, item: &CourseAttendance, ctx: &RowContext) -> Option<Line> {
    if ctx.signed_out {
        return None;
    }
    let health = &item.health;
    let now = ctx.inputs.now;
    let at = class_of(item, ctx);
    let counts = matches!(
        health.counted_in,
        CountedIn::Six | CountedIn::Both | CountedIn::Unknown
    );
    let student = ctx.inputs.student.as_ref();
    // 1–2. Tandai Hadir for the class on now (or one that ended within the hour).
    if student.is_some() && counts {
        let state = |id: &str| ctx.inputs.check_ins.get(id).map(|c| c.state);
        let recent = ctx.att.schedule.iter().find(|s| {
            s.course_code == item.code
                && !is_exam_activity(&s.activity)
                && s.start <= now
                && now < s.end + GONE_FOR
                && state(&s.id) == Some(SixCheckInState::Gone)
        });
        if let Some((Some(session), _, true)) = &at
            && checking_in(session, now)
            && state(&session.id).unwrap_or(SixCheckInState::Waiting) == SixCheckInState::Waiting
        {
            return one(
                "checkIn",
                w.t("presence.row.watching"),
                w.t("presence.row.watchingWhy"),
                Tone::Muted,
            );
        }
        if recent.is_some() {
            return one(
                "checkIn",
                w.t("presence.row.gone"),
                w.t("presence.row.goneWhy"),
                Tone::Muted,
            );
        }
    }
    // 3. Out of reach or finished below: the fix, calm, its actions blue.
    if matches!(health.state, AttendanceState::Out | AttendanceState::Missed)
        && !ctx
            .zone
            .results
            .iter()
            .any(|r| r.code == item.code && r.absent)
    {
        let mut actions = Vec::new();
        if let Some(st) = student {
            actions.push(RowAction::Six {
                text: w.t("presence.checkSix"),
                url: six_timetable_url(&address(st), None),
            });
        }
        if health.state == AttendanceState::Out {
            let text = w.t("presence.changeTarget");
            actions.push(RowAction::Target {
                said: format!("{text}: {}", item.code),
                text,
            });
        }
        let why = w.t("presence.warn.out");
        return Some(Line {
            statuses: vec![Status {
                key: "lecturer",
                text: w.t("presence.row.askLecturer"),
                why: why.clone(),
                tone: Tone::Muted,
            }],
            why,
            actions,
        });
    }
    // 4. No absences left, and the target hangs on a class that may not run.
    if health.needs_uncertain
        && let Some(needed) = health.left.upcoming.iter().find(|m| m.uncertain)
    {
        return one(
            "needed",
            w.tv(
                "presence.row.mustAttend",
                &[("date", s(day_label(w, needed.start)))],
            ),
            uncertain_text(w, needed.start, &ctx.inputs.events, Some(health.target)),
            Tone::Warning,
        );
    }
    // 5. The next class clashes with another course's (unless today's clash line says it).
    let on_card = ctx
        .zone
        .clashes
        .iter()
        .any(|c| c.a.code == item.code || c.b.code == item.code);
    if let Some(clash) = &item.clash
        && !on_card
    {
        let mine: Vec<&ClassSession> = ctx
            .att
            .schedule
            .iter()
            .filter(|s| s.course_code == item.code)
            .collect();
        let theirs: Vec<&ClassSession> = ctx
            .att
            .schedule
            .iter()
            .filter(|s| s.course_code == clash.other)
            .collect();
        let time = w.f.time_range(clash.from, clash.to);
        let head = if on_usual_slot(&clash.session, &mine) && on_usual_slot(&clash.with, &theirs) {
            w.tv(
                "presence.row.clashEvery",
                &[
                    ("code", s(&clash.other)),
                    ("weekday", s(w.f.weekday(clash.from))),
                    ("time", s(&time)),
                ],
            )
        } else {
            w.tv(
                "presence.row.clashOn",
                &[
                    ("code", s(&clash.other)),
                    ("day", s(day_label(w, clash.from))),
                    ("time", s(&time)),
                ],
            )
        };
        let (pick, tail) = if clash.pick.pick.as_deref() == Some(item.code.as_str()) {
            (
                w.t("presence.row.pickThis"),
                w.t("presence.row.clashPicked"),
            )
        } else if clash.pick.pick.as_deref() == Some(clash.other.as_str()) {
            (
                w.tv("presence.row.pickOther", &[("code", s(&clash.other))]),
                w.tv("presence.row.clashOther", &[("code", s(&clash.other))]),
            )
        } else {
            (w.t("presence.row.pickAsk"), w.t("presence.row.clashAsk"))
        };
        return Some(Line {
            why: format!("{head} {tail}"),
            statuses: vec![
                Status {
                    key: "clash",
                    text: w.tv("presence.row.clash", &[("code", s(&clash.other))]),
                    why: head,
                    tone: Tone::Warning,
                },
                Status {
                    key: "pick",
                    text: pick,
                    why: tail,
                    tone: Tone::Muted,
                },
            ],
            actions: vec![],
        });
    }
    // 6–7. What the next class's Edunex window asks, where Edunex keeps the count too.
    let next = &health.left.next;
    if let Some((session, action)) = &item.next_window
        && (action.activity != PresenceActivity::Course || health.counted_in == CountedIn::Edunex)
    {
        let label = action_label(w, action);
        let time = w.f.time(session.closes_at);
        if health.counted_in == CountedIn::Both
            && action.activity != PresenceActivity::Course
            && next
                .as_ref()
                .is_some_and(|n| wib_day(session.opens_at) == wib_day(n.start))
        {
            let mut lower = label.clone();
            if let Some(first) = lower.chars().next() {
                lower = first.to_lowercase().collect::<String>() + &label[first.len_utf8()..];
            }
            return one(
                "window",
                w.tv(
                    "presence.record.bothDo",
                    &[("action", s(lower)), ("time", s(&time))],
                ),
                String::new(),
                Tone::Muted,
            );
        }
        if health.counted_in == CountedIn::Edunex {
            let assignment = action.activity == PresenceActivity::Assignment;
            return one(
                "window",
                w.tv(
                    "presence.row.windowDo",
                    &[
                        (
                            "when",
                            s(if assignment {
                                day_label(w, session.closes_at)
                            } else {
                                window_when(w, session, action)
                            }),
                        ),
                        (
                            "action",
                            s(if assignment {
                                w.tv(
                                    "presence.row.byTime",
                                    &[("action", s(&label)), ("time", s(&time))],
                                )
                            } else {
                                label.clone()
                            }),
                        ),
                    ],
                ),
                String::new(),
                Tone::Muted,
            );
        }
    }
    // 8. The next class may not run, unless the note on top says it for every course.
    if let Some(first) = health.left.upcoming.first()
        && first.uncertain
        && !ctx.zone.week_codes.contains(&item.code)
    {
        return one(
            "maybe",
            w.tv(
                "presence.row.maybeNot",
                &[("date", s(day_label(w, first.start)))],
            ),
            uncertain_text(w, first.start, &ctx.inputs.events, None),
            Tone::Warning,
        );
    }
    // 9. A lab next, in a course that also has lectures.
    if let Some((Some(session), _, _)) = &at {
        let lab = session.activity.to_lowercase();
        if (lab.contains("praktikum") || lab.contains("tutorial"))
            && ctx.att.schedule.iter().any(|s| {
                s.course_code == item.code && s.activity.trim().eq_ignore_ascii_case("kuliah")
            })
        {
            return one(
                "lab",
                w.t("presence.row.labRules"),
                w.t("presence.row.lab"),
                Tone::Muted,
            );
        }
    }
    None
}

/// "Kam 15 Okt masuk masa UTS, …", naming the period; `target`: the course's target hangs on that class.
fn uncertain_text(w: &Words, start: f64, events: &[CalendarEvent], target: Option<f64>) -> String {
    let date = day_label(w, start);
    let event = period_of(events, start);
    if event.is_some_and(|e| e.kind == CalendarKind::Holiday) {
        return match target {
            Some(t) => w.tv(
                "presence.warn.neededHoliday",
                &[("date", s(&date)), ("target", n(t))],
            ),
            None => w.tv("presence.warn.uncertainHoliday", &[("date", s(&date))]),
        };
    }
    let period = w.t(match event.map(|e| e.kind) {
        Some(CalendarKind::Uts) => "presence.period.uts",
        Some(CalendarKind::Uas) => "presence.period.uas",
        _ => "presence.period.off",
    });
    match target {
        Some(t) => w.tv(
            "presence.warn.needed",
            &[("date", s(&date)), ("period", s(&period)), ("target", n(t))],
        ),
        None => w.tv(
            "presence.warn.uncertain",
            &[("date", s(&date)), ("period", s(&period))],
        ),
    }
}

// ---------------------------------------------------------------- how it's counted

fn how_counted(w: &Words, att: &Attendance, student: Option<&SixStudent>, recording: bool) -> How {
    let date = att
        .last_day
        .as_ref()
        .map_or("-".to_string(), |d| day_label(w, day_noon(d)));
    let mut items = Vec::new();
    if recording {
        items.push(w.t("presence.footer"));
        items.push(dates(w, att));
    }
    items.push(w.t("presence.how.six"));
    items.push(w.tv("presence.how.left", &[("date", s(&date))]));
    for key in [
        "presence.how.uncertain",
        "presence.how.edunex",
        "presence.how.target",
        "presence.how.check",
    ] {
        items.push(w.t(key));
    }
    How {
        title: w.t("presence.how"),
        items,
        button: student.map(|st| {
            (
                w.t("presence.openSix"),
                six_timetable_url(&address(st), None),
            )
        }),
    }
}

fn dates(w: &Words, att: &Attendance) -> String {
    let Some(last_day) = &att.last_day else {
        return w.t("presence.estimateNoDate");
    };
    let date = day_label(w, day_noon(last_day));
    let estimated = att.courses.iter().any(|c| c.health.left.estimated);
    if !estimated || att.schedule.is_empty() {
        return w.tv("presence.estimateEnd", &[("date", s(&date))]);
    }
    let latest = att
        .schedule
        .iter()
        .map(|s| s.start)
        .fold(f64::NEG_INFINITY, f64::max);
    let month = wib_day(latest);
    let year = edunex_core::js::number(&month[..4]);
    let m = edunex_core::js::number(&month[5..7]);
    let covered = edunex_core::js::date_utc(year, m, 1.0, 0.0, 0.0, 0.0) - 7.0 * HOUR - DAY / 2.0;
    w.tv(
        "presence.estimate",
        &[("date", s(&date)), ("day", s(w.f.day_month(covered)))],
    )
}
