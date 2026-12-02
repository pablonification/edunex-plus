//! The shell around the screens (src/app/shell/**): the sidebar and top bar (back link, highlight, status), the
//! status panel and banner, the bell, quick search, Settings, "Laporkan masalah", the sign-in and the first
//! run. Each part's words and states are worked out in its module, toolkit-free and tested; this file keeps
//! what the window has open, puts it all on `ShellPage` (`ui/shell/page.slint`) and carries out what the
//! Student does there through the engine.

pub mod alerts;
pub mod capture;
pub mod icons;
pub mod licences;
pub mod nav;
pub mod report;
pub mod search;
pub mod settings;
pub mod signin;
pub mod status;
pub mod welcome;
pub mod window;
pub mod world;

use crate::ui::{course_color, model};
use crate::vm::{self, Lang};
use crate::{
    AlertGroupData, AlertRowData, AppWindow, LicenceData, PreviewCourseData, ProblemData, Route,
    SearchGroupData, SearchRowData, SettingChipData, SettingGroupData, SettingRowData, ShellPage,
    SourceRowData, Theme, WayData,
};
use capture::System;
use edunex_core::models::{ProblemReport, ReportAbout, ReportAboutSource, SourceId, SourceState};
use edunex_desktop::data::Snapshot;
use edunex_engine::Engine;
use edunex_engine::engine::wiring::Wiring;
use serde_json::Value;
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use world::{ShellWorld, Words};

/// What the window has open and what's going on that the snapshot doesn't say.
#[derive(Default)]
struct State {
    snapshot: Option<Snapshot>,
    lang: Option<Lang>,
    live: status::Live,
    banner_closed: Option<String>,
    /// What counted as read when the bell was opened.
    alerts_read_at: f64,
    alert_targets: Vec<Vec<(String, String, String)>>,
    search_index: Option<search::Index>,
    search_targets: Vec<search::Target>,
    search_keys: Vec<String>,
    recent: Vec<String>,
    settings: settings::SettingsState,
    setting_groups: Vec<settings::Group>,
    /// What the confirm box does once confirmed.
    confirming: Option<settings::Action>,
    report: Option<ProblemReport>,
    report_about: Option<ReportAbout>,
    sign_in: signin::Coordinator,
    window: Option<window::SignInWindow>,
    welcome_step: Option<welcome::Step>,
    six_asked: bool,
}

/// Redraws everything in a language (main's `show`), and sets the theme.
type Appearance = dyn Fn(&AppWindow, Option<Lang>, Option<bool>);

/// The engine the shell acts through (none while the data layer couldn't start).
struct Engines {
    engine: Option<Engine>,
    wiring: Option<Arc<Wiring>>,
    demo: bool,
    /// Redraws everything in a language (main's `show`), and sets the theme.
    appearance: Box<Appearance>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static ENGINES: RefCell<Option<Rc<Engines>>> = const { RefCell::new(None) };
    static TOAST: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

fn engines() -> Option<Rc<Engines>> {
    ENGINES.with(|e| e.borrow().clone())
}

fn lang() -> Lang {
    with(|s| s.lang).unwrap_or(Lang::Id)
}

fn world() -> ShellWorld {
    with(|s| s.snapshot.clone())
        .map(|s| ShellWorld::from_snapshot(&s))
        .unwrap_or_else(|| ShellWorld::from_snapshot(&Snapshot::demo()))
}

fn snapshot() -> Snapshot {
    with(|s| s.snapshot.clone()).unwrap_or_else(Snapshot::demo)
}

fn words() -> Words {
    Words::new(lang(), world().now)
}

fn s(text: impl AsRef<str>) -> SharedString {
    text.as_ref().into()
}

/// Hands the shell the engine it acts through. `appearance` redraws in a language and sets the theme.
pub fn attach(
    window: &AppWindow,
    engine: Option<Engine>,
    wiring: Option<Arc<Wiring>>,
    demo: bool,
    appearance: impl Fn(&AppWindow, Option<Lang>, Option<bool>) + 'static,
) {
    ENGINES.with(|e| {
        *e.borrow_mut() = Some(Rc::new(Engines {
            engine,
            wiring,
            demo,
            appearance: Box::new(appearance),
        }))
    });
    wire(window);
    // Nobody signed in: the welcome screen first (src/app/app.tsx `nobodyIn`).
    if world().nobody_in() {
        with(|s| s.welcome_step = Some(welcome::Step::Hello));
    }
    if let Ok(step) = std::env::var("EDUNEX_WELCOME") {
        with(|s| {
            s.welcome_step = match step.as_str() {
                "connect" => Some(welcome::Step::Connect),
                "reading" => Some(welcome::Step::Reading),
                _ => Some(welcome::Step::Hello),
            }
        });
    }
    open_from_env(window);
    render(window);
}

/// Puts the shell on the window for a snapshot, in `lang` (main's `show`).
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    with(|s| {
        s.snapshot = Some(data.snapshot().clone());
        s.lang = Some(lang);
        s.search_index = None;
    });
    render(window);
}

