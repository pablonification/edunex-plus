//! The course page's view model (`src/app/screens/course.tsx` and `course/**`): the header (code, name, class,
//! SKS, lecturer, the absences left), what's next, and the tabs: Modul (Edunex's table of contents and the picked
//! entry's Tasks and materials), Pertemuan, Tugas & Ujian, Nilai and Pengumuman. Toolkit-free.

use crate::screens::home::view::{Pip, facts_label};
use crate::screens::presence::labels::{BarTone, Tone, budget_label, budget_words};
use crate::screens::schedule::world::Words;
use crate::vm::{self, ColorId, Lang};
use edunex_core::attendance_health::{AttendanceState, CountedIn, percent};
use edunex_core::course_meetings::{Meeting, announced_meetings, course_meetings};
use edunex_core::course_page::{
    MaterialAction, MaterialKind, VICON_PROVIDERS, content_counts, material_action, material_kind,
    newest_with_content, outline_entries,
};
use edunex_core::exams::{ExamSources, merge_exams};
use edunex_core::format::Format;
use edunex_core::models::{
    Announcement, ClassSession, CourseOutline, Material, PresenceSession, Task, TaskStatus,
};
use edunex_core::strings::{Var, translate};
use edunex_core::tasks::task_status;
use edunex_core::todo::{TodoInput, TodoItem, todo_count, todo_for_course, todo_list};
use std::collections::BTreeMap;

const WEEK: f64 = 7.0 * 86_400_000.0;

pub const TABS: [&str; 5] = ["modules", "meetings", "tasks", "grades", "announcements"];

