//! An exam's page (`ExamScreen` / `ExamPage` in src/app/screens/exam.tsx): what SIX, Edunex and ITB's
//! calendar each know about one exam, merged by `crates/core`; when and where, said plainly when SIX and
//! Edunex disagree; what to study; the official pages; and the term's other exams.

mod slint_exam;

use crate::screens::task::FileItem;
use crate::screens::tasks::rows::{Tone, exam_course_name, exam_kind_word, status_key};
use crate::screens::tasks::world::{Words, World};
use crate::vm::{self, Lang};
use crate::{AppWindow, ExamPage, Route};
use edunex_core::exams::{Exam, ExamKind, dated_days, exam_ahead, exam_kind};
use edunex_core::models::TaskStatus;
use edunex_core::strings::Var;
use edunex_core::tasks::{edunex_task_url, is_open_status, task_status};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};

/// One card under "Kapan dan di mana".
#[derive(Clone, Debug, PartialEq)]
pub enum Card {
    /// SIX's sitting: the official time and room, lifted a little.
    Class {
        label: String,
        day: String,
        time: String,
        length: String,
        room: Option<String>,
        no_room: String,
    },
    /// An Edunex exam.
    Edunex {
        label: String,
        day: String,
        time: Option<String>,
        title: Option<String>,
    },
    /// A take-home handed in as a Task: opens its page.
    TakeHome {
        label: String,
        chip: Option<(TaskStatus, String)>,
        day: String,
        due: Option<String>,
        link: String,
        link_sub: Option<String>,
        task_id: String,
    },
}

/// SIX and Edunex give a sitting different dates: said plainly, with a next step.
#[derive(Clone, Debug, PartialEq)]
pub struct Disagree {
    pub title: String,
    pub body: String,
    pub copy: String,
    pub announcements: String,
    /// What "Salin pertanyaan" copies.
    pub question: String,
}

