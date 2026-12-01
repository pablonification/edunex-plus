//! What Tugas & Ujian, a Task's page and an exam's page read (`src/app/schedule-data.ts`'s `useTodo` and
//! `useExams`): the snapshot's datasets (the engine's, or the demo's) as `crates/core`'s models, and the merged exam list, the one
//! list and Done worked out from them by `crates/core`. Course names and colors are the shell's (the same
//! `derived.termCourses` and `derived.courseColors` the sidebar reads), so a course looks the same everywhere.

use crate::vm::{self, Lang};
use edunex_core::exams::{Exam, ExamSources, merge_exams};
use edunex_core::format::Format;
use edunex_core::models::{
    AcademicCalendar, ClassSession, CourseOutline, DoneEntry, EdunexExam, ExamMark, Material,
    PresenceSession, SixStudent, SnoozeEntry, Task, TaskEdit, TaskThread,
};
use edunex_core::strings::{Var, translate};
use edunex_core::todo::{DoneLists, TodoInput, TodoItem, done_list, put_off_late, todo_list};
use edunex_desktop::data::Snapshot;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::BTreeMap;

/// One of the term's courses, as the sidebar shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct TermCourse {
    pub code: String,
    pub name: String,
    pub color: vm::ColorId,
    pub edunex_course_id: Option<f64>,
}

/// A source's connection, as the status feed says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Connection {
    Live,
    Connecting,
    Offline,
    Expired,
    SignedOut,
}

impl Connection {
    fn of(state: &str) -> Connection {
        match state {
            "live" => Connection::Live,
            "connecting" => Connection::Connecting,
            "offline" => Connection::Offline,
            "expired" => Connection::Expired,
            _ => Connection::SignedOut,
        }
    }
}

/// The datasets these screens read. `tasks` is None until Edunex's Tasks have arrived.
#[derive(Clone, Debug)]
pub struct World {
    pub now: f64,
    pub tasks: Option<Vec<Task>>,
    pub presence: BTreeMap<String, Vec<PresenceSession>>,
    pub threads: Vec<TaskThread>,
    pub edits: Vec<TaskEdit>,
    pub done: Vec<DoneEntry>,
    pub snoozes: Vec<SnoozeEntry>,
    pub marks: Vec<ExamMark>,
    pub schedule: Option<Vec<ClassSession>>,
    pub edunex_exams: Option<BTreeMap<String, Vec<EdunexExam>>>,
    pub outline: Option<BTreeMap<String, CourseOutline>>,
    pub materials: BTreeMap<String, Vec<Material>>,
    pub calendar: Option<AcademicCalendar>,
    pub student: Option<SixStudent>,
    pub account_name: String,
    pub courses: Vec<TermCourse>,
    pub edunex: Connection,
    pub six: Connection,
    /// Each course's attendance health, as the shell's Beranda has it (`derived.health`): the exam page's
    /// one line about attendance. `attendance.ts`'s health isn't ported to `crates/core` yet.
    pub health: Value,
}

fn dataset<T: DeserializeOwned>(snapshot: &Snapshot, name: &str) -> Option<T> {
    let value = snapshot.dataset(name)?;
    match serde_json::from_value(value.clone()) {
        Ok(v) => Some(v),
        Err(error) => {
            eprintln!("tasks: {name} doesn't read ({error})");
            None
        }
    }
}

thread_local! {
    /// The snapshot the window last drew: what the screens' own callbacks render from.
    static CURRENT: std::cell::RefCell<Option<World>> = const { std::cell::RefCell::new(None) };
}

impl World {
    /// The demo's snapshot (`scripts/rust/demo-snapshot.json`): the tests' data.
    pub fn demo() -> World {
        thread_local! {
            static DEMO: World = World::from_snapshot(&Snapshot::demo());
        }
        DEMO.with(Clone::clone)
    }

    /// Keeps what the window was handed (the engine's, or the demo's with `--demo`), for the callbacks.
    pub fn take(data: &vm::Data) -> World {
        let world = World::from_snapshot(data.snapshot());
        CURRENT.with(|c| *c.borrow_mut() = Some(world.clone()));
        world
    }

    /// What the window drew last, else the demo's.
    pub fn current() -> World {
        CURRENT
            .with(|c| c.borrow().clone())
            .unwrap_or_else(World::demo)
    }