/// Every word and state the shell draws.
pub fn render(window: &AppWindow) {
    let world = world();
    let w = words();
    let page = window.global::<ShellPage>();
    let live = with(|s| s.live.clone());

    // The sidebar's Student.
    let (name, line) = match (&world.account, &world.student) {
        (Some(a), _) => (world::display_name(&a.name), w.t("nav.settings")),
        (None, Some(st)) => (w.t("nav.settings"), st.nim.clone()),
        _ => (w.t("nav.settings"), String::new()),
    };
    window.set_account_name(s(&name));
    window.set_account_line(s(&line));
    window.set_account_initials(s(world
        .account
        .as_ref()
        .map(|a| world::initials(&a.name))
        .unwrap_or_default()));
    page.set_update_dot(world.update.is_some());
    page.set_update_said(s(w.t("update.available")));
    page.set_nav_settings_tip(s("Ctrl+,"));

    // The top bar: the back link, search, the bell, the status.
    let route = window.global::<Route>();
    let screen = route.get_screen().to_string();
    window.set_active_course(if screen == "course" {
        route.get_key()
    } else {
        SharedString::new()
    });
    window.set_selected(nav::highlighted(&screen));
    let previous = crate::route::previous();
    match nav::back_link(&screen, previous.as_ref(), &w) {
        Some((label, said)) => {
            page.set_back_shown(true);
            page.set_back_label(s(label));
            page.set_back_said(s(said));
            page.set_back_tip(s(world::facts(&[&w.t("action.back"), "Ctrl+["])));
        }
        None => page.set_back_shown(false),
    }
    page.set_search_label(s(w.t("search.open")));
    page.set_search_key(s("Ctrl+K"));
    let bell = alerts::bell(&world, &w);
    page.set_bell_label(s(bell.label));
    page.set_bell_badge(s(bell.badge));
    let top = status::top(&world, &live, &w);
    page.set_status_title(s(w.t("sync.title")));
    page.set_status_text(s(&top.text));
    page.set_status_said(s(&top.said));
    page.set_status_mark(top.mark.index());
    page.set_status_tint(match top.tint {
        status::Tint::Quiet => 0,
        status::Tint::Warning => 1,
        status::Tint::Danger => 2,
    });

    // The status panel.
    let panel = status::panel(&world, &live, &w);
    page.set_sources(model(
        panel
            .rows
            .iter()
            .map(|r| SourceRowData {
                source: match r.source {
                    SourceId::Edunex => 0,
                    SourceId::Six => 1,
                    SourceId::Itb => 2,
                },
                name: s(&r.name),
                word: s(&r.word),
                word_tone: r.word_tone,
                line: s(&r.line),
                mark: r.mark.index(),
                fix: match r.fix {
                    status::Fix::None => 0,
                    status::Fix::SignIn { .. } => 1,
                    status::Fix::SignOut => 2,
                    status::Fix::OpenSource => 3,
                    status::Fix::TryAgain => 4,
                },
                fix_label: s(&r.fix_label),
                fix_primary: r.fix_primary,
                busy: r.busy,
                report: r.report,
            })
            .collect(),
    ));
    page.set_refresh_label(s(panel.refresh_label));
    page.set_refresh_busy(panel.refresh_busy);
    page.set_refresh_enabled(panel.refresh_enabled);
    page.set_report_label(s(w.t("report.open")));
    page.set_try_again_label(s(w.t("action.tryAgain")));
    page.set_close_label(s(w.t("action.close")));
    page.set_cancel_label(s(w.t("action.cancel")));

    // The banner.
    let closed = with(|s| s.banner_closed.clone());
    match status::banner(&world, &live, &w, closed.as_deref()) {
        Some(b) => {
            page.set_banner_shown(true);
            page.set_banner_tone(b.tone);
            page.set_banner_icon(b.icon);
            page.set_banner_title(s(b.title));
            page.set_banner_detail(s(b.detail));
            page.set_banner_fix(s(b.fix_label));
            page.set_banner_fix_primary(!matches!(b.fix, status::Fix::TryAgain));
            page.set_banner_try_again(b.try_again);
            page.set_banner_report(b.report);
            page.set_banner_closable(b.closable);
        }
        None => page.set_banner_shown(false),
    }

    render_alerts(window, &world, &w);
    if page.get_search_open() {
        render_search(window);
    }
    render_settings(window, &world, &live, &w);
    render_report(window, &w);
    render_welcome(window, &world, &live, &w);
}

fn render_alerts(window: &AppWindow, world: &ShellWorld, w: &Words) {
    let page = window.global::<ShellPage>();
    let read_at = with(|s| s.alerts_read_at);
    let panel = alerts::panel(world, w, read_at);
    let feed = alerts::feed(world);
    let mut targets = Vec::new();
    let groups: Vec<AlertGroupData> = panel
        .groups
        .iter()
        .map(|g| {
            targets.push(
                g.rows
                    .iter()
                    .map(|r| {
                        feed.iter()
                            .find(|a| a.id == r.id)
                            .map(|a| nav::place_of(&a.target))
                            .unwrap_or_default()
                    })
                    .collect(),
            );
            AlertGroupData {
                label: s(&g.label),
                rows: model(
                    g.rows
                        .iter()
                        .map(|r| {
                            let (light, dark) = course_color(
                                r.course
                                    .as_deref()
                                    .map_or("cyan", |c| world_color(world, c)),
                            );
                            AlertRowData {
                                icon: icons::icon(r.icon),
                                pressing: r.pressing,
                                has_course: r.course.is_some(),
                                light,
                                dark,
                                title: s(&r.title),
                                body: s(&r.body),
                                when: s(&r.when),
                                unread: r.unread,
                            }
                        })
                        .collect(),
                ),
            }
        })
        .collect();
    with(|s| s.alert_targets = targets);
    page.set_alerts_title(s(panel.title));
    page.set_alerts_mark_all(s(panel.mark_all.unwrap_or_default()));
    page.set_alert_groups(model(groups));
    page.set_alerts_empty_title(s(panel.empty_title));
    page.set_alerts_empty_hint(s(panel.empty_hint));
    page.set_alerts_footnote(s(panel.footnote));
    page.set_alerts_settings(s(panel.settings));
}

fn world_color(world: &ShellWorld, code: &str) -> &'static str {
    world
        .courses
        .iter()
        .find(|c| c.code == code)
        .map_or("cyan", |c| c.color)
}

