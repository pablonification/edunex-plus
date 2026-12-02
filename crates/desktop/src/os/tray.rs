//! The tray icon (Electron's `tray.ts`, `tray-menu.ts`): the app stays reachable while its window is closed and
//! keeps alerting, with a menu of what the Student needs to know now. Slint's `SystemTrayIcon` draws it (ksni's
//! StatusNotifierItem on Linux, `Shell_NotifyIconW` on Windows, `NSStatusItem` on macOS).
//!
//! [`menu`] is pure: the snapshot, the moment and the language in, the lines and what each does out, in
//! Electron's words and order:
//!
//!   status        what's wrong first (it opens the window, where the fix is)
//!   needs you     Beranda's "Perlu perhatianmu", the first few (from the core's reasoning when it has it)
//!   actions       open, refresh (with when it was last read), Edunex and SIX, Settings; quit last
//!
//! The class section (on now or next, Tandai Hadir) waits for `crates/core`'s `nowCard`: Electron builds it with
//! `src/core/needs.ts`, which isn't ported on `feat/rust` yet; the demo's `derived.nowCard` stands in for it.

use edunex_core::format::Format;
use edunex_core::strings::{Lang, Var, translate};
use serde_json::Value;

/// What a line does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// The window, as it was.
    Window,
    /// The window on a route (`deeplink::Link` parts).
    Route {
        route: String,
        key: String,
    },
    /// Settings over the window.
    Settings,
    /// Edunex or SIX's own page.
    Url(String),
    Refresh,
    Quit,
}

/// One line of the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub label: String,
    /// `None`: a line to read, not to click.
    pub action: Option<Action>,
}

/// The whole menu, in sections a separator apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub tooltip: String,
    pub sections: Vec<Vec<Line>>,
    /// "Buka situs"'s two lines.
    pub sites: Vec<Line>,
    pub sites_label: String,
}

/// How many of "Perlu perhatianmu" the menu lists; past that, a line to Beranda.
pub const NEEDS_SHOWN: usize = 3;
const TITLE: usize = 36;

pub const EDUNEX_WEB: &str = "https://edunex.itb.ac.id/";
pub const SIX_WEB: &str = "https://six.itb.ac.id/";

/// A long title cut at a word, as Electron's `cut` does (whitespace folded, the trailing punctuation dropped).
fn cut(text: &str, most: usize) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let chars: Vec<char> = clean.chars().collect();
    if chars.len() <= most {
        return clean;
    }
    let head: String = chars[..most.saturating_sub(1).max(1)].iter().collect();
    let word = match head.rfind(' ') {
        Some(space) if head[..space].chars().count() as f64 >= most as f64 * 0.6 => &head[..space],
        _ => head.as_str(),
    };
    let word = word.trim_end_matches(|c: char| c.is_whitespace() || ",.;:·–-".contains(c));
    format!("{word}…")
}

fn state<'a>(statuses: &'a [Value], source: &str) -> (&'a str, Option<f64>) {
    statuses
        .iter()
        .find(|s| s["source"] == source)
        .map(|s| {
            (
                s["state"].as_str().unwrap_or("signed-out"),
                s["updatedAt"].as_f64(),
            )
        })
        .unwrap_or(("signed-out", None))
}

/// The status line as the top bar says it: the problem (a line that opens the window), or when the data was read.
/// The app's words, by key, with their values.
type Words<'a> = &'a dyn Fn(&str, &[(&str, Var)]) -> String;

