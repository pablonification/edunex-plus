//! The course page (src/app/screens/course.tsx): one course's header, what it means now, and its tabs. The words
//! and rows come from `course/view.rs`. Opening a material or a link only says what it would open (`open`): pages
//! and files open in the webview window later.

#[cfg(test)]
mod tests;
pub mod view;

use crate::screens::home::view::Pip;
use crate::ui::{course_color, model};
use crate::vm::{self, Lang};
use crate::{
    AppWindow, CourseAnnouncement, CourseEntry, CourseMaterial, CourseMeeting, CoursePage,
    CourseTab, CourseTask,
};
use edunex_core::models::{Task, TaskStatus};
use slint::{Color, ComponentHandle};
use std::cell::RefCell;
use std::collections::HashMap;
use view::{Course, Open};

thread_local! {
    /// The entry picked in each course's contents (by its id), kept while the window is open.
    static PICKED: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// A Task still to do: not handed in (or handed back), and not past its deadline (`isOpenTask`).
pub fn is_open_task(task: &Task, now: f64) -> bool {
    matches!(
        task.status,
        TaskStatus::NotStarted | TaskStatus::Draft | TaskStatus::Returned
    ) && task.due_at.is_none_or(|d| d > now)
}

/// What opening it would do, said on stderr (never a real host from here).
pub fn open(what: &Open) {
    match what {
        Open::File { url, name } => eprintln!("course: would open the file {name} ({url})"),
        Open::Page(url) => eprintln!("course: would open {url}"),
        Open::Route { screen, key, tab } => eprintln!("course: would go to {screen} {key} {tab}"),
    }
}

fn task(t: &view::TaskRow) -> CourseTask {
    CourseTask {
        title: t.title.clone().into(),
        meta: t.meta.clone().into(),
        status: t.status.clone().into(),
        tone: t.tone.index(),
    }
}

fn show_entry(page: &CoursePage, modules: &view::Modules, i: usize) {
    let Some(detail) = modules.details.get(i) else {
        return;
    };
    page.set_picked(i as i32);
    page.set_entry_heading(detail.heading.clone().into());
    page.set_entry_sub(detail.sub.clone().unwrap_or_default().into());
    page.set_entry_tasks(model(detail.tasks.iter().map(task).collect()));
    page.set_materials(model(
        detail
            .materials
            .iter()
            .map(|m| CourseMaterial {
                title: m.title.clone().into(),
                what: m.what.clone().into(),
                posted: m.posted.clone().into(),
                note: m.note.clone().unwrap_or_default().into(),
                button: m.button.clone().unwrap_or_default().into(),
                said: m.said.clone().into(),
            })
            .collect(),
    ));
}

/// `EDUNEX_COURSE=<code>` (with `EDUNEX_TAB`), a development hook for pictures: the window starts on that course's
/// page, once, before Back has any history.
fn start_on_course(window: &AppWindow) {
    thread_local! {
        static DONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if DONE.with(|d| d.replace(true)) {
        return;
    }
    let Ok(code) = std::env::var("EDUNEX_COURSE") else {
        return;
    };
    let route = window.global::<crate::Route>();
    route.set_screen("course".into());
    route.set_key(code.into());
    route.set_tab(std::env::var("EDUNEX_TAB").unwrap_or_default().into());
    window.set_selected(-1);
}

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    start_on_course(window);
    let route = window.global::<crate::Route>();
    if route.get_screen() != "course" {
        return;
    }
    let code = route.get_key().to_string();
    let tab = route.get_tab().to_string();
    let page = window.global::<CoursePage>();
    let picked = PICKED.with(|p| p.borrow().get(&code).cloned());
    let view = match view::course(data, lang, &code, &tab, picked.as_deref()) {
        Course::Loading => {
            page.set_state(0);
            return;
        }
        Course::NotFound(text) => {
            page.set_state(1);
            page.set_title(text.into());
            return;
        }
        Course::Page(view) => view,
    };
    page.set_state(2);
    page.set_title(view.name.clone().into());
    page.set_code(view.code.clone().into());
    let (known, light, dark) = match view.color {
        Some(id) => {
            let (l, d) = course_color(id);
            (true, l, d)
        }
        None => (false, Color::default(), Color::default()),
    };
    page.set_known(known);
    page.set_light(light);
    page.set_dark(dark);
    // The lecturer has their own icon at the end of the class line.
    let lecturer = data
        .typed::<std::collections::BTreeMap<String, edunex_core::models::CourseOutline>>(
            "edunex.outline",
        )
        .and_then(|o| o.get(&code).and_then(|o| o.lecturer.clone()))
        .unwrap_or_default();
    let facts: Vec<&str> = view
        .facts
        .iter()
        .map(String::as_str)
        .filter(|f| *f != lecturer)
        .collect();
    page.set_facts(facts.join(" · ").into());
    page.set_lecturer(lecturer.into());
    let budget = view.budget.as_ref();
    page.set_pips(model(
        budget
            .map(|b| {
                b.pips
                    .iter()
                    .map(|p| match p {
                        Pip::Used => 0,
                        Pip::Left => 1,
                        Pip::Over => 2,
                        Pip::Estimate => 3,
                    })
                    .collect()
            })
            .unwrap_or_default(),
    ));
    page.set_full(budget.is_some_and(|b| b.full));
    page.set_budget_word(budget.map(|b| b.word.clone()).unwrap_or_default().into());
    page.set_budget_tone(budget.map_or(0, |b| b.tone.index()));
    page.set_budget_why(budget.map(|b| b.why.clone()).unwrap_or_default().into());
    let risk = view.risk.as_ref();
    page.set_risk(risk.is_some());
    page.set_risk_danger(risk.is_some_and(|r| r.danger));
    page.set_risk_title(risk.map(|r| r.title.clone()).unwrap_or_default().into());
    page.set_risk_line(risk.map(|r| r.line.clone()).unwrap_or_default().into());
    page.set_risk_button(risk.map(|r| r.button.clone()).unwrap_or_default().into());
    page.set_risk_snooze(risk.map(|r| r.snooze.clone()).unwrap_or_default().into());
    page.set_next(view.next.clone().unwrap_or_default().into());
    page.set_more(view.more.clone().into());
    page.set_tabs(model(
        view.tabs
            .iter()
            .map(|t| CourseTab {
                label: t.label.clone().into(),
                count: t.count.map(|n| n.to_string()).unwrap_or_default().into(),
            })
            .collect(),
    ));
    page.set_tab(view.tab as i32);
    let modules = &view.modules;
    page.set_contents_label(modules.contents_label.clone().into());
    page.set_entries(model(
        modules
            .entries
            .iter()
            .map(|e| CourseEntry {
                label: e.label.clone().into(),
                title: e.title.clone().into(),
                heading: e.heading.clone().unwrap_or_default().into(),
                unopened: e.unopened.clone().unwrap_or_default().into(),
                facts: e.facts.clone().into(),
                open_tasks: e.open_tasks.clone().unwrap_or_default().into(),
                new: e.new.clone().unwrap_or_default().into(),
                empty: e.empty,
            })
            .collect(),
    ));
    page.set_tasks_label(modules.tasks_label.clone().into());
    page.set_materials_label(modules.materials_label.clone().into());
    page.set_modules_empty(modules.empty.clone().unwrap_or_default().into());
    show_entry(&page, modules, modules.picked);
    page.set_meetings_intro(view.meetings_intro.clone().unwrap_or_default().into());
    page.set_meetings(model(
        view.meetings
            .iter()
            .map(|m| CourseMeeting {
                day: m.day.clone().into(),
                time: m.time.clone().into(),
                title: m.title.clone().into(),
                placeholder: m.placeholder,
                facts: m.facts.clone().into(),
                status: m
                    .status
                    .as_ref()
                    .map(|(t, _)| t.clone())
                    .unwrap_or_default()
                    .into(),
                tone: m.status.as_ref().map_or(0, |(_, t)| t.index()),
                tag: m.tag,
                next: m.next,
                past: m.past,
            })
            .collect(),
    ));
    page.set_meetings_empty(view.meetings_empty.clone().unwrap_or_default().into());
    page.set_todo_title(view.todo_title.clone().into());
    page.set_todo(model(view.todo.iter().map(task).collect()));
    page.set_todo_empty(view.todo_empty.clone().unwrap_or_default().into());
    page.set_grades(view.grades.clone().into());
    page.set_announcements(model(
        view.announcements
            .iter()
            .map(|a| CourseAnnouncement {
                author: a.author.clone().into(),
                when: a.when.clone().into(),
                text: a.text.clone().into(),
                joint: a.joint.clone().unwrap_or_default().into(),
            })
            .collect(),
    ));
    page.set_announcements_empty(view.announcements_empty.clone().unwrap_or_default().into());

    let weak = window.as_weak();
    page.on_pressed(move |what, i| {
        let Some(w) = weak.upgrade() else { return };
        let i = i as usize;
        let go = |screen: &str, key: &str, tab: &str| {
            w.global::<crate::Route>()
                .invoke_go(screen.into(), key.into(), tab.into());
        };
        match what.as_str() {
            "tab" => {
                if let Some(tab) = view::TABS.get(i) {
                    w.global::<CoursePage>().set_tab(i as i32);
                    go("course", &view.code, tab);
                }
            }
            "entry" => {
                if let Some(entry) = view.modules.entries.get(i) {
                    PICKED.with(|p| p.borrow_mut().insert(view.code.clone(), entry.id.clone()));
                    show_entry(&w.global::<CoursePage>(), &view.modules, i);
                }
            }
            "material" => {
                let picked = w.global::<CoursePage>().get_picked() as usize;
                if let Some(target) = view
                    .modules
                    .details
                    .get(picked)
                    .and_then(|d| d.materials.get(i))
                    .and_then(|m| m.open.as_ref())
                {
                    open(target);
                }
            }
            "entry-task" | "todo" => {
                let picked = w.global::<CoursePage>().get_picked() as usize;
                let row = if what == "todo" {
                    view.todo.get(i)
                } else {
                    view.modules
                        .details
                        .get(picked)
                        .and_then(|d| d.tasks.get(i))
                };
                if let Some(Open::Route { screen, key, tab }) = row.map(|r| &r.open) {
                    go(screen, key, tab);
                }
            }
            "risk" => go("presence", "", ""),
            "more" => {
                if let Some((_, url)) = &view.open_edunex {
                    open(&Open::Page(url.clone()));
                }
            }
            _ => {}
        }
    });
}