fn render_search(window: &AppWindow) {
    let page = window.global::<ShellPage>();
    let w = words();
    let world = world();
    let snapshot = snapshot();
    let now = snapshot.now as f64;
    let lang = crate::screens::tasks::world::lang(self::lang());
    let query = page.get_search_query().to_string();
    let dark = window.global::<Theme>().get_dark();
    let groups = with(|st| {
        let index = st
            .search_index
            .get_or_insert_with(|| search::index(&snapshot, lang));
        if query.trim().is_empty() {
            search::suggestions(index, now, &st.recent)
        } else {
            search::search(index, &query, 6)
        }
    });
    let rows = search::rows(&groups, &w, now, if dark { "light" } else { "dark" });
    let mut targets = Vec::new();
    let mut keys = Vec::new();
    for g in &groups {
        for item in &g.items {
            targets.push(item.target.clone());
            keys.push(item.key.clone());
        }
    }
    let count = targets.len() as i32;
    with(|st| {
        st.search_targets = targets;
        st.search_keys = keys;
    });
    let mut at = 0;
    let data: Vec<SearchGroupData> = rows
        .iter()
        .map(|g| SearchGroupData {
            label: s(&g.label),
            rows: model(
                g.rows
                    .iter()
                    .map(|r| {
                        let (light, dark) = course_color(
                            r.code.as_deref().map_or("cyan", |c| world_color(&world, c)),
                        );
                        let row = SearchRowData {
                            index: at,
                            title: s(&r.title),
                            detail: s(&r.detail),
                            icon: icons::icon(r.icon),
                            has_course: r.code.is_some(),
                            light,
                            dark,
                            shortcut: s(&r.shortcut),
                            kind_word: s(&r.kind_word),
                        };
                        at += 1;
                        row
                    })
                    .collect(),
            ),
        })
        .collect();
    page.set_search_groups(model(data));
    page.set_search_count(count);
    if page.get_search_active() >= count {
        page.set_search_active(0);
    }
    page.set_search_placeholder(s(w.t("search.placeholder")));
    page.set_search_results(s(w.t("search.results")));
    page.set_search_empty_title(s(w.ts("search.noResults", "query", query.trim())));
    page.set_search_empty_hint(s(w.ts(
        "search.noResultsHint",
        "code",
        world.courses.first().map_or("PL3002", |c| c.code.as_str()),
    )));
    page.set_search_move_word(s(w.t("search.footer.move")));
    page.set_search_open_word(s(w.t("search.footer.open")));
    page.set_search_close(s(w.t("search.footer.close")));
}

fn render_settings(window: &AppWindow, world: &ShellWorld, live: &status::Live, w: &Words) {
    let page = window.global::<ShellPage>();
    page.set_settings_title(s(w.t("nav.settings")));
    page.set_licences_title(s(w.t("licences.title")));
    page.set_licences_back(s(w.ts("action.backTo", "place", &w.t("nav.settings"))));
    page.set_light_word(s(w.t("settings.theme.light")));
    page.set_dark_word(s(w.t("settings.theme.dark")));
    let state = with(|s| s.settings.clone());
    let groups = settings::groups(world, live, &state, w);
    page.set_setting_groups(model(groups.iter().map(|g| group_data(g, w)).collect()));
    page.set_preview_courses(model(
        world
            .courses
            .iter()
            .map(|c| {
                let (light, dark) = course_color(c.color);
                PreviewCourseData {
                    code: s(&c.code),
                    light,
                    dark,
                }
            })
            .collect(),
    ));
    if page.get_settings_page() == 1 {
        let list = licences::list();
        page.set_licences_intro(s(w.tv(
            "licences.intro",
            &[("count", edunex_core::strings::Var::Num(list.len() as f64))],
        )));
        page.set_licences_slint(s(licences::SLINT_NOTE));
        page.set_licences(model(
            list.iter()
                .map(|l| LicenceData {
                    name: s(&l.name),
                    version: s(&l.version),
                    licence: s(&l.licence),
                })
                .collect(),
        ));
    }
    with(|s| s.setting_groups = groups);
}

fn group_data(g: &settings::Group, w: &Words) -> SettingGroupData {
    let notice = g.notice.clone();
    SettingGroupData {
        title: s(&g.title),
        note: s(&g.note),
        has_notice: notice.is_some(),
        notice_title: s(notice.as_ref().map_or("", |n| n.title.as_str())),
        notice_body: s(notice.as_ref().map_or("", |n| n.body.as_str())),
        notice_primary: s(notice.as_ref().map_or("", |n| n.primary.as_str())),
        notice_secondary: s(notice.as_ref().map_or("", |n| n.secondary.as_str())),
        rows: model(g.rows.iter().map(|r| row_data(r, w)).collect()),
        preview: g.preview,
        about: g.about.is_some(),
        about_title: s(g.about.as_ref().map_or("", |a| a.0.as_str())),
        about_line: s(g.about.as_ref().map_or("", |a| a.1.as_str())),
    }
}

fn row_data(r: &settings::Row, w: &Words) -> SettingRowData {
    use settings::{Control, Variant};
    let mut d = SettingRowData {
        label: s(&r.label),
        hint: s(&r.hint),
        stacked: r.stacked,
        ..SettingRowData::default()
    };
    match &r.control {
        Control::None => d.kind = 0,
        Control::Switch { on } => {
            d.kind = 1;
            d.on = *on;
        }
        Control::Segmented {
            options, picked, ..
        } => {
            d.kind = 2;
            d.options = model(options.iter().map(s).collect());
            d.picked = *picked as i32;
        }
        Control::Button {
            label,
            said,
            variant,
            busy,
        } => {
            d.kind = 3;
            d.button = s(label);
            d.said = s(said);
            d.variant = match variant {
                Variant::Secondary => 0,
                Variant::Primary => 1,
                Variant::Danger => 2,
            };
            d.busy = *busy;
        }
        Control::Chips { chips, .. } => {
            d.kind = 4;
            d.chips = model(
                chips
                    .iter()
                    .map(|(label, on)| SettingChipData {
                        label: s(label),
                        on: *on,
                    })
                    .collect(),
            );
        }
        Control::Stepper {
            value,
            can_lower,
            can_raise,
            ..
        } => {
            d.kind = 5;
            d.value = s(value);
            d.can_lower = *can_lower;
            d.can_raise = *can_raise;
        }
        Control::Color { light, name } => {
            d.kind = 6;
            let (l, dk) = course_color(light);
            d.light = l;
            d.dark = dk;
            d.color_name = s(name);
            if let settings::Action::PickColor(code) = &r.action {
                d.said = s(w.tv(
                    "courseColor.current",
                    &[
                        ("code", edunex_core::strings::Var::Str(code.clone())),
                        ("color", edunex_core::strings::Var::Str(name.clone())),
                    ],
                ));
            }
        }
    }
    if let Some(tone) = r.status_tone {
        d.kind = 7;
        d.tone = tone;
    }
    if let Some(a) = &r.account {
        d.account = true;
        d.source = if a.source == SourceId::Six { 1 } else { 0 };
        d.who = s(&a.who);
        d.state = s(&a.state);
        d.tone = a.tone;
        d.live = a.live;
    }
    d
}

