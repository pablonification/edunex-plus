//! What the screens read from one snapshot (`Data`), and the shell's view model (the sidebar, the top bar, the data
//! status).
//!
//! `Data` holds a [`Snapshot`] (`data.rs`): the datasets, statuses and settings the engine published, or the demo's
//! (`scripts/rust/demo-snapshot.json`). Beranda's reasoning (what's on now, the day's plan, what needs the Student,
//! what changed, each course's attendance health, the term's courses and their colors, the sidebar's counts) is
//! worked out by `crates/core` from those datasets and the moment ([`Data::home`]), once per snapshot, as the
//! window does in `src/app/home-world.ts`. Words come from `src/core/strings` by way of `crates/core`.

use edunex_core::course_colors::{picked_color, resolve_course_colors, with_legacy};
use edunex_core::dates::Zone;
use edunex_core::format::Format;
use edunex_core::home_world::{self, Badges, Datasets};
use edunex_core::models::{Alert, AlertHistory, CourseColors, SourceStatus};
use edunex_core::needs::{self, HomeContext, Need, NeedsRange, NowCard, TodayPlan};
use edunex_core::strings::{Var, translate};
use edunex_core::term_courses::TermCourse;
use edunex_desktop::data::Snapshot;
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::BTreeMap;

pub const SNAPSHOT: &str = edunex_desktop::data::DEMO;

static NULL: Value = Value::Null;

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// ITB keeps Western Indonesian Time all year.
const WIB: i64 = 7 * HOUR;

/// Bahasa Indonesia or English: the core's.
pub use edunex_core::Lang;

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

/// Beranda's reasoning from one snapshot, by `crates/core` (`src/core/needs.ts` and friends).
pub struct Home {
    /// This term's courses, once they're known (`snapshotTermCourses`).
    pub courses: Option<Vec<TermCourse>>,
    /// Each course's color id (`resolveCourseColors`, the previous version's colors when nothing is saved).
    pub colors: BTreeMap<String, &'static str>,
    saved_colors: Option<CourseColors>,
    /// Everything Beranda reasons from, worked out once (None until the term's courses are known).
    pub context: Option<HomeContext>,
    pub card: Option<NowCard>,
    pub plan: Option<TodayPlan>,
    /// "Perlu perhatianmu", ranked (`attention`).
    pub needs: Vec<Need>,
    /// "Hari ini"'s deadlines as items (`dueItems`).
    pub due: Vec<Need>,
    pub range: Option<NeedsRange>,
    /// The last week's changes, newest first (`recentChanges` with the alert history).
    pub changes: Vec<Alert>,
    pub badges: Badges,
}

/// One snapshot, as the screens read it.
pub struct Data {
    snapshot: Snapshot,
    statuses: Value,
    pub now: i64,
    /// This computer's clock, for the words of times and days.
    pub zone: Zone,
    home: OnceCell<Home>,
}

impl Data {
    /// The demo's snapshot, straight from its file (the tests' and the pictures' data), on WIB's clock.
    pub fn load() -> Data {
        Data::with_zone(Snapshot::demo(), Zone::wib())
    }

    /// What the engine published (or the demo's data layer), on this computer's clock.
    pub fn from_snapshot(snapshot: Snapshot) -> Data {
        Data::with_zone(snapshot, local_zone())
    }

    pub fn with_zone(snapshot: Snapshot, zone: Zone) -> Data {
        Data {
            statuses: Value::Array(snapshot.statuses.clone()),
            now: snapshot.now,
            snapshot,
            zone,
            home: OnceCell::new(),
        }
    }

    /// The same data at another moment (tests, and the screens' "a minute later").
    pub fn at(&self, now: i64) -> Data {
        let mut snapshot = self.snapshot.clone();
        snapshot.now = now;
        Data::with_zone(snapshot, self.zone.clone())
    }

    #[allow(dead_code)] // For the screens being built against it.
    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    /// A dataset's value as stored (`Null` when there's none yet).
    pub fn dataset(&self, name: &str) -> &Value {
        self.snapshot.dataset(name).unwrap_or(&NULL)
    }

    /// A dataset as its model; None when missing or not of that shape.
    pub fn typed<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        self.snapshot
            .dataset(name)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    /// The Student's settings as the engine has them.
    #[allow(dead_code)] // For the screens being built against it.
    pub fn settings(&self) -> &Value {
        &self.snapshot.settings
    }

    /// Each source's status as its model.
    pub fn statuses(&self) -> Vec<SourceStatus> {
        self.snapshot
            .statuses
            .iter()
            .filter_map(|s| serde_json::from_value(s.clone()).ok())
            .collect()
    }

    /// A source's state ("live", "offline", "signed-out"…), signed out when it has no status yet.
    pub fn source_state(&self, source: &str) -> String {
        self.snapshot
            .statuses
            .iter()
            .find(|s| s["source"] == source)
            .and_then(|s| s["state"].as_str())
            .unwrap_or("signed-out")
            .to_string()
    }

    /// The words of times and days in `lang`, at this snapshot's moment, on this computer's clock.
    pub fn format(&self, lang: Lang) -> Format {
        let zone = self.zone.clone();
        Format::new(lang, self.now as f64, move |ms| zone.offset(ms))
    }

    /// Beranda's reasoning, worked out on first use.
    pub fn home(&self) -> &Home {
        self.home.get_or_init(|| self.reason())
    }