fn status_line(
    statuses: &[Value],
    saved: [bool; 2],
    f: &Format,
    t: Words,
) -> (Option<Line>, Option<String>) {
    let sources = [("edunex", "Edunex"), ("six", "SIX")];
    let states: Vec<(&str, &str, Option<f64>, bool)> = sources
        .iter()
        .zip(saved)
        .map(|((id, name), saved)| {
            let (state, at) = state(statuses, id);
            (*name, state, at, saved)
        })
        .collect();
    let fix = |label: String| {
        (
            Some(Line {
                label,
                action: Some(Action::Window),
            }),
            None,
        )
    };
    let signed_in: Vec<_> = states.iter().filter(|s| s.1 != "signed-out").collect();
    if signed_in.is_empty() && !saved[0] && !saved[1] {
        return fix(t("welcome.continueHint", &[]));
    }
    let src = |name: &str| vec![("source", Var::Str(name.into()))];
    if let Some(changed) = signed_in.iter().find(|s| s.1 == "changed") {
        return fix(t("status.changed", &src(changed.0)));
    }
    if let Some(ended) = states
        .iter()
        .find(|s| s.1 == "expired" || (s.1 == "signed-out" && s.3))
    {
        return fix(if ended.1 == "expired" {
            format!(
                "{} · {}",
                t("sync.expired", &src(ended.0)),
                t("action.signInAgain", &[])
            )
        } else {
            t("action.signInTo", &src(ended.0))
        });
    }
    if let Some(asked) = signed_in.iter().find(|s| s.1 == "action-needed") {
        return fix(t("sync.actionNeeded", &src(asked.0)));
    }
    let updated = signed_in.iter().filter_map(|s| s.2).fold(0.0_f64, f64::max);
    let updated = (updated > 0.0).then_some(updated);
    let at = |ms: f64| {
        if f.day_offset(ms) == 0.0 {
            f.time(ms)
        } else {
            f.day_time_word(ms)
        }
    };
    let offline: Vec<_> = signed_in.iter().filter(|s| s.1 == "offline").collect();
    if let Some(first) = offline.first() {
        return fix(if offline.len() < signed_in.len() {
            t("sync.offlineOne", &src(first.0))
        } else if let Some(u) = updated {
            t("tray.offline", &[("when", Var::Str(at(u)))])
        } else {
            t("status.offline", &[])
        });
    }
    if signed_in.iter().any(|s| s.1 == "connecting") {
        return (None, Some(t("sync.checking", &[])));
    }
    let Some(u) = updated else {
        return (None, Some(t("status.neverUpdated", &[])));
    };
    (
        None,
        Some(if f.day_offset(u) == 0.0 {
            t("tray.updatedAt", &[("time", Var::Str(f.time(u)))])
        } else {
            t("status.updated", &[("when", Var::Str(f.day_time_word(u)))])
        }),
    )
}

/// The menu for this snapshot: `datasets` (by name), `statuses` (the bridge's JSON), `derived` (the core's
/// reasoning when there is some: `attention`, a list of `{ title, route, key }`).
pub fn menu(
    has_dataset: &dyn Fn(&str) -> bool,
    statuses: &[Value],
    derived: Option<&Value>,
    lang: Lang,
    now: f64,
) -> Menu {
    let t = |key: &str, vars: &[(&str, Var)]| translate(lang, key, vars);
    let f = Format::wib(lang, now);
    let saved = [has_dataset("edunex.account"), has_dataset("six.student")];
    let (problem, updated) = status_line(statuses, saved, &f, &t);
    let mut sections = Vec::new();
    if let Some(problem) = problem {
        sections.push(vec![problem]);
    }
    let attention: Vec<&Value> = derived
        .and_then(|d| d["attention"].as_array())
        .map(|a| a.iter().collect())
        .unwrap_or_default();
    if !attention.is_empty() {
        let mut lines = vec![Line {
            label: t("home.needs", &[]),
            action: None,
        }];
        for item in attention.iter().take(NEEDS_SHOWN) {
            let title = item["title"].as_str().unwrap_or_default();
            let action = item["route"].as_str().map(|route| Action::Route {
                route: route.to_string(),
                key: item["key"]
                    .as_str()
                    .map(String::from)
                    .or_else(|| item["key"].as_i64().map(|k| k.to_string()))
                    .unwrap_or_default(),
            });
            lines.push(Line {
                label: cut(title, TITLE),
                action: action.or(Some(Action::Window)),
            });
        }
        if attention.len() > NEEDS_SHOWN {
            lines.push(Line {
                label: t(
                    "tray.needs.all",
                    &[("count", Var::Num(attention.len() as f64))],
                ),
                action: Some(Action::Route {
                    route: "home".into(),
                    key: String::new(),
                }),
            });
        }
        sections.push(lines);
    }
    let signed_in = ["edunex", "six"]
        .iter()
        .any(|s| state(statuses, s).0 != "signed-out");
    let refresh = t("sync.refreshNow", &[]);
    sections.push(vec![
        Line {
            label: t("tray.open", &[]),
            action: Some(Action::Window),
        },
        Line {
            label: match &updated {
                Some(when) => format!("{refresh} · {when}"),
                None => refresh,
            },
            action: signed_in.then_some(Action::Refresh),
        },
        Line {
            label: t("menu.settings", &[]),
            action: Some(Action::Settings),
        },
    ]);
    sections.push(vec![Line {
        label: t("tray.quit", &[]),
        action: Some(Action::Quit),
    }]);
    let count = attention.len();
    Menu {
        tooltip: if count > 0 {
            t("tray.tooltip", &[("count", Var::Num(count as f64))])
        } else {
            "Edunex Plus".into()
        },
        sites: vec![
            Line {
                label: t("source.edunex", &[]),
                action: Some(Action::Url(EDUNEX_WEB.into())),
            },
            Line {
                label: t("source.six", &[]),
                action: Some(Action::Url(SIX_WEB.into())),
            },
        ],
        sites_label: t("tray.openSite", &[]),
        sections,
    }
}

/// Windows and Linux read "&" as the key to underline: "&&" is one "&".
pub fn system_label(label: &str) -> String {
    if cfg!(target_os = "macos") {
        label.to_string()
    } else {
        label.replace('&', "&&")
    }
}