fn render_report(window: &AppWindow, w: &Words) {
    let page = window.global::<ShellPage>();
    let Some(report) = with(|s| s.report.clone()) else {
        page.set_report_ready(false);
        return;
    };
    let world = world();
    let view = report::view(&report, &os_name(), world.relay, false, w);
    page.set_report_ready(true);
    page.set_report_title(s(&view.title));
    page.set_report_lead(s(&view.lead));
    page.set_report_sent_title(s(&view.sent_title));
    page.set_report_problems(model(
        view.problems
            .iter()
            .map(|p| ProblemData {
                heading: s(&p.heading),
                rows: model(p.rows.iter().map(s).collect()),
                page_goes: p.page_goes,
                labels: model(p.technical.iter().map(|t| s(&t.0)).collect()),
                texts: model(p.technical.iter().map(|t| s(&t.1)).collect()),
            })
            .collect(),
    ));
    page.set_report_nothing_kept(s(view.nothing_kept.unwrap_or_default()));
    page.set_report_log_goes(s(view.log_goes.unwrap_or_default()));
    page.set_report_app(s(&view.app));
    page.set_report_student(s(view.student.unwrap_or_default()));
    page.set_report_details(s(&view.details));
    page.set_report_log(s(&view.log));
    page.set_report_note_label(s(&view.note_label));
    page.set_report_note_placeholder(s(&view.note_placeholder));
    page.set_report_how(s(&view.how));
    page.set_report_done(s(w.t("report.done")));
    let relay = view.relay;
    page.set_report_ways(model(
        view.ways
            .iter()
            .enumerate()
            .map(|(i, (name, hint))| WayData {
                name: s(name),
                hint: s(hint),
                mark: if relay { i as i32 } else { i as i32 + 1 },
            })
            .collect(),
    ));
}

fn render_welcome(window: &AppWindow, world: &ShellWorld, live: &status::Live, w: &Words) {
    let page = window.global::<ShellPage>();
    let Some(step) = with(|s| s.welcome_step) else {
        page.set_welcome(false);
        return;
    };
    page.set_welcome(true);
    page.set_welcome_step(step.index());
    page.set_hello_line1(s(w.t("welcome.headline1")));
    page.set_hello_line2(s(w.t("welcome.headline2")));
    page.set_hello_pitch(s(w.t("welcome.pitch")));
    page.set_hello_start(s(w.t("welcome.start")));
    page.set_language_label(s(w.t("settings.language")));
    page.set_language_picked(i32::from(lang() == Lang::En));
    let c = welcome::connect(world, live, w, with(|s| s.six_asked));
    page.set_connect_title(s(&c.title));
    page.set_connect_lead(s(&c.lead));
    page.set_edunex_name(s(&c.edunex.name));
    page.set_edunex_line(s(&c.edunex.line));
    page.set_edunex_tone(c.edunex.tone);
    page.set_edunex_hint(s(&c.edunex.hint));
    page.set_edunex_in(c.edunex.connected);
    page.set_six_name(s(&c.six.name));
    page.set_six_line(s(&c.six.line));
    page.set_six_tone(c.six.tone);
    page.set_six_hint(s(&c.six.hint));
    page.set_six_in(c.six.connected);
    page.set_six_connects(c.six.connects);
    page.set_six_said(s(&c.six.said));
    page.set_pill(s(&c.pill));
    page.set_pill_said(s(&c.pill_said));
    page.set_pill_busy(c.pill_busy);
    page.set_skip(s(c.skip.unwrap_or_default()));
    page.set_waiting_hint(s(c.waiting_hint.unwrap_or_default()));
    page.set_read_only(s(&c.read_only));
    let r = welcome::reading(&snapshot(), world, w);
    page.set_reading_title(s(&r.title));
    page.set_count_numbers(model(r.counts.iter().map(|c| s(&c.0)).collect()));
    page.set_count_words(model(r.counts.iter().map(|c| s(&c.1)).collect()));
    page.set_reading_ready(r.ready);
    page.set_reading_status(s(&r.status));
    page.set_reading_progress(r.progress);
    page.set_open_shown(r.ready);
    page.set_open_label(s(&r.open));
}

fn os_name() -> String {
    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
}

// ---------------------------------------------------------------- what the Student does

fn toast(window: &AppWindow, text: String, tone: i32) {
    let page = window.global::<ShellPage>();
    page.set_toast_text(s(text));
    page.set_toast_tone(tone);
    page.set_toast_shown(true);
    let weak = window.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::SingleShot,
        Duration::from_secs(4),
        move || {
            if let Some(w) = weak.upgrade() {
                w.global::<ShellPage>().set_toast_shown(false);
            }
        },
    );
    TOAST.with(|t| *t.borrow_mut() = Some(timer));
}

/// Closes what's on top: the confirm box, then a dialog, then a panel.
fn close_top(window: &AppWindow) {
    let page = window.global::<ShellPage>();
    if page.get_confirm_open() {
        page.set_confirm_open(false);
        with(|s| s.confirming = None);
    } else if page.get_report_open() {
        page.set_report_open(false);
    } else if page.get_search_open() {
        page.set_search_open(false);
    } else if page.get_settings_open() {
        page.set_settings_open(false);
    } else {
        page.set_status_open(false);
        page.set_alerts_open(false);
    }
    window.invoke_refocus();
}

fn go(window: &AppWindow, (screen, key, tab): (String, String, String)) {
    if screen.is_empty() {
        return;
    }
    window
        .global::<Route>()
        .invoke_go(s(screen), s(key), s(tab));
}

/// Runs `work` off the window's thread (the engine reads and waits), then `after` back on it.
fn in_background<T: Send + 'static>(
    window: &AppWindow,
    work: impl FnOnce() -> T + Send + 'static,
    after: impl FnOnce(&AppWindow, T) + Send + 'static,
) {
    let weak = window.as_weak();
    std::thread::spawn(move || {
        let out = work();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(w) = weak.upgrade() {
                after(&w, out);
            }
        });
    });
}

