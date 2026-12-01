//! Tugas & Ujian (`TasksScreen` in src/app/screens/tasks.tsx): everything still ahead in one list, ordered by
//! the moment each runs out and grouped by WIB week, an exam period with no day yet as one quiet line where it
//! falls (on top while it's on), and Done. The list itself is `crates/core`'s (`todo`), so it counts as the
//! sidebar does.

pub mod rows;
pub mod slint_rows;
pub mod world;

use crate::vm::{self, Lang};
use crate::{AppWindow, Route, TasksPage};
use edunex_core::strings::Var;
use edunex_core::todo::{TodoGroup, TodoItem, late_task, todo_count, todo_for_course, todo_group};
use rows::{Item, Meta, Row, RowAction, done_task_row, past_exam_row, todo_row};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use world::{Connection, Words, World, facts_label};

/// What the Student picked on this screen, kept while the app runs (Electron keeps it per window).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TasksState {
    /// "Selesai" is picked.
    pub done: bool,
    /// The course filter; None: "Semua".
    pub course: Option<String>,
    /// Period lines the Student opened or closed against their default.
    pub toggled: HashSet<String>,
    /// "1 ditunda · Tampilkan" opened.
    pub put_off_open: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub label: String,
    pub code: Option<String>,
    pub color: Option<vm::ColorId>,
    pub on: bool,
}

