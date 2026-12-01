//! Beranda's view model (from the UI bake-off; the real reasoning comes with `crates/core`).
//!
//! It reads a [`Snapshot`] (`data.rs`): the datasets, statuses and settings the engine published, or the demo's
//! (`scripts/rust/demo-snapshot.json`), whose snapshot also carries Beranda's reasoning as the TS core worked it
//! out (`derived`: what's on now, the day's plan, what needs the Student, what changed, each course's attendance
//! health; empty off the demo until `crates/core` works it out). This file only turns those into the rows and
//! words the window draws, in Indonesian or English, with the strings copied exactly from `src/core/strings`
//! (`strings` in the demo's JSON). It is toolkit-free.

use edunex_desktop::data::Snapshot;
use serde_json::Value;
use std::sync::LazyLock;

pub const SNAPSHOT: &str = edunex_desktop::data::DEMO;

/// The words the view model uses, from the demo's file (the app's strings, not the demo's data).
static STRINGS: LazyLock<Value> = LazyLock::new(|| {
    let root: Value = serde_json::from_str(SNAPSHOT).expect("demo-snapshot.json is JSON");
    root["strings"].clone()
});
static NULL: Value = Value::Null;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// ITB keeps Western Indonesian Time all year.
const WIB: i64 = 7 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Id,
    En,
}

/// What a word or mark means, so each toolkit picks the token (docs/design-system.md, Color).
#[allow(dead_code)] // Success: the design system's green, not on this screen today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Muted,
    Warning,
    Danger,
    Success,
}

/// The icons the slice draws (Fluent UI System Icons, the app's set; `icons/<name>.svg` in each crate).
// Shared by both slices: each names some of these itself, and only GPUI's asks for the file name.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Home,
    ListChecks,
    Calendar,
    Hand,
    GraduationCap,
    BookOpen,
    Palette,
    Settings,
    Search,
    Bell,
    MapPin,
    CalendarClock,
    Alarm,
    Video,
    FileText,
    ArrowUpRight,
    AlertTriangle,
    Target,
    Overlap,
}