fn refresh(window: &AppWindow, source: Option<SourceId>) {
    let Some(engine) = engines().and_then(|e| e.engine.clone()) else {
        return;
    };
    let reading: Vec<SourceId> = match source {
        Some(s) => vec![s],
        None => vec![SourceId::Edunex, SourceId::Six, SourceId::Itb],
    };
    with(|s| s.live.reading.extend(reading.iter().copied()));
    render(window);
    in_background(
        window,
        move || engine.refresh(source),
        move |w, ()| {
            // The engine reads on its own threads; the status says what's still going once it publishes.
            let weak = w.as_weak();
            slint::Timer::single_shot(Duration::from_millis(1500), move || {
                with(|s| s.live.reading.retain(|r| !reading.contains(r)));
                if let Some(w) = weak.upgrade() {
                    render(&w);
                }
            });
        },
    );
}

fn update_settings(window: &AppWindow, patch: Value) {
    let lang = patch["lang"]
        .as_str()
        .map(|l| if l == "en" { Lang::En } else { Lang::Id });
    let dark = patch["theme"].as_str().map(|t| t == "dark");
    if let Some(e) = engines() {
        if let (Some(engine), Some(map)) = (e.engine.clone(), patch.as_object().cloned())
            && let Err(error) = engine.update_settings(&map)
        {
            eprintln!("settings: {error}");
        }
        if lang.is_some() || dark.is_some() {
            (e.appearance)(window, lang, dark);
        }
    }
}

fn sign_in(window: &AppWindow, system: System) {
    let world = world();
    let effects = with(|s| s.sign_in.start(system, &world));
    carry_out(window, effects);
}

fn sign_out(window: &AppWindow, source: Option<SourceId>) {
    let effects = with(|s| s.sign_in.stop());
    carry_out(window, effects);
    if let Some(engine) = engines().and_then(|e| e.engine.clone()) {
        in_background(window, move || engine.sign_out(source), |w, ()| render(w));
    }
}

/// Does what the sign-in coordinator asks.
fn carry_out(window: &AppWindow, effects: Vec<signin::Effect>) {
    use signin::Effect;
    for effect in effects {
        match effect {
            Effect::Open { first, then } => {
                let demo = engines().is_none_or(|e| e.demo);
                if demo {
                    // The demo's sessions are pretend: no sign-in window reaches a real page.
                    eprintln!("sign-in: the demo has no sign-in window ({})", first.id());
                    let _ = with(|s| s.sign_in.news(signin::News::Closed));
                    toast(window, words().t("welcome.signInFailed"), 3);
                    continue;
                }
                with(|s| s.live.signing_in.push(signin::source(first)));
                let w = words();
                let title = w.t(if first == System::Edunex {
                    "signIn.edunexTitle"
                } else {
                    "signIn.sixTitle"
                });
                let weak = window.as_weak();
                let opened = window::open_sign_in(first, then, &title, move |news| {
                    let weak = weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(w) = weak.upgrade() {
                            let effects = with(|s| s.sign_in.news(news.clone()));
                            if news == signin::News::Closed {
                                with(|s| {
                                    s.window = None;
                                    s.live.signing_in.clear();
                                });
                            }
                            carry_out(&w, effects);
                            render(&w);
                        }
                    });
                });
                match opened {
                    Ok(handle) => with(|s| s.window = Some(handle)),
                    Err(error) => {
                        eprintln!("sign-in: couldn't open its window ({error})");
                        let _ = with(|s| s.sign_in.news(signin::News::Closed));
                        with(|s| s.live.signing_in.clear());
                        toast(window, words().t("welcome.signInFailed"), 3);
                    }
                }
            }
            Effect::Adopt(_) => {
                if let Some(handle) = with(|s| s.window.clone()) {
                    handle.adopt();
                }
            }
            Effect::Stop => {
                if let Some(handle) = with(|s| s.window.take()) {
                    handle.stop();
                }
            }
            Effect::Step(source, step) => with(|s| match source {
                SourceId::Edunex => s.live.edunex_step = step,
                SourceId::Six => s.live.six_step = step,
                SourceId::Itb => {}
            }),
            Effect::SignIn { source, raw } => {
                let Some(engine) = engines().and_then(|e| e.engine.clone()) else {
                    continue;
                };
                // Accepted as soon as the source answers whose session it is; the first full read goes on.
                in_background(
                    window,
                    move || {
                        let (tell, heard) = std::sync::mpsc::channel();
                        let accepted = move || {
                            let _ = tell.send(());
                        };
                        let result = engine.sign_in(source, &raw, Some(&accepted));
                        result.is_ok() && heard.try_recv().is_ok()
                    },
                    move |w, ok| {
                        let effects = with(|s| s.sign_in.signed_in(source, ok));
                        carry_out(w, effects);
                        render(w);
                    },
                );
            }
            Effect::Joined(source) => {
                let w = words();
                toast(
                    window,
                    w.ts("signIn.joined", "source", &w.source(source)),
                    4,
                );
            }
            Effect::Failed(_) => toast(window, words().t("welcome.signInFailed"), 3),
        }
    }
    render(window);
}

fn open_report(window: &AppWindow, about: ReportAbout) {
    let page = window.global::<ShellPage>();
    page.set_status_open(false);
    page.set_alerts_open(false);
    page.set_search_open(false);
    page.set_settings_open(false);
    page.set_report_failed(false);
    page.set_report_chosen(false);
    page.set_report_technical(false);
    page.set_report_note(SharedString::new());
    page.set_report_open(true);
    with(|s| {
        s.report = None;
        s.report_about = Some(about.clone());
    });
    render(window);
    let e = engines();
    let engine = e.as_ref().and_then(|e| e.engine.clone());
    let wiring = e.as_ref().and_then(|e| e.wiring.clone());
    in_background(
        window,
        move || match (wiring, engine) {
            (Some(wiring), _) => wiring.report(&about),
            // The demo has no wiring: the report from what's saved, nothing kept.
            (None, Some(engine)) => {
                let statuses = engine.statuses();
                let log = engine.log().entries();
                Some(edunex_engine::report::build_report(
                    &edunex_engine::report::ReportInput {
                        kept: &[],
                        about: &about,
                        data: engine.store(),
                        statuses: &statuses,
                        log: &log,
                        version: &engine.deps().version,
                        now: engine.now() as f64,
                        seed: 1.0,
                    },
                ))
            }
            (None, None) => None,
        },
        |w, report| {
            match report {
                Some(report) => with(|s| s.report = Some(report)),
                None => w.global::<ShellPage>().set_report_failed(true),
            }
            render(w);
        },
    );
}

