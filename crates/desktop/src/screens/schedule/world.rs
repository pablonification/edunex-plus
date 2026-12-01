//! What Jadwal, Presensi and Nilai read: the datasets as `crates/core`'s models, the sources' states, the
//! Student's settings, the term's courses (one name and one color each, as the sidebar shows them), and the
//! words and times in one language. Every read goes through [`World::of`], so when `vm::Data` gives the
//! engine's snapshot instead of the demo's file, only [`root`] changes.

use crate::vm::{self, Lang};
use edunex_core::format::Format;
use edunex_core::models::Settings;
use edunex_core::strings::{Var, translate};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::rc::Rc;

/// The snapshot as JSON. `vm::Data` keeps its datasets private on this branch, so this reads the demo's file
/// (the same one `vm::Data::load` reads); once `vm::Data::dataset` is public, it reads `data` instead.
fn root(_data: &vm::Data) -> Rc<Value> {
    thread_local! {
        static ROOT: Rc<Value> = Rc::new(serde_json::from_str(vm::SNAPSHOT).expect("the snapshot is JSON"));
    }
    ROOT.with(Rc::clone)
}

/// A source's connection, as the status feed says it (`SourceState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Live,
    Connecting,
    Offline,
    Expired,
    SignedOut,
}

impl Connection {
    pub fn of(state: &str) -> Connection {
        match state {
            "live" => Connection::Live,
            "connecting" => Connection::Connecting,
            "offline" => Connection::Offline,
            "expired" => Connection::Expired,
            _ => Connection::SignedOut,
        }
    }
}

/// One of the term's courses, as the sidebar shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TermCourse {
    pub code: String,
    pub name: String,
    pub color: vm::ColorId,
}

/// The snapshot as the three screens read it. Tests build one from any JSON (`from_json`), so each state in
/// docs/scenarios.md is one edit of the demo's.
#[derive(Clone, Debug)]
pub struct World {
    root: Rc<Value>,
    pub now: f64,
    pub courses: Vec<TermCourse>,
}

impl World {
    pub fn of(data: &vm::Data) -> World {
        World::from_root(root(data))
    }

    #[cfg(test)]
    pub fn from_json(json: &Value) -> World {
        World::from_root(Rc::new(json.clone()))
    }

    /// The demo's snapshot as JSON, to edit into a scenario.
    #[cfg(test)]
    pub fn demo_json() -> Value {
        serde_json::from_str(vm::SNAPSHOT).expect("the snapshot is JSON")
    }

    fn from_root(root: Rc<Value>) -> World {
        let derived = &root["derived"];
        let colors = &derived["courseColors"];
        let courses = derived["termCourses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let code = c["code"].as_str()?;
                Some(TermCourse {
                    code: code.into(),
                    name: c["name"].as_str().unwrap_or(code).into(),
                    color: color_id(colors[code].as_str().unwrap_or("")),
                })
            })
            .collect();
        World {
            now: root["now"].as_f64().expect("the snapshot has its moment"),
            courses,
            root,
        }
    }

    /// A dataset's raw value (`Null` when there's none yet).
    pub fn raw(&self, name: &str) -> &Value {
        self.root["datasets"]
            .as_array()
            .and_then(|all| all.iter().find(|d| d["name"] == name))
            .map(|d| &d["value"])
            .unwrap_or(&Value::Null)
    }

    /// A dataset as the core's model; None when there's none yet (or it doesn't read, which is said on stderr).
    pub fn dataset<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        let value = self.raw(name);
        if value.is_null() {
            return None;
        }
        match serde_json::from_value(value.clone()) {
            Ok(v) => Some(v),
            Err(error) => {
                eprintln!("the snapshot's {name} doesn't read ({error})");
                None
            }
        }
    }

    /// A source's connection ("edunex", "six", "itb").
    pub fn source(&self, source: &str) -> Connection {
        self.root["statuses"]
            .as_array()
            .and_then(|all| all.iter().find(|s| s["source"] == source))
            .and_then(|s| s["state"].as_str())
            .map_or(Connection::SignedOut, Connection::of)
    }

    /// The SIX page among `datasets`' that changed while the rest of SIX reads (`useChangedPage`): that page's
    /// datasets. None signed out of SIX, or when no page of theirs changed.
    pub fn changed_page(&self, datasets: &[&str]) -> Option<Vec<String>> {
        if self.source("six") == Connection::SignedOut {
            return None;
        }
        let six = self.root["statuses"]
            .as_array()?
            .iter()
            .find(|s| s["source"] == "six")?;
        six["changedPages"].as_array()?.iter().find_map(|page| {
            let names: Vec<String> = page["datasets"]
                .as_array()?
                .iter()
                .filter_map(|n| n.as_str().map(String::from))
                .collect();
            names
                .iter()
                .any(|n| datasets.contains(&n.as_str()))
                .then_some(names)
        })
    }

    /// When a dataset was last read (ms), if it was.
    pub fn fetched_at(&self, name: &str) -> Option<f64> {
        self.root["datasets"]
            .as_array()?
            .iter()
            .find(|d| d["name"] == name)?["fetchedAt"]
            .as_f64()
    }

    /// Marks a SIX page as changed in a JSON snapshot (tests: "SIX changed").
    #[cfg(test)]
    pub fn with_changed_page(json: &mut Value, datasets: &[&str]) {
        if let Some(all) = json["statuses"].as_array_mut() {
            for s in all.iter_mut().filter(|s| s["source"] == "six") {
                s["changedPages"] =
                    serde_json::json!([{ "datasets": datasets, "detail": "layout" }]);
            }
        }
    }

    #[allow(dead_code)] // Presensi's and Nilai's.
    pub fn settings(&self) -> Option<Settings> {
        serde_json::from_value(self.root["settings"].clone()).ok()
    }

    pub fn course(&self, code: &str) -> Option<&TermCourse> {
        self.courses.iter().find(|c| c.code == code)
    }

    /// A course's one name (`useCourseNames`): the term's, else the given fallback, else its code.
    pub fn name(&self, code: &str, fallback: Option<&str>) -> String {
        self.course(code)
            .map(|c| c.name.clone())
            .or_else(|| fallback.map(String::from))
            .unwrap_or_else(|| code.to_string())
    }

    /// A course's color; None for a course the app doesn't know (its mark is an outline).
    pub fn color(&self, code: &str) -> Option<vm::ColorId> {
        self.course(code).map(|c| c.color)
    }

    /// Sets a dataset (or removes it with `Null`): for tests that turn the demo into a scenario.
    #[cfg(test)]
    pub fn with_dataset(json: &mut Value, name: &str, value: Value) {
        let all = json["datasets"].as_array_mut().expect("datasets");
        all.retain(|d| d["name"] != name);
        if !value.is_null() {
            all.push(serde_json::json!({ "name": name, "value": value }));
        }
    }

    /// Sets a source's state in a JSON snapshot (tests).
    #[cfg(test)]
    pub fn with_source(json: &mut Value, source: &str, state: &str) {
        if let Some(all) = json["statuses"].as_array_mut() {
            for s in all.iter_mut().filter(|s| s["source"] == source) {
                s["state"] = Value::String(state.into());
            }
        }
    }
}