/// "Kehadiran 4/6 · Jatah absen habis" beside an exam still ahead.
#[derive(Clone, Debug, PartialEq)]
pub struct BeforeExam {
    pub attended: String,
    pub budget: String,
    pub tone: Tone,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub n: String,
    pub title: String,
    pub items: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub title: String,
    /// "Berkas dari dosen": said only to tell the files from the modules under them.
    pub files_label: Option<String>,
    pub files: Vec<FileItem>,
    pub modules_label: Option<String>,
    pub open_modules: String,
    pub modules: Vec<Module>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub label: String,
    pub sub: Option<String>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub id: String,
    pub tag: String,
    pub code: String,
    pub color: vm::ColorId,
    pub when: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExamView {
    pub tag: String,
    pub code: String,
    pub color: vm::ColorId,
    pub title: String,
    pub description: String,
    pub export: String,
    pub when_title: String,
    pub cards: Vec<Card>,
    /// The exam week alone ("Masa UTS 12–16 Okt") when no system gives a day, and "in the outline".
    pub week: Option<String>,
    pub outline_only: Option<String>,
    pub disagree: Option<Disagree>,
    /// A take-home due on another day than SIX's sitting: "Cek pengumuman dosen".
    pub check_announcements: Option<String>,
    pub before: Option<BeforeExam>,
    pub study: Option<Study>,
    pub official: Option<String>,
    pub links: Vec<Link>,
    pub others_title: String,
    pub others: Vec<Other>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Exam(Box<ExamView>),
    NotFound(String),
    Loading,
}

fn day_label(w: &Words, at: f64) -> String {
    format!("{} {}", w.f.weekday_short(at), w.f.day_month(at))
}

/// The page for an exam id (`ExamScreen`).
pub fn view(world: &World, lang: Lang, exam_id: &str) -> Page {
    let w = Words::new(lang, world.now);
    let Some(exams) = world.exams() else {
        return Page::Loading;
    };
    match exams.iter().find(|e| e.id == exam_id) {
        Some(exam) => Page::Exam(Box::new(exam_view(world, &w, exam, &exams))),
        None => Page::NotFound(w.t("exam.notFound")),
    }
}

fn exam_view(world: &World, w: &Words, exam: &Exam, exams: &[Exam]) -> ExamView {
    let now = world.now;
    let marks = &world.marks;
    let ahead = exam_ahead(exam, now, marks);
    let name = exam_course_name(world, exam);
    let one_each = exam.kind.one_each();
    let days = dated_days(exam, |at| day_label(w, at));
    let dated = !exam.six.is_empty()
        || exam.tasks.iter().any(|t| t.due_at.is_some())
        || exam.edunex.iter().any(|e| e.start.is_some());
    let description = match (exam.at, &exam.week) {
        (Some(at), _) => w.f.from_now(at),
        (None, Some(_)) if one_each => w.t(if ahead {
            "exam.dayUnknown"
        } else {
            "exam.neverAnnounced"
        }),
        _ => w.t("exam.noDate"),
    };

    let mut cards = Vec::new();
    for s in &exam.six {
        cards.push(Card::Class {
            label: w.t("exam.inClass"),
            day: day_label(w, s.start),
            time: w.f.time_range(s.start, s.end),
            length: w.tv(
                "exam.length",
                &[(
                    "minutes",
                    Var::from(((s.end - s.start) / 60_000.0 + 0.5).floor()),
                )],
            ),
            room: s.room.clone(),
            no_room: w.t("exam.noRoom"),
        });
    }
    for e in &exam.edunex {
        cards.push(Card::Edunex {
            label: w.t("exam.onEdunex"),
            day: e
                .start
                .map_or_else(|| w.t("exam.noDate"), |s| day_label(w, s)),
            time: e.start.map(|s| match e.end {
                Some(end) => w.f.time_range(s, end),
                None => w.f.time(s),
            }),
            title: e.title.clone(),
        });
    }
    for task in &exam.tasks {
        let status = task_status(task, now);
        let open = is_open_status(status);
        cards.push(Card::TakeHome {
            label: w.t("exam.takeHome"),
            chip: (status != TaskStatus::NotStarted).then(|| (status, w.t(status_key(status)))),
            day: task
                .due_at
                .map_or_else(|| w.t("exam.noDate"), |d| day_label(w, d)),
            due: task
                .due_at
                .map(|d| w.tv("exam.due", &[("when", Var::Str(w.f.time(d)))])),
            link: if open {
                w.t("examPage.openTask")
            } else {
                task.title.clone()
            },
            link_sub: open.then(|| task.title.clone()),
            task_id: edunex_core::json::number_to_string(task.id),
        });
    }
    let week = (!dated && one_each)
        .then_some(exam.week.as_ref())
        .flatten()
        .map(|wk| {
            let kind = w.t(if exam.kind == ExamKind::Uts {
                "calendar.kind.uts"
            } else {
                "calendar.kind.uas"
            });
            w.tv(
                "exam.week",
                &[
                    ("kind", Var::Str(kind)),
                    (
                        "range",
                        Var::Str(w.f.day_range(&wk.first_day, &wk.last_day)),
                    ),
                ],
            )
        });
    let outline_only = (!dated && exam.in_outline).then(|| w.t("exam.outlineOnly"));
    let kind_word = exam_kind_word(w, exam.kind);
    let disagree = exam.disagree.then(|| Disagree {
        title: w.t("examPage.disagreeTitle"),
        body: w.tv(
            "examPage.disagreeBody",
            &[
                ("six", Var::Str(days.six.clone())),
                ("edunex", Var::Str(days.edunex.clone())),
                ("due", Var::Str(days.due.clone())),
            ],
        ),
        copy: w.t("examPage.copyQuestion"),
        announcements: w.t("examPage.announcements"),
        question: w.tv(
            "examPage.question",
            &[
                ("greeting", Var::Str(w.f.greeting())),
                ("kind", Var::Str(kind_word.clone())),
                ("code", Var::Str(exam.course_code.clone())),
                ("name", Var::Str(name.clone())),
                ("six", Var::Str(days.six.clone())),
                ("edunex", Var::Str(days.edunex.clone())),
                ("due", Var::Str(days.due.clone())),
            ],
        ),
    });
    let check_announcements = (exam.take_home_apart.is_some() && !exam.disagree)
        .then(|| w.t("examPage.checkAnnouncements"));
    let before = ahead
        .then(|| before_exam(world, w, &exam.course_code))
        .flatten();

    // Something real to study: the lecturer's files, and the course's modules before the exam.
    let files: Vec<FileItem> = exam
        .tasks
        .iter()
        .flat_map(|t| t.files.iter())
        .map(|f| crate::screens::task::file_item_for(w, f))
        .collect();
    let modules = world
        .outline
        .as_ref()
        .and_then(|o| o.get(&exam.course_code))
        .map(|o| o.modules.clone())
        .unwrap_or_default();
    let exam_at = modules
        .iter()
        .position(|m| exam_kind(Some(&m.title)) == Some(exam.kind));
    let before_modules: Vec<_> = match exam_at {
        Some(i) => modules[..i].to_vec(),
        None if one_each => modules.clone(),
        None => vec![],
    }
    .into_iter()
    .filter(|m| exam_kind(Some(&m.title)).is_none())
    .collect();
    let materials = world.materials.get(&exam.course_code);
    let count = |id: f64| {
        materials.map_or(0, |list| {
            list.iter().filter(|m| m.module_id == Some(id)).count()
        })
    };
    let study = (!files.is_empty() || !before_modules.is_empty()).then(|| {
        let modules_label = w.tv(
            "examPage.modulesBefore",
            &[("kind", Var::Str(kind_word.clone()))],
        );
        Study {
            title: w.t("examPage.study"),
            files_label: (!before_modules.is_empty() && !files.is_empty())
                .then(|| w.t("examPage.lecturerFiles")),
            files,
            modules_label: (!before_modules.is_empty()).then_some(modules_label),
            open_modules: w.t("examPage.openModules"),
            modules: before_modules
                .iter()
                .enumerate()
                .map(|(i, m)| Module {
                    n: (i + 1).to_string(),
                    title: m.title.clone(),
                    items: match count(m.id) {
                        0 => w.t("examPage.noItems"),
                        n => w.tv("examPage.items", &[("count", Var::from(n))]),
                    },
                })
                .collect(),
        }
    });

    let mut links = Vec::new();
    if !exam.six.is_empty()
        && let Some(student) = &world.student
    {
        let who = edunex_core::links::SixAddress {
            nim: &student.nim,
            student_id: &student.student_id,
            term: &student.term,
        };
        links.push(Link {
            label: w.t("examPage.seeSix"),
            sub: None,
            url: edunex_core::links::six_timetable_url(&who, None),
        });
    }
    for task in &exam.tasks {
        links.push(Link {
            label: w.t("examPage.seeTask"),
            sub: (exam.tasks.len() > 1).then(|| task.title.clone()),
            url: edunex_task_url(task.id),
        });
    }
    if exam.tasks.is_empty()
        && let Some(id) = world
            .course(&exam.course_code)
            .and_then(|c| c.edunex_course_id)
    {
        links.push(Link {
            label: w.t("examPage.seeCourse"),
            sub: None,
            url: edunex_core::links::edunex_course_url(id),
        });
    }

    // The ones still ahead first, each group in its own order (soonest first).
    let mut others: Vec<&Exam> = exams.iter().filter(|e| e.id != exam.id).collect();
    others.sort_by_key(|e| !exam_ahead(e, now, marks));
    let others = others
        .into_iter()
        .map(|o| Other {
            id: o.id.clone(),
            tag: exam_kind_word(w, o.kind),
            code: o.course_code.clone(),
            color: world.color(&o.course_code),
            when: match (o.at, &o.week) {
                (Some(at), _) => w.f.day_month(at),
                (None, Some(wk)) if o.kind.one_each() => w.f.day_range(&wk.first_day, &wk.last_day),
                _ => w.t("exam.noDate"),
            },
        })
        .collect();

    ExamView {
        tag: kind_word,
        code: exam.course_code.clone(),
        color: world.color(&exam.course_code),
        title: name,
        description,
        export: w.t("schedule.export"),
        when_title: w.t("exam.when"),
        cards,
        week,
        outline_only,
        disagree,
        check_announcements,
        before,
        study,
        official: (!links.is_empty()).then(|| w.t("examPage.official")),
        links,
        others_title: w.t("exam.others"),
        others,
    }
}

/// The course's attendance beside an exam still ahead (`BeforeExam`), from the shell's health.
fn before_exam(world: &World, w: &Words, code: &str) -> Option<BeforeExam> {
    let health = &world.health[code];
    let attended = health["attended"].as_f64()?;
    let held = health["held"].as_f64().unwrap_or(0.0);
    let target = health["target"].as_f64().unwrap_or(80.0);
    let state = health["state"].as_str().unwrap_or("unknown");
    let budget = match state {
        "unknown" => w.t("presence.budget.unknown"),
        "out" => w.tv("presence.budget.out", &[("target", Var::from(target))]),
        "none" => w.t("presence.budget.none"),
        "met" => w.tv("presence.budget.met", &[("target", Var::from(target))]),
        "missed" => w.tv("presence.budget.missed", &[("target", Var::from(target))]),
        _ => w.tv(
            "presence.budget.safe",
            &[(
                "count",
                Var::from(health["absencesLeft"].as_f64().unwrap_or(0.0)),
            )],
        ),
    };
    // A fact beside the exam, not this page's thing to act on: amber only on Presensi; lost stays red.
    let tone = match state {
        "none" => Tone::Plain,
        "out" | "missed" => Tone::Danger,
        "unknown" => Tone::Faint,
        _ => Tone::Success,
    };
    Some(BeforeExam {
        attended: w.tv(
            "examPage.attendance",
            &[("attended", Var::from(attended)), ("held", Var::from(held))],
        ),
        budget,
        tone,
        link: w.t("examPage.seePresence"),
    })
}

thread_local! {
    static LANG: Cell<Lang> = const { Cell::new(Lang::Id) };
    static WIRED: Cell<bool> = const { Cell::new(false) };
    static QUESTION: RefCell<String> = RefCell::default();
}

/// Puts the exam the route names on its page, in `lang`.
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let _ = data;
    LANG.with(|l| l.set(lang));
    wire(window);
    let route = window.global::<Route>();
    if route.get_screen() != "exam" {
        return;
    }
    let page = view(&World::current(), lang, &route.get_key());
    if let Page::Exam(v) = &page {
        QUESTION.with(|q| {
            *q.borrow_mut() = v
                .disagree
                .as_ref()
                .map(|d| d.question.clone())
                .unwrap_or_default()
        });
    }
    slint_exam::put(&window.global::<ExamPage>(), &page);
}

fn wire(window: &AppWindow) {
    if WIRED.with(|w| w.replace(true)) {
        return;
    }
    let page = window.global::<ExamPage>();
    let weak = window.as_weak();
    page.on_go(move |screen, key, tab| {
        if let Some(w) = weak.upgrade() {
            w.global::<Route>().invoke_go(screen, key, tab);
        }
    });
    page.on_act(|what, arg| match what.as_str() {
        "open" => eprintln!("exam: would open {arg} in the browser"),
        "view" => eprintln!("exam: would open {arg} in the file viewer window"),
        "download" => eprintln!("exam: would download {arg}"),
        "copy" => QUESTION.with(|q| eprintln!("exam: would copy to the clipboard: {}", q.borrow())),
        "export" => eprintln!("exam: would open \"add to phone calendar\" (the schedule's export)"),
        _ => eprintln!("exam: {what} {arg}"),
    });
}

#[cfg(test)]
mod tests;