/// "Kirim lewat LINE" / "Buka di GitHub": the report is saved as a file the Student sends there.
fn report_way(window: &AppWindow, way: i32) {
    let Some(report) = with(|s| s.report.clone()) else {
        return;
    };
    let page = window.global::<ShellPage>();
    let note = page.get_report_note().to_string();
    let relay = world().relay;
    let w = words();
    // The relay ("Kirim langsung") isn't set in this build: only the file ways.
    let via = match (relay, way) {
        (true, 0) => {
            toast(window, w.t("report.sendFailed"), 3);
            return;
        }
        (true, 1) | (false, 0) => "line",
        _ => "github",
    };
    let mut saved = serde_json::to_value(&report).unwrap_or_default();
    if !note.trim().is_empty() {
        saved["note"] = Value::from(note.trim());
    }
    let folder = std::env::var_os("EDUNEX_REPORT_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join("Downloads")))
        .unwrap_or_else(std::env::temp_dir);
    let name = format!("edunex-plus-report-{}.json", report.at as i64);
    let path = folder.join(&name);
    let written = std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&path, edunex_core::json::stringify(&saved)));
    match written {
        Ok(()) => {
            page.set_report_chosen_title(s(w.t(if via == "line" {
                "report.line"
            } else {
                "report.github"
            })));
            page.set_report_chosen_body(s(format!("{name}\n{}", folder.display())));
            page.set_report_chosen(true);
        }
        Err(error) => {
            eprintln!("report: couldn't save ({error})");
            toast(window, w.t("report.saveFailed"), 3);
        }
    }
}

fn settings_action(window: &AppWindow, group: usize, row: usize, which: usize) {
    use settings::{Action, Control};
    let Some((action, control)) = with(|s| {
        let r = s.setting_groups.get(group)?.rows.get(row)?;
        Some((r.action.clone(), r.control.clone()))
    }) else {
        return;
    };
    let action = match control {
        Control::Segmented { actions, .. } | Control::Chips { actions, .. } => {
            actions.get(which).cloned().unwrap_or(Action::None)
        }
        Control::Stepper { lower, raise, .. } => match which {
            1 => lower,
            2 => raise,
            _ => Action::None,
        },
        _ => action,
    };
    act(window, action);
}

fn act(window: &AppWindow, action: settings::Action) {
    use settings::Action;
    let page = window.global::<ShellPage>();
    let w = words();
    match action {
        Action::Patch(patch) => update_settings(window, patch),
        Action::SignIn(source) => sign_in(
            window,
            if source == SourceId::Six {
                System::Six
            } else {
                System::Edunex
            },
        ),
        Action::SignOut(source) => sign_out(window, Some(source)),
        Action::SignOutAll => {
            page.set_confirm_title(s(w.t("settings.signOutAllConfirm")));
            page.set_confirm_body(s(w.t("settings.signOutAllBody")));
            page.set_confirm_label(s(w.t("settings.signOutAll")));
            with(|s| s.confirming = Some(Action::SignOutAll));
            page.set_confirm_open(true);
        }
        Action::PhoneDisconnect => {
            page.set_confirm_title(s(w.t("phone.disconnectTitle")));
            page.set_confirm_body(s(w.t("phone.disconnectBody")));
            page.set_confirm_label(s(w.t("phone.disconnect")));
            with(|s| s.confirming = Some(Action::PhoneDisconnect));
            page.set_confirm_open(true);
        }
        Action::CheckUpdate => {
            with(|s| s.settings.checking = true);
            render(window);
            let engine = engines().and_then(|e| e.engine.clone());
            let demo = engines().is_none_or(|e| e.demo);
            in_background(
                window,
                move || match engine {
                    // Never GitHub from the demo, nor a build that isn't installed.
                    Some(_) if demo => "off".to_string(),
                    Some(engine) => {
                        edunex_engine::engine::updates::result_name(engine.check_for_updates())
                            .to_string()
                    }
                    None => "unknown".to_string(),
                },
                |w, found| {
                    with(|s| {
                        s.settings.checking = false;
                        s.settings.update_answer = Some(found);
                    });
                    render(w);
                },
            );
        }
        Action::TestAlert => {
            // The OS's own notification, as a real alert would come (never the phone).
            let shown = edunex_desktop::notify::system();
            shown.show("Edunex Plus", &w.t("settings.alerts.test"));
            with(|s| s.settings.test_sent = true);
        }
        Action::ShowLicences => {
            page.set_settings_page(1);
        }
        Action::OpenReport => open_report(
            window,
            ReportAbout {
                source: None,
                datasets: None,
            },
        ),
        Action::ShowGuide | Action::ShowFirstScan => {
            eprintln!("settings: the guide and the first-run scan aren't in the native app yet");
        }
        Action::PhoneConnect | Action::PhoneTest | Action::PhoneCopy => {
            // The engine's phone link isn't reachable from the app yet (Wiring has only `phone_link`).
            eprintln!("settings: the phone's ntfy link isn't wired to the engine yet");
        }
        Action::PickColor(code) => {
            eprintln!("settings: the color picker for {code} isn't built yet")
        }
        Action::ResetColors | Action::None => {}
    }
    render(window);
}