fn color_id(id: &str) -> vm::ColorId {
    const PALETTE: [&str; 10] = [
        "cyan", "indigo", "berry", "blue", "orchid", "magenta", "purple", "pink", "plum", "violet",
    ];
    PALETTE.iter().copied().find(|c| *c == id).unwrap_or("cyan")
}

/// The core's language for the shell's.
pub fn lang(lang: Lang) -> edunex_core::Lang {
    match lang {
        Lang::Id => edunex_core::Lang::Id,
        Lang::En => edunex_core::Lang::En,
    }
}

/// Words and times in one language at one moment (`useT` and `useFormat`), on a computer set to WIB.
pub struct Words {
    pub lang: edunex_core::Lang,
    pub f: Format,
}

impl Words {
    pub fn new(language: Lang, now: f64) -> Words {
        let lang = lang(language);
        Words {
            lang,
            f: Format::wib(lang, now),
        }
    }

    pub fn t(&self, key: &str) -> String {
        asked(key);
        translate(self.lang, key, &[])
    }

    pub fn tv(&self, key: &str, vars: &[(&str, Var)]) -> String {
        asked(key);
        translate(self.lang, key, vars)
    }
}

#[cfg(test)]
thread_local! {
    /// Every key the screens asked for while a test ran: each React key must be one of them.
    pub static ASKED: std::cell::RefCell<std::collections::BTreeSet<String>> = Default::default();
}

#[cfg(test)]
fn asked(key: &str) {
    ASKED.with(|a| a.borrow_mut().insert(key.to_string()));
}

#[cfg(not(test))]
fn asked(_: &str) {}

/// `factsLabel`: the facts as one line, joined with " · ", blanks dropped, so it never starts, ends or doubles
/// the separator.
pub fn facts_label(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A string var.
pub fn s(text: impl Into<String>) -> Var {
    Var::Str(text.into())
}

/// A number var.
pub fn n(value: f64) -> Var {
    Var::Num(value)
}

/// `EDUNEX_ROUTE=<screen>` (a development hook for pictures): the window starts on that screen. Set once,
/// on the first `show`, before the Route is wired (so it doesn't enter Back's history).
pub fn start_route(window: &crate::AppWindow) {
    use slint::ComponentHandle;
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    let Ok(screen) = std::env::var("EDUNEX_ROUTE") else {
        return;
    };
    if !crate::route::ROUTES.contains(&screen.as_str()) {
        return;
    }
    let route = window.global::<crate::Route>();
    route.set_screen(screen.as_str().into());
    if let Ok(tab) = std::env::var("EDUNEX_TAB") {
        route.set_tab(tab.into());
    }
    window.set_selected(crate::route::sidebar_place(&screen).map_or(-1, |p| p as i32));
}