slint::slint! {
    #[edition = "1.19"]
    export struct TrayLine { label: string, enabled: bool, id: int }

    export component AppTray inherits SystemTrayIcon {
        in property <[TrayLine]> top;
        in property <[TrayLine]> middle;
        in property <[TrayLine]> actions;
        in property <[TrayLine]> sites;
        in property <string> sites-label;
        in property <string> quit-label;
        in property <bool> has-top;
        in property <bool> has-middle;
        in property <string> tip;
        tooltip: root.tip;
        callback chose(int);
        callback opened();
        // Electron's own tray picture (scripts/make-icons.mjs); macOS tints a template glyph itself.
        icon: @image-url("../../assets/tray@2x.png");
        clicked => { root.opened(); }
        Menu {
            for line in root.top : MenuItem {
                title: line.label;
                enabled: line.enabled;
                activated => { root.chose(line.id); }
            }
            if root.has-top : MenuSeparator {}
            for line in root.middle : MenuItem {
                title: line.label;
                enabled: line.enabled;
                activated => { root.chose(line.id); }
            }
            if root.has-middle : MenuSeparator {}
            for line in root.actions : MenuItem {
                title: line.label;
                enabled: line.enabled;
                activated => { root.chose(line.id); }
            }
            Menu {
                title: root.sites-label;
                for line in root.sites : MenuItem {
                    title: line.label;
                    activated => { root.chose(line.id); }
                }
            }
            MenuSeparator {}
            MenuItem {
                title: root.quit-label;
                activated => { root.chose(-1); }
            }
        }
    }
}

/// The tray on screen: [`Tray::show`] sets its menu again (Linux shows a change only once it's set whole).
pub struct Tray {
    ui: AppTray,
    actions: std::rc::Rc<std::cell::RefCell<Vec<Action>>>,
    shown: std::cell::RefCell<Option<Menu>>,
}

impl Tray {
    /// The tray icon; `act` gets each click.
    pub fn new(act: impl Fn(Action) + 'static) -> Result<Tray, slint::PlatformError> {
        let ui = AppTray::new()?;
        let actions: std::rc::Rc<std::cell::RefCell<Vec<Action>>> = Default::default();
        let act = std::rc::Rc::new(act);
        {
            let actions = actions.clone();
            let act = act.clone();
            ui.on_chose(move |id| {
                let action = if id < 0 {
                    Some(Action::Quit)
                } else {
                    actions.borrow().get(id as usize).cloned()
                };
                if let Some(action) = action {
                    act(action);
                }
            });
        }
        // Windows and Linux: a click on the icon opens the window; the menu is on right-click.
        ui.on_opened(move || act(Action::Window));
        ui.show()?;
        Ok(Tray {
            ui,
            actions,
            shown: Default::default(),
        })
    }

    /// Shows `menu`, unless it's what's shown already.
    pub fn show(&self, menu: &Menu) {
        if self.shown.borrow().as_ref() == Some(menu) {
            return;
        }
        let mut actions = Vec::new();
        let mut lines = |lines: &[Line]| -> slint::ModelRc<TrayLine> {
            let rows: Vec<TrayLine> = lines
                .iter()
                .map(|line| {
                    let id = match &line.action {
                        Some(action) => {
                            actions.push(action.clone());
                            actions.len() as i32 - 1
                        }
                        None => -2,
                    };
                    TrayLine {
                        label: system_label(&line.label).into(),
                        enabled: line.action.is_some(),
                        id,
                    }
                })
                .collect();
            slint::ModelRc::new(slint::VecModel::from(rows))
        };
        // Sections: [problem], [needs], actions, quit (the last one is drawn by the component itself).
        let body: Vec<&Vec<Line>> = menu
            .sections
            .iter()
            .take(menu.sections.len().saturating_sub(1))
            .collect();
        let (top, middle, act) = match body.len() {
            3 => (body[0].as_slice(), body[1].as_slice(), body[2].as_slice()),
            2 => (body[0].as_slice(), &[][..], body[1].as_slice()),
            1 => (&[][..], &[][..], body[0].as_slice()),
            _ => (&[][..], &[][..], &[][..]),
        };
        self.ui.set_has_top(!top.is_empty());
        self.ui.set_has_middle(!middle.is_empty());
        self.ui.set_top(lines(top));
        self.ui.set_middle(lines(middle));
        self.ui.set_actions(lines(act));
        self.ui.set_sites(lines(&menu.sites));
        self.ui
            .set_sites_label(system_label(&menu.sites_label).into());
        if let Some(quit) = menu.sections.last().and_then(|s| s.first()) {
            self.ui.set_quit_label(system_label(&quit.label).into());
        }
        self.ui.set_tip(menu.tooltip.clone().into());
        *self.actions.borrow_mut() = actions;
        *self.shown.borrow_mut() = Some(menu.clone());
    }
}