    fn reason(&self) -> Home {
        let statuses = self.statuses();
        let lookup = |name: &str| self.snapshot.dataset(name);
        let data = Datasets {
            value: &lookup,
            statuses: &statuses,
            settings: &self.snapshot.settings,
            six_courses_read_at: 0.0,
        };
        let now = self.now as f64;
        let courses = home_world::snapshot_term_courses(&data);
        let codes: Vec<String> = courses.iter().flatten().map(|c| c.code.clone()).collect();
        let saved_colors: Option<CourseColors> = self.typed("local.courseColors");
        let colors =
            resolve_course_colors(&codes, Some(&with_legacy(&codes, saved_colors.as_ref())))
                .colors
                .into_iter()
                .map(|(code, c)| (code, c.id))
                .collect();
        let context =
            home_world::snapshot_home_world(&data, now, self.zone.clone()).map(needs::home_context);
        let badges = home_world::badges(&data, now);
        let mut home = Home {
            courses,
            colors,
            saved_colors,
            context: None,
            card: None,
            plan: None,
            needs: Vec::new(),
            due: Vec::new(),
            range: None,
            changes: Vec::new(),
            badges,
        };
        if let Some(context) = context {
            let card = needs::now_card(&context);
            let plan = needs::today_plan(&context);
            home.needs = needs::attention(&context, card.as_ref(), &plan);
            home.due = needs::due_items(&context, &plan);
            home.range = Some(needs::needs_range(&context));
            let history: Vec<Alert> = self
                .typed::<AlertHistory>("app.alerts")
                .map(|h| h.items)
                .unwrap_or_default();
            home.changes = needs::recent_changes(&context, &history);
            home.card = card;
            home.plan = Some(plan);
            home.context = Some(context);
        }
        home
    }

    /// This term's courses (empty until they're known).
    pub fn term_courses(&self) -> &[TermCourse] {
        self.home().courses.as_deref().unwrap_or(&[])
    }

    /// The catalog's words for `key` (`{name}` placeholders filled; `count` picks an English plural form).
    pub fn t(&self, lang: Lang, key: &str, vars: &[(&str, String)]) -> String {
        let vars: Vec<(&str, Var)> = vars
            .iter()
            .map(|(k, v)| (*k, Var::Str(v.clone())))
            .collect();
        translate(lang, key, &vars)
    }

    /// A course's color wherever its code shows: this term's, else the Student's pick for it, else None (an outline).
    pub fn course_color_of(&self, code: &str) -> Option<ColorId> {
        let home = self.home();
        home.colors
            .get(code)
            .copied()
            .or_else(|| picked_color(code, home.saved_colors.as_ref()))
    }

    /// A course's color, the palette's first when it has none.
    pub fn course_color(&self, code: &str) -> ColorId {
        self.course_color_of(code).unwrap_or("cyan")
    }

    /// A course's one name (SIX's or ITB's), else `fallback`, else its code.
    pub fn course_name(&self, code: &str) -> String {
        self.term_courses()
            .iter()
            .find(|c| c.code == code)
            .map_or_else(|| code.to_string(), |c| c.name.clone())
    }

    pub fn shell(&self, lang: Lang) -> Shell {
        let t = |key: &str| self.t(lang, key, &[]);
        let name = self.dataset("edunex.account")["name"]
            .as_str()
            .or_else(|| self.dataset("six.student")["name"].as_str())
            .unwrap_or_default()
            .to_string();
        let initials: String = name
            .split_whitespace()
            .take(2)
            .filter_map(|word| word.chars().next())
            .collect();
        let courses = self
            .term_courses()
            .iter()
            .map(|c| CourseItem {
                code: c.code.clone(),
                name: c.name.clone(),
                color: self.course_color(&c.code),
            })
            .collect();
        let statuses = self.statuses.as_array().cloned().unwrap_or_default();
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
        let counts = self.home().badges;
        let badge = |found: Option<home_world::Badge>| {
            let home_world::Badge { value, warning } = found?;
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
                    Screen::Tasks => ("nav.tasks", Icon::ListChecks, badge(counts.tasks)),
                    Screen::Schedule => ("nav.schedule", Icon::Calendar, None),
                    Screen::Presence => ("nav.presence", Icon::Hand, badge(counts.presence)),
                    Screen::Grades => ("nav.grades", Icon::GraduationCap, None),
                    Screen::Plan => ("nav.plan", Icon::BookOpen, badge(counts.plan)),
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
}

#[allow(dead_code)] // The palette by name, for the screens being built against it.
pub const PALETTE: [&str; 10] = [
    "cyan", "indigo", "berry", "blue", "orchid", "magenta", "purple", "pink", "plum", "lavender",
];

/// The sample PDF each slice opens in its own window (made-up text, generated into the crate's test data).
pub const PDF_NAME: &str = "bakeoff-sample.pdf";

/// Days since 1970-01-01 in WIB.
fn wib_day(ms: i64) -> i64 {
    (ms + WIB).div_euclid(DAY)
}

fn day_offset(when: i64, now: i64) -> i64 {
    wib_day(when) - wib_day(now)
}

/// "08:00" on the WIB clock.
#[allow(dead_code)] // For the screens being built against it.
pub fn clock(ms: i64) -> String {
    let minutes = (ms + WIB).rem_euclid(DAY) / MINUTE;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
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
}

/// This computer's offset from UTC at a moment (the OS's time zone rules, as JavaScript reads them); WIB where they
/// can't be read.
pub fn local_zone() -> Zone {
    Zone::new(|at| offset_at(at).unwrap_or(WIB as f64))
}

#[cfg(unix)]
fn offset_at(at: f64) -> Option<f64> {
    let seconds = (at / 1000.0).floor() as libc::time_t;
    // SAFETY: localtime_r writes only into `tm`, which lives on this stack frame.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let done = unsafe { libc::localtime_r(&seconds, &mut tm) };
    (!done.is_null()).then_some(tm.tm_gmtoff as f64 * 1000.0)
}

#[cfg(not(unix))]
fn offset_at(_at: f64) -> Option<f64> {
    None
}