/// Late rows put off: "1 ditunda · Tampilkan", and the rows once shown.
#[derive(Clone, Debug, PartialEq)]
pub struct PutOff {
    pub label: String,
    pub count: String,
    pub toggle: String,
    pub open: bool,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: String,
    /// None: a list with no heading (the exam period going on, on top).
    pub title: Option<String>,
    /// The list's name for a screen reader: its heading, or "Ujian" for a list with none.
    pub label: String,
    pub count: Option<usize>,
    pub items: Vec<Item>,
    pub put_off: Option<PutOff>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmptyIcon {
    CheckCircle,
    ListChecks,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Empty {
    pub icon: EmptyIcon,
    pub title: String,
    pub hint: Option<String>,
    /// "Tampilkan semua" (a course picked) or "Coba lagi".
    pub button: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// Edunex's Tasks are on their way: placeholders.
    Loading,
    Lists {
        top: Vec<Group>,
        empty: Option<Empty>,
        groups: Vec<Group>,
        /// Signed out of SIX: SIX's exam timetable is missing, and the way to it.
        no_six: Option<(String, String)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct TasksView {
    pub title: String,
    pub show_label: String,
    pub open_label: String,
    pub done_label: String,
    pub done: bool,
    pub filter_label: String,
    /// "Semua" first, then each course with something in either segment; shown with two or more courses.
    pub chips: Vec<Chip>,
    pub body: Body,
}

/// The screen's words and rows for the Student's picks (`TasksScreen`).
pub fn view(world: &World, lang: Lang, state: &TasksState) -> TasksView {
    let w = Words::new(lang, world.now);
    let title = w.t("nav.tasks");
    let course = state.course.as_deref();
    let Some(todo) = world.todo() else {
        let body = match world.edunex {
            Connection::Connecting | Connection::Live => Body::Loading,
            state => Body::Lists {
                top: vec![],
                empty: Some(Empty {
                    icon: EmptyIcon::ListChecks,
                    title: w.t("tasks.unavailable"),
                    hint: None,
                    button: (!matches!(state, Connection::Expired | Connection::SignedOut))
                        .then(|| w.t("action.tryAgain")),
                }),
                groups: vec![],
                no_six: None,
            },
        };
        return TasksView {
            title,
            show_label: w.t("tasks.show"),
            open_label: w.t("tasks.filter.open"),
            done_label: w.t("tasks.filter.done"),
            done: state.done,
            filter_label: w.t("tasks.filter.course"),
            chips: vec![],
            body,
        };
    };
    let now = todo.now;
    let w = Words::new(lang, now);
    let items = todo_for_course(&todo.items, course);
    let mine = |code: &str| course.is_none_or(|c| c == code);
    let handed_in: Vec<_> = todo
        .done
        .handed_in
        .iter()
        .filter(|t| mine(&t.course_code))
        .collect();
    let past: Vec<_> = todo
        .done
        .past_exams
        .iter()
        .filter(|p| mine(&p.exam.course_code))
        .collect();
    let closed: Vec<_> = todo
        .done
        .closed
        .iter()
        .filter(|t| mine(&t.course_code))
        .collect();
    let declined: Vec<_> = todo
        .done
        .not_handing_in
        .iter()
        .filter(|t| mine(&t.course_code))
        .collect();
    let done_count = handed_in.len() + past.len() + closed.len() + declined.len();

    // Courses with something in either segment, for the filter.
    let mut codes: HashSet<&str> = HashSet::new();
    codes.extend(todo.items.iter().filter_map(TodoItem::course));
    codes.extend(todo.exams.iter().map(|e| e.course_code.as_str()));
    codes.extend(
        todo.done
            .handed_in
            .iter()
            .chain(&todo.done.closed)
            .chain(&todo.done.not_handing_in)
            .map(|t| t.course_code.as_str()),
    );
    let with_items: Vec<_> = world
        .courses
        .iter()
        .filter(|c| codes.contains(c.code.as_str()))
        .collect();
    let chips = if with_items.len() > 1 {
        std::iter::once(Chip {
            label: w.t("tasks.filter.all"),
            code: None,
            color: None,
            on: course.is_none(),
        })
        .chain(with_items.iter().map(|c| Chip {
            label: c.code.clone(),
            code: Some(c.code.clone()),
            color: Some(c.color),
            on: course == Some(c.code.as_str()),
        }))
        .collect()
    } else {
        vec![]
    };

    let row_of = |item: &TodoItem| {
        todo_row(
            world,
            &w,
            now,
            item,
            Meta::Course,
            state.toggled.contains(item.key()),
        )
    };
    let body = if state.done {
        let groups = done_groups(
            world,
            &w,
            now,
            &todo.exams,
            &handed_in,
            &declined,
            &past,
            &closed,
        );
        Body::Lists {
            top: vec![],
            empty: (done_count == 0).then(|| Empty {
                icon: EmptyIcon::CheckCircle,
                title: w.t("tasks.noneDone"),
                hint: None,
                button: None,
            }),
            groups: if done_count == 0 { vec![] } else { groups },
            no_six: None,
        }
    } else {
        // An exam period going on sits on top: everything this week happens inside it.
        let (during, rest): (Vec<&TodoItem>, Vec<&TodoItem>) = items.iter().partition(|i| {
            matches!(
                i,
                TodoItem::Period {
                    state: edunex_core::todo::PeriodState::During,
                    ..
                }
            )
        });
        let put_off: Vec<_> = todo
            .put_off
            .iter()
            .filter(|(item, _)| mine(item.course().unwrap_or("")))
            .collect();
        let nothing = todo_count(&items) == 0 && put_off.is_empty();
        let top = if during.is_empty() {
            vec![]
        } else {
            vec![Group {
                id: "during".into(),
                title: None,
                label: w.t("exams.title"),
                count: None,
                items: during.iter().map(|i| row_of(i)).collect(),
                put_off: None,
            }]
        };
        let (empty, groups) = if nothing {
            let empty = Empty {
                icon: EmptyIcon::CheckCircle,
                title: match course {
                    Some(code) => w.tv("tasks.noneForCourse", &[("code", Var::Str(code.into()))]),
                    None => w.t("tasks.empty.title"),
                },
                hint: course.is_none().then(|| w.t("tasks.empty.hint")),
                button: course.is_some().then(|| w.t("tasks.showAll")),
            };
            // What's still to know though nothing is to do: an exam period ahead, an exam with no date.
            let groups = if rest.is_empty() {
                vec![]
            } else {
                vec![Group {
                    id: "rest".into(),
                    title: None,
                    label: w.t("exams.title"),
                    count: None,
                    items: rest.iter().map(|i| row_of(i)).collect(),
                    put_off: None,
                }]
            };
            (Some(empty), groups)
        } else {
            let groups = TodoGroup::ALL
                .iter()
                .filter_map(|&group| {
                    let mine: Vec<TodoItem> = rest
                        .iter()
                        .filter(|i| todo_group(i, now) == group)
                        .map(|i| (*i).clone())
                        .collect();
                    let overdue = group == TodoGroup::Overdue;
                    if mine.is_empty() && !(overdue && !put_off.is_empty()) {
                        return None;
                    }
                    let count = todo_count(&mine);
                    Some(Group {
                        id: format!("tasks-{}", group_id(group)),
                        title: Some(w.t(group.title())),
                        label: w.t(group.title()),
                        count: (count > 0).then_some(count),
                        items: mine.iter().map(&row_of).collect(),
                        put_off: (overdue && !put_off.is_empty()).then(|| PutOff {
                            label: w.t("snooze.list"),
                            count: w.tv("snooze.count", &[("count", Var::from(put_off.len()))]),
                            toggle: w.t(if state.put_off_open {
                                "snooze.hideList"
                            } else {
                                "snooze.showList"
                            }),
                            open: state.put_off_open,
                            rows: put_off
                                .iter()
                                .map(|(item, entry)| put_off_row(&w, item, entry))
                                .collect(),
                        }),
                    })
                })
                .collect();
            (None, groups)
        };
        let no_six = (world.six == Connection::SignedOut && course.is_none()).then(|| {
            (
                w.t("tasks.examsNoSix"),
                w.tv("action.signInTo", &[("source", Var::Str("SIX".into()))]),
            )
        });
        Body::Lists {
            top,
            empty,
            groups,
            no_six,
        }
    };
    TasksView {
        title,
        show_label: w.t("tasks.show"),
        open_label: format!("{} {}", w.t("tasks.filter.open"), todo_count(&items)),
        done_label: format!("{} {done_count}", w.t("tasks.filter.done")),
        done: state.done,
        filter_label: w.t("tasks.filter.course"),
        chips,
        body,
    }
}

fn group_id(group: TodoGroup) -> &'static str {
    match group {
        TodoGroup::Overdue => "overdue",
        TodoGroup::ThisWeek => "thisWeek",
        TodoGroup::NextWeek => "nextWeek",
        TodoGroup::Later => "later",
        TodoGroup::Undated => "undated",
    }
}

/// A late Task put off: what it is, when it's back, and the way to bring it back now (`PutOffRow`).
fn put_off_row(w: &Words, item: &TodoItem, entry: &edunex_core::models::SnoozeEntry) -> Row {
    let title = late_task(item).map(|t| t.title.clone()).unwrap_or_default();
    let when = w.f.due_label(entry.until);
    let back = if entry.reason.as_deref() == Some("change") {
        w.tv("snooze.untilChange", &[("when", Var::Str(when))])
    } else {
        w.tv("snooze.until", &[("when", Var::Str(when))])
    };
    let course = item.course().unwrap_or("").to_string();
    Row {
        key: format!("putoff:{}", item.key()),
        go: None,
        tag: None,
        said: facts_label(&[&title, &course, &back]),
        title: title.clone(),
        code: None,
        color: "cyan",
        facts: vec![course, back]
            .into_iter()
            .filter(|f| !f.is_empty())
            .collect(),
        notes: vec![],
        chip: None,
        when: None,
        action: Some(RowAction::Wake {
            label: w.tv("snooze.wakeFor", &[("title", Var::Str(title))]),
            text: w.t("snooze.wake"),
            key: entry.id.clone(),
        }),
    }
}

/// Done: handed in, not handing in, past exams, closed; each newest first (`DoneGroups`).
#[allow(clippy::too_many_arguments)]
pub fn done_groups(
    world: &World,
    w: &Words,
    now: f64,
    exams: &[edunex_core::exams::Exam],
    handed_in: &[&edunex_core::models::Task],
    declined: &[&edunex_core::models::Task],
    past: &[&edunex_core::todo::PastExam],
    closed: &[&edunex_core::models::Task],
) -> Vec<Group> {
    let tasks = |list: &[&edunex_core::models::Task]| -> Vec<Item> {
        list.iter()
            .map(|t| Item::Row(done_task_row(world, w, now, t, exams, Meta::Course)))
            .collect()
    };
    [
        ("submitted", "tasks.group.submitted", tasks(handed_in)),
        ("notHandingIn", "tasks.group.notHandingIn", tasks(declined)),
        (
            "pastExams",
            "tasks.group.pastExams",
            past.iter()
                .map(|p| Item::Row(past_exam_row(world, w, p, Meta::Course)))
                .collect(),
        ),
        ("closed", "tasks.group.closed", tasks(closed)),
    ]
    .into_iter()
    .filter(|(_, _, items)| !items.is_empty())
    .map(|(id, key, items)| Group {
        id: format!("tasks-{id}"),
        title: Some(w.t(key)),
        label: w.t(key),
        count: Some(items.len()),
        items,
        put_off: None,
    })
    .collect()
}

thread_local! {
    static STATE: RefCell<TasksState> = RefCell::default();
    static LANG: Cell<Lang> = const { Cell::new(Lang::Id) };
    static WIRED: Cell<bool> = const { Cell::new(false) };
}

/// Puts the screen on its page, in `lang`.
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    // Tugas & Ujian comes first in show_all: it keeps the snapshot for the Task and exam pages too.
    World::take(data);
    LANG.with(|l| l.set(lang));
    wire(window);
    start_on_route(window);
    render(window);
}

/// `EDUNEX_ROUTE=<screen>[:<key>]` (`tasks:done` for Done, `task:117003`, `exam:DK4073-UTS`): the window
/// starts there, for pictures (`--screenshot`); `BAKEOFF_SCROLL=<0–1>` scrolls these screens that far.
fn start_on_route(window: &AppWindow) {
    thread_local! {
        static STARTED: Cell<bool> = const { Cell::new(false) };
    }
    if STARTED.with(|s| s.replace(true)) {
        return;
    }
    let Ok(route) = std::env::var("EDUNEX_ROUTE") else {
        return;
    };
    let (screen, key) = route.split_once(':').unwrap_or((route.as_str(), ""));
    let (screen, key) = if screen == "tasks" {
        if key == "done" {
            STATE.with(|s| s.borrow_mut().done = true);
        }
        ("tasks".to_string(), String::new())
    } else {
        (screen.to_string(), key.to_string())
    };
    let scroll: f32 = std::env::var("BAKEOFF_SCROLL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let weak = window.as_weak();
    // After the window has wired its routes (main wires them once the screens are first shown).
    slint::Timer::single_shot(std::time::Duration::from_millis(100), move || {
        if let Some(w) = weak.upgrade() {
            w.global::<Route>()
                .invoke_go(screen.as_str().into(), key.as_str().into(), "".into());
            w.global::<TasksPage>().set_scroll_share(scroll);
            w.global::<crate::TaskPage>().set_scroll_share(scroll);
            w.global::<crate::ExamPage>().set_scroll_share(scroll);
        }
    });
}

fn render(window: &AppWindow) {
    let lang = LANG.with(Cell::get);
    let state = STATE.with(|s| s.borrow().clone());
    let view = view(&World::current(), lang, &state);
    slint_rows::put_tasks(&window.global::<TasksPage>(), &view);
}

fn wire(window: &AppWindow) {
    if WIRED.with(|w| w.replace(true)) {
        return;
    }
    let page = window.global::<TasksPage>();
    let change = |window: &AppWindow, f: &dyn Fn(&mut TasksState)| {
        STATE.with(|s| f(&mut s.borrow_mut()));
        render(window);
    };
    let weak = window.as_weak();
    page.on_pick_show(move |done| {
        if let Some(w) = weak.upgrade() {
            change(&w, &|s| s.done = done);
        }
    });
    let weak = window.as_weak();
    page.on_pick_course(move |code| {
        if let Some(w) = weak.upgrade() {
            let code = (!code.is_empty()).then(|| code.to_string());
            change(&w, &|s| s.course = code.clone());
        }
    });
    let weak = window.as_weak();
    page.on_toggle_period(move |key| {
        if let Some(w) = weak.upgrade() {
            let key = key.to_string();
            change(&w, &|s| {
                if !s.toggled.remove(&key) {
                    s.toggled.insert(key.clone());
                }
            });
        }
    });
    let weak = window.as_weak();
    page.on_toggle_put_off(move || {
        if let Some(w) = weak.upgrade() {
            change(&w, &|s| s.put_off_open = !s.put_off_open);
        }
    });
    let weak = window.as_weak();
    page.on_empty_action(move || {
        if let Some(w) = weak.upgrade() {
            // "Tampilkan semua" with a course picked; "Coba lagi" asks the engine (none in the demo).
            if STATE.with(|s| s.borrow().course.is_some()) {
                change(&w, &|s| s.course = None);
            } else {
                eprintln!("tasks: would refresh Edunex (no engine in the desktop yet)");
            }
        }
    });
    let weak = window.as_weak();
    page.on_open_row(move |screen, key| {
        if let Some(w) = weak.upgrade() {
            w.global::<Route>().invoke_go(screen, key, "".into());
        }
    });
    page.on_row_action(|kind, key| match kind.as_str() {
        "snooze" => eprintln!("tasks: would open the snooze menu for {key} (local.snoozes)"),
        "wake" => eprintln!("tasks: would wake snooze {key} (local.snoozes)"),
        "mark" => eprintln!("tasks: would mark the Edunex window {key} done (local.examMarks)"),
        "unmark" => eprintln!("tasks: would unmark the exam {key} (local.examMarks)"),
        _ => {}
    });
    page.on_sign_in_six(|| eprintln!("tasks: would open SIX's sign-in window"));
}

#[cfg(test)]
mod tests;