fn wire(window: &AppWindow) {
    let page = window.global::<ShellPage>();
    let weak = window.as_weak();
    let on = move |f: fn(&AppWindow)| {
        let weak = weak.clone();
        move || {
            if let Some(w) = weak.upgrade() {
                f(&w);
            }
        }
    };
    page.on_back(on(|w| {
        w.global::<Route>().invoke_back();
    }));
    page.on_open_search(on(|w| {
        let page = w.global::<ShellPage>();
        if with(|s| s.welcome_step.is_some()) {
            return;
        }
        // The shortcut also closes it.
        if page.get_search_open() {
            close_top(w);
            return;
        }
        page.set_settings_open(false);
        page.set_status_open(false);
        page.set_alerts_open(false);
        page.set_search_query(SharedString::new());
        page.set_search_active(0);
        with(|s| s.search_index = None);
        render_search(w);
        page.set_search_open(true);
    }));
    page.on_toggle_alerts(on(|w| {
        let page = w.global::<ShellPage>();
        let open = !page.get_alerts_open();
        page.set_status_open(false);
        if open {
            let world = world();
            let read_at = world.alerts.as_ref().map_or(0.0, |h| h.read_at);
            with(|s| s.alerts_read_at = read_at);
            if alerts::unread_count(&world) > 0
                && let Some(wiring) = engines().and_then(|e| e.wiring.clone())
            {
                wiring.mark_alerts_read();
            }
            render(w);
        }
        page.set_alerts_open(open);
    }));
    page.on_toggle_status(on(|w| {
        let page = w.global::<ShellPage>();
        page.set_alerts_open(false);
        page.set_status_open(!page.get_status_open());
    }));
    let weak = window.as_weak();
    page.on_source_fix(move |i| {
        let Some(w) = weak.upgrade() else { return };
        let world = world();
        let row = status::panel(&world, &with(|s| s.live.clone()), &words())
            .rows
            .into_iter()
            .nth(i as usize);
        let Some(row) = row else { return };
        match row.fix {
            status::Fix::SignIn { .. } => sign_in(
                &w,
                if row.source == SourceId::Six {
                    System::Six
                } else {
                    System::Edunex
                },
            ),
            status::Fix::SignOut => sign_out(&w, None),
            status::Fix::TryAgain => refresh(&w, Some(row.source)),
            status::Fix::OpenSource => eprintln!("status: would open {:?}'s own site", row.source),
            status::Fix::None => {}
        }
    });
    let weak = window.as_weak();
    page.on_source_report(move |i| {
        if let Some(w) = weak.upgrade() {
            let source = match i {
                0 => ReportAboutSource::Edunex,
                _ => ReportAboutSource::Six,
            };
            open_report(
                &w,
                ReportAbout {
                    source: Some(source),
                    datasets: None,
                },
            );
        }
    });
    page.on_refresh(on(|w| refresh(w, None)));
    page.on_banner_fix_clicked(on(|w| {
        let world = world();
        let Some(b) = status::banner(&world, &with(|s| s.live.clone()), &words(), None) else {
            return;
        };
        match b.fix {
            status::Fix::SignIn { .. } => sign_in(
                w,
                if b.source == SourceId::Six {
                    System::Six
                } else {
                    System::Edunex
                },
            ),
            status::Fix::SignOut => sign_out(w, None),
            status::Fix::TryAgain => {
                refresh(w, (b.state != SourceState::Offline).then_some(b.source))
            }
            status::Fix::OpenSource => eprintln!("banner: would open {:?}'s own site", b.source),
            status::Fix::None => {}
        }
    }));
    page.on_banner_try_again_clicked(on(|w| {
        let world = world();
        if let Some(b) = status::banner(&world, &with(|s| s.live.clone()), &words(), None) {
            refresh(w, Some(b.source));
        }
    }));
    page.on_banner_report_clicked(on(|w| {
        let world = world();
        if let Some(b) = status::banner(&world, &with(|s| s.live.clone()), &words(), None) {
            let source = if b.source == SourceId::Six {
                ReportAboutSource::Six
            } else {
                ReportAboutSource::Edunex
            };
            open_report(
                w,
                ReportAbout {
                    source: Some(source),
                    datasets: None,
                },
            );
        }
    }));
    page.on_banner_close(on(|w| {
        let world = world();
        let key = status::banner(&world, &with(|s| s.live.clone()), &words(), None).map(|b| b.key);
        with(|s| s.banner_closed = key);
        render(w);
    }));
    page.on_alerts_mark_all_read(on(|w| {
        with(|s| s.alerts_read_at = world().now);
        if let Some(wiring) = engines().and_then(|e| e.wiring.clone()) {
            wiring.mark_alerts_read();
        }
        render(w);
    }));
    let weak = window.as_weak();
    page.on_alert_open(move |g, r| {
        let Some(w) = weak.upgrade() else { return };
        let target = with(|s| {
            s.alert_targets
                .get(g as usize)
                .and_then(|g| g.get(r as usize))
                .cloned()
        });
        close_top(&w);
        if let Some(target) = target {
            go(&w, target);
        }
    });
    page.on_alerts_open_settings(on(|w| {
        close_top(w);
        w.global::<ShellPage>().invoke_open_settings(false);
    }));
    let weak = window.as_weak();
    page.on_search_edited(move |_| {
        if let Some(w) = weak.upgrade() {
            w.global::<ShellPage>().set_search_active(0);
            render_search(&w);
        }
    });
    let weak = window.as_weak();
    page.on_search_move(move |step| {
        if let Some(w) = weak.upgrade() {
            let page = w.global::<ShellPage>();
            let count = page.get_search_count().max(1);
            page.set_search_active((page.get_search_active() + step + count) % count);
        }
    });
    let weak = window.as_weak();
    page.on_search_pick(move |i| {
        let Some(w) = weak.upgrade() else { return };
        let picked = with(|s| {
            let target = s.search_targets.get(i as usize).cloned()?;
            let key = s.search_keys.get(i as usize).cloned()?;
            if !key.starts_with("action:") {
                s.recent.retain(|k| *k != key);
                s.recent.insert(0, key);
                s.recent.truncate(8);
            }
            Some(target)
        });
        let Some(target) = picked else { return };
        close_top(&w);
        match target {
            search::Target::Route { screen, key, tab } => go(&w, (screen, key, tab)),
            search::Target::Settings => w.global::<ShellPage>().invoke_open_settings(false),
            search::Target::Refresh => refresh(&w, None),
            search::Target::Theme => {
                let dark = w.global::<Theme>().get_dark();
                update_settings(
                    &w,
                    serde_json::json!({ "theme": if dark { "light" } else { "dark" } }),
                );
            }
        }
    });
    let weak = window.as_weak();
    page.on_open_settings(move |course_colors| {
        let Some(w) = weak.upgrade() else { return };
        if with(|s| s.welcome_step.is_some()) {
            return;
        }
        let page = w.global::<ShellPage>();
        page.set_search_open(false);
        page.set_status_open(false);
        page.set_alerts_open(false);
        page.set_settings_page(0);
        page.set_settings_scroll_to(if course_colors { 5 } else { -1 });
        render(&w);
        page.set_settings_open(true);
    });
    let weak = window.as_weak();
    page.on_settings_action(move |g, r, i| {
        if let Some(w) = weak.upgrade() {
            settings_action(&w, g as usize, r as usize, i as usize);
        }
    });
    page.on_notice_action(|i| {
        eprintln!(
            "settings: the update notice's {} isn't in the native app yet",
            if i == 0 { "install" } else { "release page" }
        );
    });
    let weak = window.as_weak();
    page.on_show_licences(move |shown| {
        if let Some(w) = weak.upgrade() {
            w.global::<ShellPage>().set_settings_page(i32::from(shown));
            render(&w);
        }
    });
    page.on_confirm(on(|w| {
        let action = with(|s| s.confirming.take());
        let page = w.global::<ShellPage>();
        page.set_confirm_open(false);
        match action {
            Some(settings::Action::SignOutAll) => {
                // Everything goes (ADR 0001): sessions, datasets, what the Student entered.
                page.set_settings_open(false);
                sign_out(w, None);
                with(|s| {
                    s.welcome_step = Some(welcome::Step::Hello);
                    s.six_asked = false;
                    s.recent.clear();
                });
            }
            Some(settings::Action::PhoneDisconnect) => {
                with(|s| s.settings.phone_topic = None);
            }
            _ => {}
        }
        w.invoke_refocus();
        render(w);
    }));
    page.on_open_report(on(|w| {
        open_report(
            w,
            ReportAbout {
                source: None,
                datasets: None,
            },
        )
    }));
    let weak = window.as_weak();
    page.on_report_way(move |i| {
        if let Some(w) = weak.upgrade() {
            report_way(&w, i);
        }
    });
    page.on_report_close(on(|w| {
        w.global::<ShellPage>().set_report_open(false);
        w.invoke_refocus();
    }));
    page.on_close_overlays(on(close_top));

    // The welcome.
    page.on_welcome_next(on(|w| {
        with(|s| {
            s.welcome_step = Some(match s.welcome_step {
                Some(welcome::Step::Hello) => welcome::Step::Connect,
                _ => welcome::Step::Reading,
            })
        });
        render(w);
    }));
    let weak = window.as_weak();
    page.on_welcome_connect(move |which| {
        let Some(w) = weak.upgrade() else { return };
        let world = world();
        let c = welcome::connect(
            &world,
            &with(|s| s.live.clone()),
            &words(),
            with(|s| s.six_asked),
        );
        let source = match which {
            1 => Some(SourceId::Six),
            0 => Some(SourceId::Edunex),
            _ => c.offer,
        };
        match source {
            // Both in: on to reading.
            None => {
                with(|s| s.welcome_step = Some(welcome::Step::Reading));
                render(&w);
            }
            Some(source) => {
                if source == SourceId::Six {
                    with(|s| s.six_asked = true);
                }
                sign_in(
                    &w,
                    if source == SourceId::Six {
                        System::Six
                    } else {
                        System::Edunex
                    },
                );
            }
        }
    });
    page.on_welcome_skip(on(|w| {
        with(|s| s.welcome_step = Some(welcome::Step::Reading));
        render(w);
    }));
    page.on_welcome_open(on(|w| {
        with(|s| s.welcome_step = None);
        w.invoke_refocus();
        render(w);
    }));
    let weak = window.as_weak();
    page.on_welcome_language(move |i| {
        if let Some(w) = weak.upgrade() {
            update_settings(
                &w,
                serde_json::json!({ "lang": if i == 1 { "en" } else { "id" } }),
            );
        }
    });
}