#[allow(dead_code)]
impl Icon {
    pub fn file(self) -> &'static str {
        match self {
            Icon::Home => "home",
            Icon::ListChecks => "list-checks",
            Icon::Calendar => "calendar",
            Icon::Hand => "hand",
            Icon::GraduationCap => "graduation-cap",
            Icon::BookOpen => "book-open",
            Icon::Palette => "palette",
            Icon::Settings => "settings",
            Icon::Search => "search",
            Icon::Bell => "bell",
            Icon::MapPin => "map-pin",
            Icon::CalendarClock => "calendar-clock",
            Icon::Alarm => "alarm",
            Icon::Video => "video",
            Icon::FileText => "file-text",
            Icon::ArrowUpRight => "arrow-up-right",
            Icon::AlertTriangle => "alert-triangle",
            Icon::Target => "target",
            Icon::Overlap => "overlap",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Edunex,
    Six,
}

/// A course's identity color (one of the ten in `src/core/course-colors.ts`), by name.
pub type ColorId = &'static str;

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub text: String,
    /// Amber, with a warning mark: something needs the Student today.
    pub warning: bool,
    /// What a screen reader adds (", Perlu perhatianmu").
    pub said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NavItem {
    pub screen: Screen,
    pub label: String,
    pub icon: Icon,
    pub badge: Option<Badge>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Screen {
    Home,
    Tasks,
    Schedule,
    Presence,
    Grades,
    Plan,
}

pub const SCREENS: [Screen; 6] = [
    Screen::Home,
    Screen::Tasks,
    Screen::Schedule,
    Screen::Presence,
    Screen::Grades,
    Screen::Plan,
];

#[derive(Clone, Debug, PartialEq)]
pub struct CourseItem {
    pub code: String,
    pub name: String,
    pub color: ColorId,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SourceRow {
    pub source: Source,
    pub name: String,
    pub state: String,
    pub live: bool,
    pub updated: String,
    /// "Masuk ke Edunex": opens the (pretend) sign-in window.
    pub sign_in: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shell {
    pub menu_label: String,
    pub nav: Vec<NavItem>,
    pub courses_label: String,
    pub course_colors_label: String,
    pub courses: Vec<CourseItem>,
    pub account_name: String,
    pub account_initials: String,
    pub settings_label: String,
    pub search_label: String,
    pub alerts_label: String,
    pub status_title: String,
    /// "Diperbarui baru saja": the top bar's one quiet status.
    pub status_text: String,
    pub status_live: bool,
    pub sources: Vec<SourceRow>,
    pub pdf_label: String,
    pub theme_label: String,
    pub language_label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub text: String,
    pub tone: Tone,
    pub icon: Option<Icon>,
    /// Drawn with a dotted underline: it has a reason behind it ("Jam berubah").
    pub explained: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub source: Source,
    pub label: String,
    pub status: String,
    /// The Presence window's time left, 0–1 (the countdown bar).
    pub left: Option<f32>,
    pub button: String,
    pub button_label: String,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NowCard {
    pub start: String,
    pub end: String,
    pub live: bool,
    pub eyebrow: String,
    pub title: String,
    pub code: String,
    pub color: ColorId,
    pub room: Option<String>,
    pub statuses: Vec<Status>,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayRow {
    pub start: String,
    pub end: String,
    pub title: String,
    pub code: String,
    pub color: ColorId,
    pub room: Option<String>,
    pub statuses: Vec<Status>,
    /// A quiet line under it ("Hanya di Edunex").
    pub note: Option<String>,
    /// An online class: its join button's name.
    pub join: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NeedRow {
    pub title: String,
    pub meta: Vec<String>,
    pub when: String,
    pub snooze: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangeRow {
    pub kind: String,
    pub code: String,
    pub color: ColorId,
    pub when: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pip {
    /// An absence used (muted; amber once the bar is full).
    Used,
    /// One still left (a ring).
    Left,
    /// Past the limit (red, after the limit line).
    Over,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CourseRow {
    pub code: String,
    pub name: String,
    pub color: ColorId,
    pub pips: Vec<Pip>,
    /// Every pip used and none left: the used ones go amber.
    pub full: bool,
    pub word: String,
    pub tone: Tone,
    pub said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Beranda {
    pub greeting: String,
    pub exam_week: Option<String>,
    pub exam_week_said: Option<String>,
    pub now_label: String,
    pub now: Option<NowCard>,
    pub today_title: String,
    pub today: Vec<DayRow>,
    pub tomorrow_title: String,
    pub tomorrow: Vec<DayRow>,
    pub needs_title: String,
    pub needs: Vec<NeedRow>,
    pub changes_title: String,
    pub changes_all: String,
    pub changes: Vec<ChangeRow>,
    pub changes_empty: Option<String>,
    pub courses_title: String,
    pub budget_label: String,
    pub courses: Vec<CourseRow>,
}

/// One snapshot, as the screens read it.
pub struct Data {
    snapshot: Snapshot,
    statuses: Value,
    pub now: i64,
}

impl Data {
    /// The demo's snapshot, straight from its file (the tests' and the pictures' data).
    pub fn load() -> Data {
        Data::from_snapshot(Snapshot::demo())
    }

    /// What the engine published (or the demo's data layer).
    pub fn from_snapshot(snapshot: Snapshot) -> Data {
        Data {
            statuses: Value::Array(snapshot.statuses.clone()),
            now: snapshot.now,
            snapshot,
        }
    }

    #[allow(dead_code)] // For the screens being built against it.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// A dataset's value as stored (`Null` when there's none yet).
    pub fn dataset(&self, name: &str) -> &Value {
        self.snapshot.dataset(name).unwrap_or(&NULL)
    }

    /// The Student's settings as the engine has them.
    #[allow(dead_code)] // For the screens being built against it.
    pub fn settings(&self) -> &Value {
        &self.snapshot.settings
    }

    fn derived(&self, key: &str) -> &Value {
        match &self.snapshot.derived {
            Some(derived) => &derived[key],
            None => &NULL,
        }
    }

    /// The catalog's words for `key` (`{name}` placeholders filled; `count` picks an English plural form).
    pub fn t(&self, lang: Lang, key: &str, vars: &[(&str, String)]) -> String {
        let entry = &STRINGS[key];
        let side = &entry[match lang {
            Lang::Id => "id",
            Lang::En => "en",
        }];
        let count = vars
            .iter()
            .find(|(name, _)| *name == "count")
            .and_then(|(_, value)| value.parse::<i64>().ok());
        let template = match side {
            Value::String(text) => text.as_str(),
            Value::Object(forms) => forms
                .get(if count == Some(1) { "one" } else { "other" })
                .and_then(Value::as_str)
                .unwrap_or_default(),
            _ => panic!("no string {key}"),
        };
        let mut text = template.to_string();
        for (name, value) in vars {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        text
    }

    fn course_color(&self, code: &str) -> ColorId {
        let id = self.derived("courseColors")[code].as_str().unwrap_or("");
        PALETTE.iter().copied().find(|c| *c == id).unwrap_or("cyan")
    }

    fn course_name(&self, code: &str) -> String {
        self.derived("termCourses")
            .as_array()
            .and_then(|all| all.iter().find(|c| c["code"] == code))
            .and_then(|c| c["name"].as_str())
            .unwrap_or(code)
            .to_string()
    }

    pub fn shell(&self, lang: Lang) -> Shell {
        let t = |key: &str| self.t(lang, key, &[]);
        let name = self.dataset("edunex.account")["name"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let initials: String = name
            .split_whitespace()
            .take(2)
            .filter_map(|word| word.chars().next())
            .collect();
        let courses = self
            .derived("termCourses")
            .as_array()
            .map(|all| {
                all.iter()
                    .map(|c| {
                        let code = c["code"].as_str().unwrap_or_default();
                        CourseItem {
                            code: code.to_string(),
                            name: c["name"].as_str().unwrap_or_default().to_string(),
                            color: self.course_color(code),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let statuses = self
            .statuses
            .as_array()
            .cloned()
            .unwrap_or_default();
        let status = |source: &str| {
            statuses
                .iter()
                .find(|s| s["source"] == source)
                .cloned()
                .unwrap_or(Value::Null)
        };
        let updated = |s: &Value| match s["updatedAt"].as_i64() {
            Some(at) => self.t(
                lang,
                "status.updated",
                &[("when", from_now(lang, at, self.now))],
            ),
            None => t("status.neverUpdated"),
        };
        let sources: Vec<SourceRow> = [(Source::Edunex, "edunex"), (Source::Six, "six")]
            .into_iter()
            .map(|(source, id)| {
                let s = status(id);
                let state = s["state"].as_str().unwrap_or("signed-out");
                let name = t(&format!("source.{id}"));
                SourceRow {
                    source,
                    state: match state {
                        "live" => t("status.live"),
                        "offline" => t("status.offline"),
                        "expired" => t("status.expired"),
                        _ => t("status.connecting"),
                    },
                    live: state == "live",
                    updated: updated(&s),
                    sign_in: self.t(lang, "action.signInTo", &[("source", name.clone())]),
                    name,
                }
            })
            .collect();
        // The top bar: the latest update of the signed-in sources, quiet while every one is live.
        let latest = ["edunex", "six"]
            .iter()
            .filter_map(|id| status(id)["updatedAt"].as_i64())
            .max();
        let status_text = match latest {
            Some(at) => self.t(
                lang,
                "status.updated",
                &[("when", from_now(lang, at, self.now))],
            ),
            None => t("status.neverUpdated"),
        };
        let needs = t("home.needs");
        let badge = |found: Option<(usize, bool)>| {
            let (value, warning) = found?;
            (value > 0).then(|| Badge {
                text: value.to_string(),
                warning,
                said: if warning {
                    format!(", {needs}")
                } else {
                    String::new()
                },
            })
        };
        let nav = SCREENS
            .iter()
            .map(|&screen| {
                let (key, icon, badge) = match screen {
                    Screen::Home => ("nav.home", Icon::Home, None),
                    Screen::Tasks => ("nav.tasks", Icon::ListChecks, badge(self.badge("tasks"))),
                    Screen::Schedule => ("nav.schedule", Icon::Calendar, None),
                    Screen::Presence => ("nav.presence", Icon::Hand, badge(self.badge("presence"))),
                    Screen::Grades => ("nav.grades", Icon::GraduationCap, None),
                    Screen::Plan => ("nav.plan", Icon::BookOpen, badge(self.badge("plan"))),
                };
                NavItem {
                    screen,
                    label: t(key),
                    icon,
                    badge,
                }
            })
            .collect();
        Shell {
            menu_label: t("nav.menu"),
            nav,
            courses_label: t("nav.courses"),
            course_colors_label: t("nav.courseColors"),
            courses,
            account_initials: initials,
            account_name: name,
            settings_label: t("nav.settings"),
            search_label: t("search.open"),
            alerts_label: t("alerts.title"),
            status_title: t("sync.title"),
            status_live: sources.iter().all(|s| s.live),
            status_text,
            sources,
            pdf_label: format!("{} {}", t("file.open"), PDF_NAME),
            theme_label: t("settings.theme"),
            language_label: t("settings.language"),
        }
    }

    /// The sidebar's counts (value, amber), as `src/app/shell/badges.ts` works them out (`derived.badges`).
    fn badge(&self, name: &str) -> Option<(usize, bool)> {
        let badge = &self.derived("badges")[name];
        let value = badge["value"].as_u64()? as usize;
        Some((value, badge["tone"] == "warning"))
    }

    pub fn beranda(&self, lang: Lang) -> Beranda {
        let t = |key: &str| self.t(lang, key, &[]);
        let now = self.now;
        let name = self.dataset("edunex.account")["name"]
            .as_str()
            .unwrap_or_default();
        let first = name.split_whitespace().next().unwrap_or_default();
        let greeting = format!("{}, {first}", greeting(self, lang, now));

        // The ITB calendar's next UTS or UAS within two weeks (src/app/screens/home.tsx, ExamWeek).
        let exam = self.dataset("itb.calendar")["events"]
            .as_array()
            .and_then(|events| {
                events
                    .iter()
                    .filter(|e| e["kind"] == "uts")
                    .filter_map(|e| e["start"].as_i64())
                    .find(|&start| start > now && start - now <= 14 * DAY)
            });
        let exam_week = exam.map(|start| {
            let days = day_offset(start, now).to_string();
            self.t(lang, "home.utsIn", &[("count", days)])
        });
        let exam_week_said = exam.map(|start| {
            let date = format!("{}, {}", weekday_long(lang, start), day_month(lang, start));
            self.t(lang, "home.utsStarts", &[("date", date)])
        });

        let card = self.derived("nowCard");
        let now_card = card.is_object().then(|| self.now_card(lang, card));
        let shown_session = card["class"]["session"]["id"].as_str().unwrap_or_default();

        let plan = self.derived("todayPlan");
        let mut today: Vec<(i64, DayRow)> = Vec::new();
        let mut tomorrow: Vec<(i64, DayRow)> = Vec::new();
        for facts in plan["classes"].as_array().into_iter().flatten() {
            if facts["session"]["id"] == shown_session {
                continue;
            }
            let start = facts["session"]["start"].as_i64().unwrap_or_default();
            today.push((start, self.class_row(lang, facts, 2)));
        }
        for item in plan["announced"].as_array().into_iter().flatten() {
            let code = item["code"].as_str().unwrap_or_default();
            let meeting = &item["meeting"];
            let start = meeting["start"].as_i64().unwrap_or_default();
            let end = meeting["end"].as_i64().unwrap_or_default();
            let row = DayRow {
                start: clock(start),
                end: clock(end),
                title: self.course_name(code),
                code: code.to_string(),
                color: self.course_color(code),
                room: None,
                statuses: Vec::new(),
                note: Some(t("home.today.notInSix")),
                join: (meeting["online"] == true).then(|| {
                    self.t(
                        lang,
                        "home.today.joinLabel",
                        &[("course", code.to_string())],
                    )
                }),
            };
            if wib_day(start) == wib_day(now) {
                today.push((start, row));
            } else {
                tomorrow.push((start, row));
            }
        }
        today.sort_by_key(|(start, _)| *start);
        tomorrow.sort_by_key(|(start, _)| *start);

        let needs = self
            .derived("needs")
            .as_array()
            .cloned()
            .unwrap_or_default();
        let needs = needs.iter().map(|need| self.need_row(lang, need)).collect();

        // What changed, less what the card and Hari ini already say (a class moved, a meeting only in Edunex).
        let above: Vec<String> = plan["announced"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|a| {
                format!(
                    "meeting:{}:{}",
                    a["code"].as_str().unwrap_or_default(),
                    a["meeting"]["start"]
                )
            })
            .chain(std::iter::once(format!("schedule.moved:{shown_session}:")))
            .collect();
        let all = self
            .derived("changes")
            .as_array()
            .cloned()
            .unwrap_or_default();
        let fresh: Vec<&Value> = all
            .iter()
            .filter(|c| {
                let id = c["id"].as_str().unwrap_or_default();
                !above
                    .iter()
                    .any(|prefix| id == prefix || id.starts_with(prefix.as_str()))
            })
            .collect();
        let changes: Vec<ChangeRow> = fresh
            .iter()
            .take(3)
            .map(|c| {
                let code = c["title"]["vars"]["course"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let at = c["at"].as_i64().unwrap_or_default();
                let key = c["title"]["key"].as_str().unwrap_or_default();
                let title = self.t(lang, key, &[("course", code.clone())]);
                ChangeRow {
                    kind: title.split(" · ").next().unwrap_or_default().to_string(),
                    color: self.course_color(&code),
                    code,
                    when: if day_offset(at, now) == 0 {
                        clock(at)
                    } else {
                        relative_day(self, lang, at, now)
                    },
                }
            })
            .collect();
        let changes_empty = changes.is_empty().then(|| {
            t(if all.is_empty() {
                "home.changes.none"
            } else {
                "home.changes.shown"
            })
        });

        let courses = self
            .derived("termCourses")
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let code = c["code"].as_str()?;
                Some(self.course_row(lang, code))
            })
            .collect();

        Beranda {
            greeting,
            exam_week,
            exam_week_said,
            now_label: t("home.now"),
            now: now_card,
            today_title: t("home.today"),
            today: today.into_iter().map(|(_, row)| row).collect(),
            tomorrow_title: t("time.tomorrow"),
            tomorrow: tomorrow.into_iter().map(|(_, row)| row).collect(),
            needs_title: t("home.needs"),
            needs,
            changes_title: t("home.changes"),
            changes_all: t("home.changes.all"),
            changes,
            changes_empty,
            courses_title: t("home.coursesThisTerm"),
            budget_label: t("presence.bar.label"),
            courses,
        }
    }

    /// A class's statuses, worst first, as Hari ini says them (`classStatuses` in home.tsx, the slice's cases).
    fn statuses(&self, lang: Lang, facts: &Value) -> Vec<Status> {
        let mut out = Vec::new();
        let status = |text: String, tone, icon| Status {
            text,
            tone,
            icon,
            explained: false,
        };
        if facts["state"] == "out" {
            let target = facts["health"]["target"].as_i64().unwrap_or(80).to_string();
            out.push(status(
                self.t(lang, "home.today.out", &[("target", target)]),
                Tone::Danger,
                Some(Icon::Target),
            ));
        }
        if facts["overlap"].is_object() {
            out.push(status(
                self.t(lang, "home.today.overlap", &[]),
                Tone::Warning,
                Some(Icon::Overlap),
            ));
        }
        if facts["state"] == "none" {
            out.push(status(
                self.t(lang, "home.today.mustAttend", &[]),
                Tone::Muted,
                Some(Icon::Hand),
            ));
        }
        let moved = &facts["moved"];
        if moved.is_object() {
            let start = facts["session"]["start"].as_i64();
            let end = facts["session"]["end"].as_i64();
            if moved["usualStart"].as_i64() != start || moved["usualEnd"].as_i64() != end {
                out.push(Status {
                    text: self.t(lang, "home.today.changed", &[]),
                    tone: Tone::Muted,
                    icon: None,
                    explained: true,
                });
            }
        }
        out
    }

    fn class_row(&self, lang: Lang, facts: &Value, most: usize) -> DayRow {
        let session = &facts["session"];
        let code = session["courseCode"].as_str().unwrap_or_default();
        let mut statuses = self.statuses(lang, facts);
        statuses.truncate(most);
        DayRow {
            start: clock(session["start"].as_i64().unwrap_or_default()),
            end: clock(session["end"].as_i64().unwrap_or_default()),
            title: self.course_name(code),
            code: code.to_string(),
            color: self.course_color(code),
            room: session["room"].as_str().map(str::to_string),
            statuses,
            note: None,
            join: None,
        }
    }

    fn now_card(&self, lang: Lang, card: &Value) -> NowCard {
        let facts = &card["class"];
        let session = &facts["session"];
        let code = session["courseCode"].as_str().unwrap_or_default();
        let live = card["state"] == "live";
        let mut steps = Vec::new();
        let check_in = &self.dataset("six.checkIn")[session["id"].as_str().unwrap_or_default()];
        if check_in.is_object() {
            let open = check_in["state"] == "open";
            steps.push(Step {
                source: Source::Six,
                label: self.t(lang, "home.now.sixStep", &[]),
                status: self.t(lang, "home.now.sixWaiting", &[]),
                left: None,
                button: self.t(lang, "home.now.openSix", &[]),
                button_label: self.t(lang, "home.now.openSix", &[]),
                primary: open,
            });
        }
        let presence = &card["presence"];
        if presence.is_object() {
            let opens = presence["session"]["opensAt"].as_i64().unwrap_or_default();
            let closes = presence["session"]["closesAt"].as_i64().unwrap_or_default();
            let left =
                ((closes - self.now) as f32 / (closes - opens).max(1) as f32).clamp(0.0, 1.0);
            steps.push(Step {
                source: Source::Edunex,
                label: self.t(lang, "home.now.edunexStep", &[]),
                status: self.t(
                    lang,
                    "home.need.presence.closes",
                    &[("time", clock(closes))],
                ),
                left: Some(left),
                button: self.t(lang, "presence.open.record", &[]),
                button_label: self.t(
                    lang,
                    "home.now.recordLabel",
                    &[("course", code.to_string())],
                ),
                primary: check_in["state"] != "open",
            });
        }
        NowCard {
            start: clock(session["start"].as_i64().unwrap_or_default()),
            end: clock(session["end"].as_i64().unwrap_or_default()),
            live,
            eyebrow: self.t(lang, "home.now.live", &[]),
            title: self.course_name(code),
            code: code.to_string(),
            color: self.course_color(code),
            room: session["room"].as_str().map(str::to_string),
            statuses: self.statuses(lang, facts),
            steps,
        }
    }

    fn need_row(&self, lang: Lang, need: &Value) -> NeedRow {
        let code = need["course"].as_str().unwrap_or_default();
        let at = need["at"].as_i64().unwrap_or_default();
        let kind = need["exam"]["kind"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let sitting = &need["sitting"];
        let mut meta = vec![
            format!("{}, {}", weekday_short(lang, at), day_month(lang, at)),
            clock(sitting["start"].as_i64().unwrap_or(at)),
        ];
        if let Some(room) = sitting["room"].as_str() {
            meta.push(room.to_string());
        }
        NeedRow {
            title: self.t(
                lang,
                "home.need.exam",
                &[("kind", kind), ("course", self.course_name(code))],
            ),
            meta,
            when: from_now(lang, at, self.now),
            snooze: self.t(lang, "snooze.action", &[]),
        }
    }

    fn course_row(&self, lang: Lang, code: &str) -> CourseRow {
        let health = &self.derived("health")[code];
        let attended = health["attended"].as_i64().unwrap_or_default();
        let held = health["held"].as_i64().unwrap_or_default();
        let left = health["absencesLeft"].as_i64().unwrap_or_default();
        let target = health["target"].as_f64().unwrap_or(80.0);
        let missed = held - attended;
        // `absenceBudget` in src/core/attendance.ts.
        let (allowed, used, left, over) = if health["state"] == "out" {
            let remaining = health["left"]["upcoming"].as_array().map_or(0, Vec::len) as i64;
            let allowed = (allowed_absences(attended, held, remaining, target) + missed).max(0);
            (allowed, missed.min(allowed), 0, (missed - allowed).max(0))
        } else {
            (missed + left, missed, left, 0)
        };
        let mut pips = vec![Pip::Used; used as usize];
        pips.extend(vec![Pip::Left; left as usize]);
        pips.extend(vec![Pip::Over; over as usize]);
        let n = |v: i64| v.to_string();
        let (word, tone, said) = if over > 0 {
            (
                self.t(lang, "presence.bar.over", &[("count", n(over))]),
                Tone::Danger,
                self.t(
                    lang,
                    "presence.bar.a11yOver",
                    &[
                        ("allowed", n(allowed)),
                        ("used", n(used)),
                        ("over", n(over)),
                    ],
                ),
            )
        } else if left == 0 {
            (
                self.t(lang, "presence.bar.noneLeft", &[]),
                Tone::Warning,
                self.t(lang, "presence.bar.a11yFull", &[("allowed", n(allowed))]),
            )
        } else {
            (
                self.t(lang, "presence.bar.left", &[("count", n(left))]),
                Tone::Plain,
                self.t(
                    lang,
                    "presence.bar.a11y",
                    &[
                        ("allowed", n(allowed)),
                        ("used", n(used)),
                        ("left", n(left)),
                    ],
                ),
            )
        };
        CourseRow {
            code: code.to_string(),
            name: self.course_name(code),
            color: self.course_color(code),
            full: left == 0,
            pips,
            word,
            tone,
            said,
        }
    }
}

pub const PALETTE: [&str; 10] = [
    "cyan", "indigo", "berry", "blue", "orchid", "magenta", "purple", "pink", "plum", "lavender",
];

/// The sample PDF each slice opens in its own window (made-up text, generated into the crate's test data).
pub const PDF_NAME: &str = "bakeoff-sample.pdf";

/// ⌊a + r − t·(h + r)⌋ (`allowedAbsences` in src/core/attendance.ts).
fn allowed_absences(attended: i64, held: i64, remaining: i64, target: f64) -> i64 {
    (attended as f64 + remaining as f64 - target / 100.0 * (held + remaining) as f64 + 1e-9).floor()
        as i64
}

/// Days since 1970-01-01 in WIB.
fn wib_day(ms: i64) -> i64 {
    (ms + WIB).div_euclid(DAY)
}

fn day_offset(when: i64, now: i64) -> i64 {
    wib_day(when) - wib_day(now)
}

/// (year, month 1–12, day) from days since the epoch (Howard Hinnant's civil_from_days).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// "08:00" on the WIB clock.
pub fn clock(ms: i64) -> String {
    let minutes = (ms + WIB).rem_euclid(DAY) / MINUTE;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn weekday_index(ms: i64) -> usize {
    // 1970-01-01 was a Thursday.
    ((wib_day(ms) + 4).rem_euclid(7)) as usize
}

fn weekday_short(lang: Lang, ms: i64) -> &'static str {
    const ID: [&str; 7] = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"];
    const EN: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    match lang {
        Lang::Id => ID[weekday_index(ms)],
        Lang::En => EN[weekday_index(ms)],
    }
}

fn weekday_long(lang: Lang, ms: i64) -> &'static str {
    const ID: [&str; 7] = [
        "Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu",
    ];
    const EN: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    match lang {
        Lang::Id => ID[weekday_index(ms)],
        Lang::En => EN[weekday_index(ms)],
    }
}

/// "15 Okt" / "15 Oct".
fn day_month(lang: Lang, ms: i64) -> String {
    const ID: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ];
    const EN: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (_, month, day) = civil(wib_day(ms));
    let name = match lang {
        Lang::Id => ID[month as usize - 1],
        Lang::En => EN[month as usize - 1],
    };
    format!("{day} {name}")
}

fn relative_day(data: &Data, lang: Lang, ms: i64, now: i64) -> String {
    match day_offset(ms, now) {
        0 => data.t(lang, "time.today", &[]),
        1 => data.t(lang, "time.tomorrow", &[]),
        _ => format!("{}, {}", weekday_short(lang, ms), day_month(lang, ms)),
    }
}

fn greeting(data: &Data, lang: Lang, now: i64) -> String {
    let hour = (now + WIB).rem_euclid(DAY) / HOUR;
    let key = match (lang, hour) {
        (Lang::Id, h) if h < 11 => "morning",
        (Lang::Id, h) if h < 15 => "midday",
        (Lang::Id, h) if h < 18 => "afternoon",
        (Lang::En, h) if h < 12 => "morning",
        (_, h) if h < 18 => "afternoon",
        _ => "evening",
    };
    data.t(lang, &format!("time.greeting.{key}"), &[])
}

/// Intl.RelativeTimeFormat's words ("baru saja", "dalam 7 hari", "5 minutes ago"), as `fromNow` in src/core/format.ts.
pub fn from_now(lang: Lang, when: i64, now: i64) -> String {
    let diff = when - now;
    if diff.abs() < MINUTE {
        return match lang {
            Lang::Id => "baru saja",
            Lang::En => "just now",
        }
        .to_string();
    }
    let (n, unit) = if diff.abs() < HOUR {
        ((diff as f64 / MINUTE as f64).round() as i64, 0)
    } else if diff.abs() < DAY {
        ((diff as f64 / HOUR as f64).round() as i64, 1)
    } else {
        (day_offset(when, now), 2)
    };
    let count = n.abs();
    match lang {
        Lang::Id => {
            let word = ["menit", "jam", "hari"][unit];
            if n > 0 {
                format!("dalam {count} {word}")
            } else {
                format!("{count} {word} yang lalu")
            }
        }
        Lang::En => {
            let word = ["minute", "hour", "day"][unit];
            let s = if count == 1 { "" } else { "s" };
            if n > 0 {
                format!("in {count} {word}{s}")
            } else {
                format!("{count} {word}{s} ago")
            }
        }
    }
}

/// What every row and card says to a screen reader, keyed for the scripted checks.
pub fn row_label(parts: &[&str]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Electron's own words for the same snapshot (the demo's Beranda, read off its window).

    #[test]
    fn the_shell_says_what_electron_says() {
        let data = Data::load();
        let shell = data.shell(Lang::Id);
        let labels: Vec<_> = shell.nav.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Beranda",
                "Tugas & Ujian",
                "Jadwal",
                "Presensi",
                "Nilai",
                "Rencana studi"
            ]
        );
        let badges: Vec<_> = shell
            .nav
            .iter()
            .map(|n| n.badge.as_ref().map(|b| (b.text.as_str(), b.warning)))
            .collect();
        assert_eq!(
            badges,
            [
                None,
                Some(("7", false)),
                None,
                Some(("1", true)),
                None,
                Some(("1", false))
            ]
        );
        // 85 s after the last read; Electron's picture was taken nearer to it ("baru saja").
        assert_eq!(shell.status_text, "Diperbarui 1 menit yang lalu");
        assert_eq!(shell.account_initials, "DP");
        let colors: Vec<_> = shell
            .courses
            .iter()
            .map(|c| (c.code.as_str(), c.color))
            .collect();
        assert_eq!(
            colors,
            [
                ("DK4073", "blue"),
                ("II4091", "purple"),
                ("KU5014", "cyan"),
                ("PL3002", "indigo"),
                ("PL3032", "pink")
            ]
        );
    }

    #[test]
    fn beranda_says_what_electron_says_in_indonesian() {
        let data = Data::load();
        let b = data.beranda(Lang::Id);
        assert_eq!(b.greeting, "Selamat pagi, Dimas");
        assert_eq!(b.exam_week.as_deref(), Some("UTS 4 hari lagi"));
        let card = b.now.expect("a class is on");
        assert_eq!((card.start.as_str(), card.end.as_str()), ("08:00", "10:00"));
        assert_eq!(card.eyebrow, "Sedang berlangsung");
        assert_eq!(card.title, "Ekonomi dan Inovasi dalam Perencanaan");
        assert_eq!(card.room.as_deref(), Some("R.SG PWK LT.6"));
        assert_eq!(card.statuses[0].text, "Jam berubah");
        let steps: Vec<_> = card
            .steps
            .iter()
            .map(|s| {
                (
                    s.label.as_str(),
                    s.status.as_str(),
                    s.button.as_str(),
                    s.primary,
                )
            })
            .collect();
        assert_eq!(
            steps,
            [
                ("Tandai Hadir", "belum muncul", "Buka di SIX", false),
                ("Isi Presensi", "tutup 09:30", "Catat di Edunex", true)
            ]
        );
        let today: Vec<_> = b
            .today
            .iter()
            .map(|r| {
                (
                    r.start.as_str(),
                    r.code.as_str(),
                    r.statuses
                        .iter()
                        .map(|s| s.text.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect();
        assert_eq!(
            today,
            [
                ("11:00", "DK4073", vec!["Wajib hadir"]),
                ("15:00", "PL3032", vec!["Bentrok", "Wajib hadir"]),
                ("16:00", "KU5014", vec!["Tak bisa capai 80%", "Bentrok"])
            ]
        );
        assert_eq!(b.tomorrow_title, "Besok");
        assert_eq!(b.tomorrow[0].note.as_deref(), Some("Hanya di Edunex"));
        assert_eq!(b.needs[0].title, "UTS Komunikasi Pemasaran");
        assert_eq!(b.needs[0].meta, ["Kam, 15 Okt", "11:00", "TVST C"]);
        assert_eq!(b.needs[0].when, "dalam 7 hari");
        let changes: Vec<_> = b
            .changes
            .iter()
            .map(|c| (c.kind.as_str(), c.code.as_str(), c.when.as_str()))
            .collect();
        assert_eq!(changes, [("Materi baru", "II4091", "Sen, 5 Okt")]);
        let words: Vec<_> = b.courses.iter().map(|c| c.word.as_str()).collect();
        assert_eq!(
            words,
            ["habis", "sisa 2×", "lewat batas 1×", "sisa 1×", "habis"]
        );
        assert_eq!(
            b.courses[2].pips,
            [Pip::Used, Pip::Used, Pip::Used, Pip::Over]
        );
    }

    #[test]
    fn beranda_says_what_electron_says_in_english() {
        let data = Data::load();
        let b = data.beranda(Lang::En);
        assert_eq!(b.greeting, "Good morning, Dimas");
        assert_eq!(b.exam_week.as_deref(), Some("UTS in 4 days"));
        assert_eq!(b.needs[0].title, "Komunikasi Pemasaran UTS");
        assert_eq!(b.needs[0].meta[0], "Thu, 15 Oct");
        assert_eq!(b.needs[0].when, "in 7 days");
        assert_eq!(b.today[2].statuses[0].text, "Can't reach 80%");
        assert_eq!(b.changes[0].when, "Mon, 5 Oct");
        let words: Vec<_> = b.courses.iter().map(|c| c.word.as_str()).collect();
        assert_eq!(
            words,
            [
                "none left",
                "2 left",
                "1 over the limit",
                "1 left",
                "none left"
            ]
        );
        assert_eq!(data.shell(Lang::En).status_text, "Updated 1 minute ago");
    }
}