    pub fn from_snapshot(snapshot: &Snapshot) -> World {
        let null = Value::Null;
        let derived = snapshot.derived.as_deref().unwrap_or(&null);
        let colors = &derived["courseColors"];
        let mut courses: Vec<TermCourse> = derived["termCourses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let code = c["code"].as_str()?;
                Some(TermCourse {
                    code: code.into(),
                    name: c["name"].as_str().unwrap_or(code).into(),
                    color: color_id(colors[code].as_str().unwrap_or("")),
                    edunex_course_id: c["edunex"]["courseId"].as_f64(),
                })
            })
            .collect();
        // Off the demo there's no `derived` yet (term-courses.ts and course-colors.ts aren't ported): SIX's
        // courses, then Edunex's, with the palette in order.
        if courses.is_empty() {
            let edunex = snapshot
                .dataset("edunex.courses")
                .cloned()
                .unwrap_or_default();
            let six = snapshot.dataset("six.courses").cloned().unwrap_or_default();
            for c in six
                .as_array()
                .into_iter()
                .flatten()
                .chain(edunex.as_array().into_iter().flatten())
            {
                let Some(code) = c["code"].as_str() else {
                    continue;
                };
                if courses.iter().any(|k| k.code == code) {
                    continue;
                }
                let id = edunex
                    .as_array()
                    .and_then(|all| all.iter().find(|e| e["code"] == code))
                    .and_then(|e| e["edunex"]["courseId"].as_f64());
                courses.push(TermCourse {
                    code: code.into(),
                    name: c["name"].as_str().unwrap_or(code).into(),
                    color: PALETTE[courses.len() % PALETTE.len()],
                    edunex_course_id: id,
                });
            }
        }
        let state = |source: &str| {
            snapshot
                .statuses
                .iter()
                .find(|s| s["source"] == source)
                .and_then(|s| s["state"].as_str())
                .map_or(Connection::SignedOut, Connection::of)
        };
        let account: Option<Value> = dataset(snapshot, "edunex.account");
        World {
            now: snapshot.now as f64,
            tasks: dataset(snapshot, "edunex.tasks"),
            presence: dataset(snapshot, "edunex.presence").unwrap_or_default(),
            threads: dataset(snapshot, "edunex.taskThreads").unwrap_or_default(),
            edits: dataset(snapshot, "edunex.taskEdits").unwrap_or_default(),
            done: dataset(snapshot, "local.done").unwrap_or_default(),
            snoozes: dataset(snapshot, "local.snoozes").unwrap_or_default(),
            marks: dataset(snapshot, "local.examMarks").unwrap_or_default(),
            schedule: dataset(snapshot, "six.schedule"),
            edunex_exams: dataset(snapshot, "edunex.exams"),
            outline: dataset(snapshot, "edunex.outline"),
            materials: dataset(snapshot, "edunex.materials").unwrap_or_default(),
            calendar: dataset(snapshot, "itb.calendar"),
            student: dataset(snapshot, "six.student"),
            account_name: account
                .and_then(|a| a["name"].as_str().map(String::from))
                .unwrap_or_default(),
            courses,
            edunex: state("edunex"),
            six: state("six"),
            health: derived["health"].clone(),
        }
    }

    pub fn course(&self, code: &str) -> Option<&TermCourse> {
        self.courses.iter().find(|c| c.code == code)
    }

    /// A course's color; one the app doesn't know gets the first of the palette, as the shell does.
    pub fn color(&self, code: &str) -> vm::ColorId {
        self.course(code).map_or("cyan", |c| c.color)
    }

    /// The term's exams (`useExams`); None until SIX or Edunex has said anything.
    pub fn exams(&self) -> Option<Vec<Exam>> {
        if self.schedule.is_none() && self.tasks.is_none() && self.edunex_exams.is_none() {
            return None;
        }
        let codes: Vec<String> = self.courses.iter().map(|c| c.code.clone()).collect();
        let term = self.student.as_ref().map(|s| s.term.clone());
        Some(merge_exams(&ExamSources {
            schedule: self.schedule.as_deref(),
            edunex_exams: self.edunex_exams.as_ref(),
            tasks: self.tasks.as_deref(),
            outline: self.outline.as_ref(),
            calendar: self.calendar.as_ref(),
            term: term.as_deref(),
            courses: (!codes.is_empty()).then_some(codes.as_slice()),
            now: self.now,
        }))
    }

    /// The one list, what's put off, Done and the exams (`useTodo`); None until Edunex's Tasks have arrived.
    pub fn todo(&self) -> Option<Todo> {
        let tasks = self.tasks.as_ref()?;
        // Minute precision, as the window works it out.
        let now = (self.now / 60_000.0).floor() * 60_000.0;
        let exams = self.exams().unwrap_or_default();
        let input = TodoInput {
            tasks,
            exams: &exams,
            marks: &self.marks,
            handled: &self.done,
            now,
        };
        let (items, put_off) = put_off_late(todo_list(&input), &self.snoozes, now);
        let done = done_list(&input);
        Some(Todo {
            items,
            put_off,
            done,
            exams,
            now,
        })
    }
}

/// Tugas & Ujian's one list and its Done (`Todo` in schedule-data.ts).
#[derive(Clone, Debug)]
pub struct Todo {
    pub items: Vec<TodoItem>,
    pub put_off: Vec<(TodoItem, SnoozeEntry)>,
    pub done: DoneLists,
    pub exams: Vec<Exam>,
    pub now: f64,
}

const PALETTE: [vm::ColorId; 10] = [
    "cyan", "indigo", "berry", "blue", "orchid", "magenta", "purple", "pink", "plum", "violet",
];

fn color_id(id: &str) -> vm::ColorId {
    PALETTE.iter().copied().find(|c| *c == id).unwrap_or("cyan")
}

/// The core's language for the shell's.
pub fn lang(lang: Lang) -> edunex_core::Lang {
    match lang {
        Lang::Id => edunex_core::Lang::Id,
        Lang::En => edunex_core::Lang::En,
    }
}

/// Words and times in one language at the snapshot's moment.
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
        translate(self.lang, key, &[])
    }

    pub fn tv(&self, key: &str, vars: &[(&str, Var)]) -> String {
        translate(self.lang, key, vars)
    }
}

/// `factsLabel`: the facts as one plain string, blanks dropped.
pub fn facts_label(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