/// `EDUNEX_OPEN=search|alerts|status|settings|licences|report|confirm` (and `EDUNEX_SEARCH=<query>`): the window
/// starts with that open, for pictures (`--screenshot`).
fn open_from_env(window: &AppWindow) {
    let Ok(what) = std::env::var("EDUNEX_OPEN") else {
        return;
    };
    let weak = window.as_weak();
    slint::Timer::single_shot(Duration::from_millis(300), move || {
        let Some(w) = weak.upgrade() else { return };
        let page = w.global::<ShellPage>();
        match what.as_str() {
            "search" => {
                page.invoke_open_search();
                if let Ok(query) = std::env::var("EDUNEX_SEARCH") {
                    page.set_search_query(s(&query));
                    render_search(&w);
                }
            }
            "alerts" => page.invoke_toggle_alerts(),
            "status" => page.invoke_toggle_status(),
            "settings" => page.invoke_open_settings(false),
            "licences" => {
                page.invoke_open_settings(false);
                page.invoke_show_licences(true);
            }
            "report" => page.invoke_open_report(),
            "confirm" => {
                page.invoke_open_settings(false);
                act(&w, settings::Action::SignOutAll);
            }
            _ => {}
        }
    });
}

/// Every string key the shell asks for exists in the catalog (`src/core/strings`).
#[cfg(test)]
mod tests {
    #[test]
    fn every_key_the_shell_uses_is_in_the_catalog() {
        let sources = [
            include_str!("mod.rs"),
            include_str!("status.rs"),
            include_str!("alerts.rs"),
            include_str!("search.rs"),
            include_str!("settings.rs"),
            include_str!("report.rs"),
            include_str!("welcome.rs"),
            include_str!("nav.rs"),
        ];
        let key = regex::Regex::new(r#"w\.(?:t|ts|tv)\(\s*"([a-zA-Z][a-zA-Z0-9.-]+)""#).unwrap();
        let mut missing = Vec::new();
        for source in sources {
            for found in key.captures_iter(source) {
                let k = &found[1];
                if !edunex_core::strings::has_key(k) {
                    missing.push(k.to_string());
                }
            }
        }
        assert!(
            missing.is_empty(),
            "keys not in src/core/strings: {missing:?}"
        );
    }
}