/// What opening a material or a link does: logged until the webview window opens pages and files.
#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    /// An Edunex file to download (or read in the PDF viewer).
    File { url: String, name: String },
    /// A page in the browser.
    Page(String),
    /// A screen of the app.
    Route {
        screen: String,
        key: String,
        tab: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub key: &'static str,
    pub label: String,
    pub count: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Budget {
    pub pips: Vec<Pip>,
    pub full: bool,
    pub word: String,
    pub tone: Tone,
    pub why: String,
}

/// One entry of the table of contents: an Introduction or a module.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    /// "Modul 3"; empty for an Introduction.
    pub label: String,
    pub title: String,
    pub parent: bool,
    /// The joint class's heading goes above this one.
    pub heading: Option<String>,
    /// Listed on Edunex, not opened yet: greyed, nothing to pick.
    pub unopened: Option<String>,
    /// "2 PDF · 1 tugas"; "Belum ada isi" for an empty one.
    pub facts: String,
    pub open_tasks: Option<String>,
    pub new: Option<String>,
    pub empty: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaterialRow {
    pub title: String,
    /// "PDF", "Kelas online · Microsoft Teams".
    pub what: String,
    pub posted: String,
    /// A note's text, drawn on the page.
    pub note: Option<String>,
    pub button: Option<String>,
    pub said: String,
    pub open: Option<Open>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow {
    pub title: String,
    pub meta: String,
    pub status: String,
    pub tone: Tone,
    pub open: Open,
}

/// What one entry holds, shown when it's picked.
#[derive(Clone, Debug, PartialEq)]
pub struct EntryDetail {
    pub heading: String,
    pub sub: Option<String>,
    pub tasks: Vec<TaskRow>,
    pub materials: Vec<MaterialRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Modules {
    pub contents_label: String,
    pub entries: Vec<Entry>,
    /// Each entry's Tasks and materials, by the entry's place.
    pub details: Vec<EntryDetail>,
    pub picked: usize,
    pub tasks_label: String,
    pub materials_label: String,
    pub empty: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MeetingRow {
    pub day: String,
    pub time: String,
    pub title: String,
    /// Only numbered or just "Kuliah": quieter.
    pub placeholder: bool,
    pub facts: String,
    pub status: Option<(String, Tone)>,
    /// Said as a tag ("Hadir", "Presensi dibuka", "Berikutnya").
    pub tag: bool,
    pub next: bool,
    pub past: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnnouncementRow {
    pub author: String,
    pub when: String,
    pub text: String,
    pub joint: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Risk {
    pub danger: bool,
    pub title: String,
    pub line: String,
    pub button: String,
    pub snooze: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoursePage {
    pub code: String,
    pub color: Option<ColorId>,
    pub name: String,
    /// "Kelas 01 · 3 SKS · lecturer".
    pub facts: Vec<String>,
    pub budget: Option<Budget>,
    /// No absences left or the target out of reach: what that means now (`RiskStrip`), and its button.
    pub risk: Option<Risk>,
    /// The next meeting, in one quiet line under the header.
    pub next: Option<String>,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub modules: Modules,
    pub meetings_intro: Option<String>,
    pub meetings: Vec<MeetingRow>,
    pub meetings_empty: Option<String>,
    pub todo_title: String,
    pub todo: Vec<TaskRow>,
    pub todo_empty: Option<String>,
    pub grades: String,
    pub announcements: Vec<AnnouncementRow>,
    pub announcements_empty: Option<String>,
    pub more: String,
    pub open_edunex: Option<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Course {
    /// The term's courses aren't known yet.
    Loading,
    NotFound(String),
    Page(Box<CoursePage>),
}

struct Ctx<'a> {
    data: &'a vm::Data,
    lang: Lang,
    f: Format,
    now: f64,
}

impl Ctx<'_> {
    fn t(&self, key: &str) -> String {
        asked(key);
        translate(self.lang, key, &[])
    }
    fn tv(&self, key: &str, vars: &[(&str, Var)]) -> String {
        asked(key);
        translate(self.lang, key, vars)
    }
    fn day_time(&self, at: f64) -> String {
        format!("{}, {}", self.f.relative_day(at), self.f.time(at))
    }
}

#[cfg(test)]
thread_local! {
    pub static ASKED: std::cell::RefCell<std::collections::BTreeSet<String>> = Default::default();
}
#[cfg(test)]
fn asked(key: &str) {
    ASKED.with(|a| a.borrow_mut().insert(key.to_string()));
}
#[cfg(not(test))]
fn asked(_: &str) {}

fn s(text: impl Into<String>) -> Var {
    Var::Str(text.into())
}
fn n(value: f64) -> Var {
    Var::Num(value)
}

/// The course page for `code`, on `tab` (Modul by default), with `module` picked in its contents.
pub fn course(data: &vm::Data, lang: Lang, code: &str, tab: &str, module: Option<&str>) -> Course {
    let c = Ctx {
        data,
        lang,
        f: data.format(lang),
        now: data.now as f64,
    };
    let home = data.home();
    let Some(courses) = &home.courses else {
        return Course::Loading;
    };
    let Some(course) = courses.iter().find(|t| t.code == code) else {
        return Course::NotFound(c.t("course.notFound"));
    };
    let outlines: BTreeMap<String, CourseOutline> =
        data.typed("edunex.outline").unwrap_or_default();
    let outline = outlines.get(code);
    let materials: Option<Vec<Material>> = data
        .typed::<BTreeMap<String, Vec<Material>>>("edunex.materials")
        .map(|m| m.get(code).cloned().unwrap_or_default());
    let presence: Vec<PresenceSession> = data
        .typed::<BTreeMap<String, Vec<PresenceSession>>>("edunex.presence")
        .and_then(|m| m.get(code).cloned())
        .unwrap_or_default();
    let announcements: Option<Vec<Announcement>> = data
        .typed::<BTreeMap<String, Vec<Announcement>>>("edunex.announcements")
        .map(|m| m.get(code).cloned().unwrap_or_default());
    let tasks: Vec<Task> = data.typed::<Vec<Task>>("edunex.tasks").unwrap_or_default();
    let course_tasks: Vec<Task> = tasks
        .iter()
        .filter(|t| t.course_code == code)
        .cloned()
        .collect();
    let six: Option<Vec<ClassSession>> = data.typed("six.schedule");
    let months: Vec<String> = data.typed("six.scheduleMonths").unwrap_or_default();
    let unread: Vec<edunex_core::models::UnreadSession> =
        data.typed("six.scheduleUnread").unwrap_or_default();
    let announced = announced_meetings(
        materials.as_deref().unwrap_or(&[]),
        announcements.as_deref().unwrap_or(&[]),
    );
    let meetings = course_meetings(
        code,
        &presence,
        six.as_deref(),
        &announced,
        &months,
        &unread,
    );
    let health = home.context.as_ref().and_then(|ctx| ctx.health_of(code));

    // The header.
    let sks = course.sks.or(outline.and_then(|o| o.credits));
    let mut facts = Vec::new();
    if let Some(no) = &course.class_no {
        facts.push(c.tv("course.class", &[("no", s(no.clone()))]));
    }
    if let Some(sks) = sks {
        facts.push(c.tv("course.sks", &[("count", n(sks))]));
    }
    if let Some(lecturer) = outline.and_then(|o| o.lecturer.clone()) {
        facts.push(lecturer);
    }
    let six_connected = home
        .context
        .as_ref()
        .is_some_and(|ctx| ctx.six_connected != Some(false));
    let budget = health.filter(|_| six_connected).and_then(|h| {
        let words = budget_words(&Words::new(lang, c.now), h, false)?;
        let bar = words.bar?;
        let mut pips = Vec::new();
        pips.extend(std::iter::repeat_n(
            if bar.estimate {
                Pip::Estimate
            } else {
                Pip::Used
            },
            if bar.estimate { bar.allowed } else { bar.used }.max(0.0) as usize,
        ));
        if !bar.estimate {
            pips.extend(std::iter::repeat_n(
                Pip::Left,
                (bar.allowed - bar.used).max(0.0) as usize,
            ));
            pips.extend(std::iter::repeat_n(Pip::Over, bar.over.max(0.0) as usize));
        }
        let count = h.held.filter(|held| *held > 0.0).map(|held| {
            let share = percent(h.attended.unwrap_or(0.0), held);
            c.tv(
                "presence.row.count",
                &[
                    ("attended", n(h.attended.unwrap_or(0.0))),
                    ("held", n(held)),
                    ("percent", n(share)),
                ],
            )
        });
        Some(Budget {
            full: !bar.estimate && bar.allowed > 0.0 && bar.used >= bar.allowed,
            pips,
            word: words.bold,
            tone: match words.tone {
                BarTone::Neutral => Tone::Plain,
                BarTone::Warning => Tone::Warning,
                BarTone::Danger => Tone::Danger,
            },
            why: [Some(words.label), count]
                .into_iter()
                .flatten()
                .map(|t| format!("{t}."))
                .collect::<Vec<_>>()
                .join(" "),
        })
    });

    // A course in trouble: what that means now (put off on Beranda and here alike: not yet in the native window).
    let risk = health
        .filter(|h| matches!(h.state, AttendanceState::Out | AttendanceState::None))
        .map(|h| {
            let words = Words::new(lang, c.now);
            let out = h.state == AttendanceState::Out;
            let title = if out {
                c.tv("presence.status.out", &[("target", n(h.target))])
            } else {
                budget_label(&words, h)
            };
            let last_day = home.context.as_ref().and_then(|ctx| {
                edunex_core::attendance_health::lecture_period(
                    ctx.calendar.as_ref(),
                    ctx.term.as_deref(),
                    c.now,
                )
                .map(|p| p.last_day)
            });
            let first = if out {
                c.tv(
                    "course.risk.bestShort",
                    &[("best", n(percent(h.best.unwrap_or(0.0), 1.0)))],
                )
            } else if h.needs_uncertain {
                c.t("course.risk.noneAll")
            } else if h.left.count == 0 {
                String::new()
            } else {
                match &last_day {
                    None => c.t("course.risk.noneAll"),
                    Some(day) => c.tv(
                        if h.left.estimated {
                            "course.risk.noneAbout"
                        } else {
                            "course.risk.none"
                        },
                        &[
                            ("count", n(h.left.count as f64)),
                            (
                                "date",
                                s(c.f.day_month(
                                    edunex_core::wib::day_start(day) + 12.0 * 3_600_000.0,
                                )),
                            ),
                        ],
                    ),
                }
            };
            Risk {
                danger: out,
                title,
                line: first,
                button: c.t(if out {
                    "presence.checkSix"
                } else {
                    "course.risk.seePresence"
                }),
                snooze: c.t("snooze.action"),
            }
        });

    // What's next, under the header.
    let next = meetings.iter().find(|m| m.start > c.now).map(|m| {
        let room = m
            .six
            .as_ref()
            .and_then(|s| s.room.clone())
            .unwrap_or_default();
        facts_label(&[
            &c.t("course.next"),
            &format!(
                "{}, {}",
                c.f.relative_day(m.start),
                c.f.time_range(m.start, m.end)
            ),
            &room,
        ])
    });

    // Tugas & Ujian: the course's "Belum selesai".
    let codes: Vec<String> = courses.iter().map(|t| t.code.clone()).collect();
    let exams = merge_exams(&ExamSources {
        schedule: six.as_deref(),
        edunex_exams: data.typed("edunex.exams").as_ref(),
        tasks: Some(&tasks),
        courses: Some(&codes),
        now: c.now,
        ..ExamSources::default()
    });
    let todo_all = todo_list(&TodoInput {
        tasks: &tasks,
        exams: &exams,
        marks: &[],
        handled: &[],
        now: c.now,
    });
    let todo = todo_for_course(&todo_all, Some(code));
    let todo_rows: Vec<TaskRow> = todo.iter().filter_map(|item| todo_row(&c, item)).collect();

    let modules = modules(
        &c,
        course,
        outline,
        materials.as_deref(),
        &course_tasks,
        module,
    );
    let loaded = materials.is_some();
    let counts = [
        outline.map(|o| o.modules.len()),
        Some(meetings.len()),
        Some(todo_count(&todo)),
        None,
        announcements.as_ref().map(Vec::len).filter(|n| *n > 0),
    ];
    let tabs = TABS
        .iter()
        .zip(counts)
        .map(|(key, count)| Tab {
            key,
            label: c.t(&format!("course.tab.{key}")),
            count,
        })
        .collect();

    let counted = health.map_or(CountedIn::Unknown, |h| h.counted_in);
    let meetings_intro = match counted {
        CountedIn::Six => Some(c.t("meeting.noEdunexPresence")),
        CountedIn::Edunex => Some(c.t("meeting.edunexCounts")),
        CountedIn::Both => Some(c.t("meeting.countSix")),
        _ => None,
    };
    let next_key = meetings
        .iter()
        .find(|m| m.end > c.now)
        .map(|m| m.key.clone());
    let meeting_rows: Vec<MeetingRow> = meetings
        .iter()
        .map(|m| meeting_row(&c, m, Some(&m.key) == next_key.as_ref(), counted))
        .collect();
    let meetings_empty = meetings.is_empty().then(|| {
        c.t(if six.is_none() {
            "meeting.noSix"
        } else {
            "meeting.none"
        })
    });
    let main_id = course.edunex.as_ref().map(|e| e.course_id);
    let mut list = announcements.clone().unwrap_or_default();
    list.sort_by(|a, b| {
        b.posted_at
            .unwrap_or(0.0)
            .total_cmp(&a.posted_at.unwrap_or(0.0))
    });
    let announcement_rows = list
        .iter()
        .map(|a| AnnouncementRow {
            author: a.author.clone().unwrap_or_default(),
            when: a.posted_at.map(|at| c.day_time(at)).unwrap_or_default(),
            text: edunex_core::course_materials::html_text(&a.text),
            joint: (Some(a.course_id) != main_id)
                .then(|| c.tv("course.fromJointClass", &[("code", s(code))])),
        })
        .collect();
    let grade = outline.and_then(|o| o.grade.as_ref());
    let grades = match grade {
        Some(g) => serde_json::to_value(g)
            .ok()
            .and_then(|v| v["letter"].as_str().map(str::to_string))
            .unwrap_or_default(),
        None => c.t("course.empty"),
    };
    let tab = TABS.iter().position(|t| *t == tab).unwrap_or(0);
    let _ = loaded;
    Course::Page(Box::new(CoursePage {
        code: code.to_string(),
        color: data.course_color_of(code),
        name: course.name.clone(),
        facts,
        budget,
        risk,
        next,
        tabs,
        tab,
        modules,
        meetings_intro,
        meetings: meeting_rows,
        meetings_empty,
        todo_title: c.t("course.todo"),
        todo_empty: todo_rows.is_empty().then(|| c.t("course.nothingTodo")),
        todo: todo_rows,
        grades,
        announcements_empty: list.is_empty().then(|| c.t("course.noAnnouncements")),
        announcements: announcement_rows,
        more: c.t("course.more"),
        open_edunex: course.edunex.as_ref().map(|e| {
            (
                c.t("course.openEdunex"),
                edunex_core::links::edunex_course_url(e.course_id),
            )
        }),
    }))
}

fn task_row(c: &Ctx<'_>, task: &Task) -> TaskRow {
    // The right column as Electron's Task rows: when it's due, and how soon (late: in red).
    let late = task_status(task, c.now) == TaskStatus::Overdue;
    TaskRow {
        title: task.title.clone(),
        meta: task.due_at.map(|d| c.f.due_label(d)).unwrap_or_default(),
        status: task.due_at.map(|d| c.f.from_now(d)).unwrap_or_default(),
        tone: if late { Tone::Danger } else { Tone::Muted },
        open: Open::Route {
            screen: "task".into(),
            key: edunex_core::json::number_to_string(task.id),
            tab: String::new(),
        },
    }
}

fn todo_row(c: &Ctx<'_>, item: &TodoItem) -> Option<TaskRow> {
    match item {
        TodoItem::Task { task, .. } => Some(task_row(c, task)),
        TodoItem::Exam { exam, .. } => Some(TaskRow {
            title: c.tv(
                "home.need.exam",
                &[
                    ("kind", s(c.t(&format!("exam.kind.{}", exam.kind.name())))),
                    ("course", s(c.data.course_name(&exam.course_code))),
                ],
            ),
            meta: exam.at.map(|at| c.day_time(at)).unwrap_or_default(),
            status: String::new(),
            tone: Tone::Muted,
            open: Open::Route {
                screen: "exam".into(),
                key: exam.id.clone(),
                tab: String::new(),
            },
        }),
        TodoItem::Period { .. } => None,
    }
}

/// The Modul tab: the table of contents, and the picked entry's Tasks and materials.
fn modules(
    c: &Ctx<'_>,
    course: &edunex_core::term_courses::TermCourse,
    outline: Option<&CourseOutline>,
    materials: Option<&[Material]>,
    tasks: &[Task],
    picked: Option<&str>,
) -> Modules {
    let materials = materials.unwrap_or(&[]);
    let main = course.edunex.as_ref().map_or(-1.0, |e| e.course_id);
    let opened = outline
        .map(|o| outline_entries(o, main))
        .unwrap_or_default();
    let known: Vec<f64> = opened.iter().map(|e| e.module.id).collect();
    let wide_tasks: Vec<&Task> = tasks
        .iter()
        .filter(|t| t.module_id.is_none_or(|m| !known.contains(&m)))
        .collect();
    let wide_materials: Vec<&Material> =
        materials.iter().filter(|m| m.module_id.is_none()).collect();
    let mut course_ids: Vec<f64> = vec![main];
    let mut add = |id: f64| {
        if !course_ids.contains(&id) {
            course_ids.push(id);
        }
    };
    for id in course
        .edunex
        .iter()
        .flat_map(|e| e.related_course_ids.iter())
    {
        add(*id);
    }
    for e in &opened {
        add(e.module.course_id);
    }
    for m in outline
        .and_then(|o| o.unopened.as_ref())
        .into_iter()
        .flatten()
    {
        add(m.course_id);
    }
    for m in &wide_materials {
        add(m.course_id);
    }
    for t in &wide_tasks {
        add(t.course_id);
    }
    struct Raw<'a> {
        entry: Entry,
        tasks: Vec<&'a Task>,
        materials: Vec<&'a Material>,
        at: Option<f64>,
    }
    let mut raw: Vec<Raw<'_>> = Vec::new();
    for course_id in course_ids {
        let parent = course_id != main;
        let intro_tasks: Vec<&Task> = wide_tasks
            .iter()
            .copied()
            .filter(|t| t.course_id == course_id)
            .collect();
        let intro_materials: Vec<&Material> = wide_materials
            .iter()
            .copied()
            .filter(|m| m.course_id == course_id)
            .collect();
        if !intro_tasks.is_empty() || !intro_materials.is_empty() {
            raw.push(Raw {
                entry: entry(c, String::new(), c.t("course.intro"), parent, None),
                at: latest(None, &intro_materials),
                tasks: intro_tasks,
                materials: intro_materials,
            });
        }
        let mut entries: Vec<(f64, Raw<'_>)> = opened
            .iter()
            .filter(|e| e.module.course_id == course_id)
            .map(|e| {
                let ms: Vec<&Material> = materials
                    .iter()
                    .filter(|m| m.module_id == Some(e.module.id))
                    .collect();
                (
                    e.number,
                    Raw {
                        entry: Entry {
                            id: edunex_core::json::number_to_string(e.module.id),
                            ..entry(
                                c,
                                c.tv("course.module", &[("no", n(e.number))]),
                                e.module.title.clone(),
                                parent,
                                None,
                            )
                        },
                        at: latest(e.module.posted_at, &ms),
                        tasks: tasks
                            .iter()
                            .filter(|t| t.module_id == Some(e.module.id))
                            .collect(),
                        materials: ms,
                    },
                )
            })
            .collect();
        for m in outline
            .and_then(|o| o.unopened.as_ref())
            .into_iter()
            .flatten()
            .filter(|m| m.course_id == course_id)
        {
            let opens = m
                .opens_at
                .filter(|at| *at > c.now)
                .map(|at| c.tv("course.opensOn", &[("when", s(c.day_time(at)))]));
            entries.push((
                m.number,
                Raw {
                    entry: Entry {
                        id: edunex_core::json::number_to_string(m.id),
                        ..entry(
                            c,
                            c.tv("course.module", &[("no", n(m.number))]),
                            m.title.clone(),
                            parent,
                            Some(opens.unwrap_or_else(|| c.t("course.unopened"))),
                        )
                    },
                    at: None,
                    tasks: Vec::new(),
                    materials: Vec::new(),
                },
            ));
        }
        entries.sort_by(|a, b| a.0.total_cmp(&b.0));
        raw.extend(entries.into_iter().map(|(_, r)| r));
    }
    // The joint class's heading above its first entry.
    if let Some(first) = raw.iter().position(|r| r.entry.parent) {
        raw[first].entry.heading = Some(c.t("course.jointClass"));
    }
    for r in &mut raw {
        let open = r
            .tasks
            .iter()
            .filter(|t| super::super::course::is_open_task(t, c.now))
            .count();
        let owned: Vec<Material> = r.materials.iter().map(|m| (*m).clone()).collect();
        let counts: Vec<String> = content_counts(&owned, r.tasks.len())
            .into_iter()
            .filter(|(kind, _)| *kind != "task" || open < r.tasks.len())
            .map(|(kind, count)| {
                c.tv(
                    &format!("course.kind.{kind}"),
                    &[("count", n(count as f64))],
                )
            })
            .collect();
        r.entry.empty = r.tasks.is_empty() && r.materials.is_empty();
        r.entry.facts = if r.entry.unopened.is_some() {
            String::new()
        } else if r.entry.empty {
            c.t("course.moduleEmpty")
        } else {
            counts.join(" · ")
        };
        r.entry.open_tasks =
            (open > 0).then(|| c.tv("course.openTasks", &[("count", n(open as f64))]));
        r.entry.new =
            r.at.filter(|at| c.now - at < WEEK && *at <= c.now)
                .map(|_| c.t("course.new"));
    }
    let pick_newest = newest_with_content(
        &raw.iter()
            .map(|r| {
                (
                    !r.entry.empty && r.entry.unopened.is_none(),
                    r.at,
                    r.entry.parent,
                )
            })
            .collect::<Vec<_>>(),
    );
    let picked = picked
        .and_then(|id| {
            raw.iter()
                .position(|r| r.entry.id == id && r.entry.unopened.is_none())
        })
        .unwrap_or(pick_newest);
    let empty = raw.is_empty().then(|| c.t("course.noMaterials"));
    let details = raw
        .iter()
        .map(|r| EntryDetail {
            heading: if r.entry.label.is_empty() {
                c.t("course.courseWide")
            } else {
                r.entry.label.clone()
            },
            sub: Some(r.entry.title.clone()).filter(|t| !t.is_empty() && !r.entry.label.is_empty()),
            tasks: r.tasks.iter().map(|t| task_row(c, t)).collect(),
            materials: r.materials.iter().map(|m| material_row(c, m)).collect(),
        })
        .collect();
    Modules {
        contents_label: c.t("course.contents"),
        entries: raw.into_iter().map(|r| r.entry).collect(),
        details,
        picked,
        tasks_label: c.t("course.tasks"),
        materials_label: c.t("course.materials"),
        empty,
    }
}

fn entry(
    c: &Ctx<'_>,
    label: String,
    title: String,
    parent: bool,
    unopened: Option<String>,
) -> Entry {
    let _ = c;
    Entry {
        id: format!("intro:{title}"),
        label,
        title,
        parent,
        heading: None,
        unopened,
        facts: String::new(),
        open_tasks: None,
        new: None,
        empty: false,
    }
}

fn latest(posted: Option<f64>, materials: &[&Material]) -> Option<f64> {
    let best = materials
        .iter()
        .map(|m| m.posted_at.or(m.updated_at).unwrap_or(0.0))
        .fold(posted.unwrap_or(0.0), f64::max);
    (best > 0.0).then_some(best)
}

fn material_row(c: &Ctx<'_>, m: &Material) -> MaterialRow {
    let kind = material_kind(&m.r#type);
    let what = match kind {
        MaterialKind::Vicon => {
            let provider = VICON_PROVIDERS
                .iter()
                .find(|(t, _)| *t == m.r#type)
                .map(|(_, p)| *p)
                .unwrap_or("");
            facts_label(&[&c.t("material.vicon"), provider])
        }
        other => c.t(&format!("material.{}", other.key())),
    };
    let author = m.created_by.clone().flatten();
    let posted = match (m.posted_at, author) {
        (Some(at), Some(name)) => c.tv(
            "material.createdBy",
            &[("name", s(name)), ("when", s(c.day_time(at)))],
        ),
        (Some(at), None) => c.tv("note.posted", &[("when", s(c.day_time(at)))]),
        _ => String::new(),
    };
    let (button, open, note) = match material_action(m) {
        MaterialAction::Download { url, name } => (
            Some(c.t("material.download")),
            Some(Open::File { url, name }),
            None,
        ),
        MaterialAction::Join(url) => (Some(c.t("material.join")), Some(Open::Page(url)), None),
        MaterialAction::Note(html) => (
            None,
            None,
            Some(edunex_core::course_materials::html_text(&html)),
        ),
        MaterialAction::Image(url) => (
            None,
            Some(Open::File {
                url,
                name: m.title.clone(),
            }),
            None,
        ),
        MaterialAction::Open(url) => (Some(c.t("material.open")), Some(Open::Page(url)), None),
        MaterialAction::Edunex(url) => (
            Some(c.t("action.openInEdunex")),
            Some(Open::Page(url)),
            None,
        ),
    };
    MaterialRow {
        said: facts_label(&[&m.title, &what, button.as_deref().unwrap_or("")]),
        title: m.title.clone(),
        what,
        posted,
        note,
        button,
        open,
    }
}

/// What a meeting is called on its row: its name, "Pertemuan 3", or "Kuliah" (`meetingTitle`, without modules).
fn meeting_title(c: &Ctx<'_>, m: &Meeting) -> (String, bool) {
    let named = m
        .presence
        .as_ref()
        .and_then(|p| p.topic.clone())
        .or(m.six.as_ref().map(|s| s.activity.clone()))
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let lecture = |t: &str| t.eq_ignore_ascii_case("kuliah");
    let telling = named.clone().filter(|t| !lecture(t));
    let title = telling.clone().unwrap_or_else(|| match &m.announced {
        Some(a) => c.tv("meeting.number", &[("no", n(a.number))]),
        None => named.clone().unwrap_or_else(|| c.t("meeting.untitled")),
    });
    let placeholder = named.as_deref().is_none_or(|t| {
        lecture(t) || {
            let lower = t.to_lowercase();
            (lower.starts_with("pertemuan") || lower.starts_with("meeting"))
                && lower
                    .trim_start_matches(|ch: char| ch.is_alphabetic())
                    .trim()
                    .chars()
                    .all(|ch| ch.is_ascii_digit())
        }
    });
    (title, placeholder)
}

fn meeting_row(c: &Ctx<'_>, m: &Meeting, next: bool, counted: CountedIn) -> MeetingRow {
    let (title, placeholder) = meeting_title(c, m);
    let window = m
        .presence
        .as_ref()
        .filter(|p| p.opens_at != m.start || p.closes_at != m.end)
        .map(|p| {
            c.tv(
                "meeting.window",
                &[("range", s(c.f.time_range(p.opens_at, p.closes_at)))],
            )
        });
    let online = m
        .announced
        .as_ref()
        .filter(|a| a.online)
        .map(|a| a.note.clone().unwrap_or_else(|| c.t("course.online")));
    let not_in_six = m.not_in_six.then(|| c.t("meeting.notInSix"));
    let facts = facts_label(&[
        m.six.as_ref().and_then(|s| s.room.as_deref()).unwrap_or(""),
        online.as_deref().unwrap_or(""),
        window.as_deref().unwrap_or(""),
        m.presence
            .as_ref()
            .and_then(|p| p.note.as_deref())
            .unwrap_or(""),
        not_in_six.as_deref().unwrap_or(""),
    ]);
    let state = meeting_state(m, c.now);
    let quiet = counted == CountedIn::NoSix;
    let (status, tag) = match state {
        "present" => (Some((c.t("meeting.state.present"), Tone::Success)), true),
        "open" => (
            Some((
                facts_label(&[
                    &c.t("meeting.state.open"),
                    &m.presence
                        .as_ref()
                        .map(|p| c.f.countdown(p.closes_at))
                        .unwrap_or_default(),
                ]),
                if quiet { Tone::Muted } else { Tone::Warning },
            )),
            true,
        ),
        "unmarked" if counted == CountedIn::Edunex => (
            Some((c.t("meeting.edunexNotRecordedCounts"), Tone::Warning)),
            false,
        ),
        "recorded" => (Some((c.t("meeting.state.recorded"), Tone::Faint)), false),
        _ if next => (Some((c.t("meeting.next"), Tone::Plain)), true),
        _ => (None, false),
    };
    MeetingRow {
        day: format!("{}, {}", c.f.weekday_short(m.start), c.f.day_month(m.start)),
        time: c.f.time_range(m.start, m.end),
        title,
        placeholder,
        facts,
        status,
        tag,
        next,
        past: m.end <= c.now,
    }
}

/// present / recorded: what Edunex recorded. open: its window is open now. upcoming, unmarked, held (`meetingState`).
fn meeting_state(m: &Meeting, now: f64) -> &'static str {
    match &m.presence {
        Some(p) => match &p.recorded {
            Some(r) if r.present => "present",
            Some(_) => "recorded",
            None if now < p.opens_at => "upcoming",
            None if now < p.closes_at => "open",
            None => "unmarked",
        },
        None if m.start > now => "upcoming",
        None => "held",
    }
}
