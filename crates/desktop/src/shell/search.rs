//! Quick search (Ctrl+K), as `src/core/search.ts` builds and ranks it and `src/app/shell/search.tsx` shows it:
//! one index over what the app has saved (this term's courses, Tasks, exams, materials, modules,
//! announcements) and the screens and verbs, and a matcher that forgives case, accents, word order and small
//! typos. An exact course code ranks first, then prefix matches. With nothing typed: what was opened lately,
//! the next Tasks, the courses, the places and the verbs.

use super::world::{Words, facts};
use crate::screens::tasks::world::World;
use edunex_core::Lang;
use edunex_core::exams::{Exam, exam_ahead, exam_kind, take_home_kind};
use edunex_core::models::{
    Announcement, CourseCatalog, CourseOutline, Material, SixCourse, Task, TaskStatus,
};
use edunex_core::strings::{Var, translate};
use edunex_core::tasks::{is_open_status, task_status};
use edunex_desktop::data::Snapshot;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Where a result goes: a route (screen, key, tab), Settings, or a verb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Route {
        screen: String,
        key: String,
        tab: String,
    },
    Settings,
    Refresh,
    Theme,
}

fn route(screen: &str, key: impl Into<String>, tab: &str) -> Target {
    Target::Route {
        screen: screen.into(),
        key: key.into(),
        tab: tab.into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Course,
    Task,
    Exam,
    Material,
    Module,
    Announcement,
    Screen,
    Action,
}

impl Kind {
    fn bias(self) -> f32 {
        match self {
            Kind::Course => 6.0,
            Kind::Screen | Kind::Task => 5.0,
            Kind::Exam | Kind::Action => 4.0,
            Kind::Module => 3.0,
            Kind::Material => 2.0,
            Kind::Announcement => 1.0,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Kind::Course => "course",
            Kind::Task => "task",
            Kind::Exam => "exam",
            Kind::Material => "material",
            Kind::Module => "module",
            Kind::Announcement => "announcement",
            Kind::Screen => "screen",
            Kind::Action => "action",
        }
    }
}

/// How results are grouped (`SearchGroupKind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupKind {
    Of(Kind),
    DoneTask,
    Recent,
}

impl GroupKind {
    pub fn id(self) -> &'static str {
        match self {
            GroupKind::Of(kind) => kind.id(),
            GroupKind::DoneTask => "doneTask",
            GroupKind::Recent => "recent",
        }
    }
}

/// A screen the palette opens by name (`SCREENS`), with its sidebar shortcut.
struct ScreenSpec {
    id: &'static str,
    label: &'static str,
    within: Option<&'static str>,
    target: fn() -> Target,
    shortcut: Option<&'static str>,
}

const SCREENS: &[ScreenSpec] = &[
    ScreenSpec {
        id: "home",
        label: "nav.home",
        within: None,
        target: || route("home", "", ""),
        shortcut: Some("1"),
    },
    ScreenSpec {
        id: "tasks",
        label: "nav.tasks",
        within: None,
        target: || route("tasks", "", ""),
        shortcut: Some("2"),
    },
    ScreenSpec {
        id: "schedule",
        label: "nav.schedule",
        within: None,
        target: || route("schedule", "", ""),
        shortcut: Some("3"),
    },
    ScreenSpec {
        id: "presence",
        label: "nav.presence",
        within: None,
        target: || route("presence", "", ""),
        shortcut: Some("4"),
    },
    ScreenSpec {
        id: "grades",
        label: "nav.grades",
        within: None,
        target: || route("grades", "", ""),
        shortcut: Some("5"),
    },
    ScreenSpec {
        id: "plan",
        label: "nav.plan",
        within: None,
        target: || route("plan", "", ""),
        shortcut: Some("6"),
    },
    ScreenSpec {
        id: "plan.planner",
        label: "plan.tab.planner",
        within: Some("nav.plan"),
        target: || route("plan", "", "planner"),
        shortcut: None,
    },
    ScreenSpec {
        id: "plan.curriculum",
        label: "plan.tab.curriculum",
        within: Some("nav.plan"),
        target: || route("plan", "", "curriculum"),
        shortcut: None,
    },
    ScreenSpec {
        id: "plan.krs",
        label: "plan.tab.krs",
        within: Some("nav.plan"),
        target: || route("plan", "", "krs"),
        shortcut: None,
    },
    ScreenSpec {
        id: "plan.bills",
        label: "plan.tab.bills",
        within: Some("nav.plan"),
        target: || route("plan", "", "bills"),
        shortcut: None,
    },
    ScreenSpec {
        id: "plan.deadlines",
        label: "plan.tab.deadlines",
        within: Some("nav.plan"),
        target: || route("plan", "", "deadlines"),
        shortcut: None,
    },
    ScreenSpec {
        id: "settings",
        label: "nav.settings",
        within: None,
        target: || Target::Settings,
        shortcut: None,
    },
];

/// What a found thing is, beyond its title (for its second line and its mark).
#[derive(Clone, Debug)]
pub enum What {
    Course {
        class_no: Option<String>,
        sks: Option<f64>,
    },
    Task(Box<Task>),
    Exam {
        exam: Box<Exam>,
        past: bool,
    },
    Material {
        material: Box<Material>,
        module: Option<ModulePlace>,
        joint: bool,
    },
    Module(ModulePlace),
    Announcement(Box<Announcement>),
    Screen {
        id: &'static str,
        within: Option<String>,
        shortcut: Option<&'static str>,
    },
    Action {
        theme: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModulePlace {
    pub id: f64,
    pub title: String,
    pub number: f64,
    pub parent: bool,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub key: String,
    pub kind: Kind,
    pub title: String,
    pub code: Option<String>,
    pub target: Target,
    pub what: What,
}

struct Entry {
    item: Item,
    title: String,
    code: Option<String>,
    words: Vec<usize>,
    weights: Vec<f32>,
    done: bool,
}

pub struct Index {
    entries: Vec<Entry>,
    vocabulary: Vec<String>,
}

pub struct Group {
    pub kind: GroupKind,
    pub items: Vec<Item>,
}

const TITLE: f32 = 1.0;
const ALIAS: f32 = 0.8;
const CONTEXT: f32 = 0.5;
const DONE_TASK: f32 = -400.0;

// ---------------------------------------------------------------- words

/// A letter with its accent dropped (the common Latin ones; `normalize("NFKD")` in TS).
fn plain(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'ç' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ō' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        'š' => 's',
        'ž' => 'z',
        other => other,
    }
}

/// Lowercase, accents dropped, anything but letters and digits as one space.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = false;
    for c in text.chars().flat_map(char::to_lowercase).map(plain) {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

/// The words of a folded text: "pl3002" also as "pl" and "3002", "02" also as "2".
fn words_of(folded: &str) -> Vec<String> {
    let mut words = Vec::new();
    for word in folded.split(' ').filter(|w| !w.is_empty()) {
        words.push(word.to_string());
        let chars: Vec<char> = word.chars().collect();
        let mut start = 0;
        for i in 1..=chars.len() {
            if i < chars.len() && chars[i].is_ascii_digit() == chars[i - 1].is_ascii_digit() {
                continue;
            }
            let part: String = chars[start..i].iter().collect();
            if part != word {
                words.push(part.clone());
            }
            if part.len() > 1 && part.starts_with('0') && chars[start + 1].is_ascii_digit() {
                let trimmed = part.trim_start_matches('0');
                words.push(if trimmed.is_empty() {
                    "0".into()
                } else {
                    trimmed.into()
                });
            }
            start = i;
        }
    }
    words
}

/// Edit distance with swaps as one edit; more than `max` once that's certain.
fn distance(a: &[char], b: &[char], max: usize) -> usize {
    if a.len().abs_diff(b.len()) > max {
        return max + 1;
    }
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        current[0] = i;
        let mut row_min = i;
        for j in 1..=b.len() {
            let same = a[i - 1] == b[j - 1];
            let mut value = (previous[j] + 1)
                .min(current[j - 1] + 1)
                .min(previous[j - 1] + usize::from(!same));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                value = value.min(before[j - 2] + 1);
            }
            current[j] = value;
            row_min = row_min.min(value);
        }
        if row_min > max {
            return max + 1;
        }
        std::mem::swap(&mut before, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()]
}

fn typos_to(token: &[char], word: &[char], max: usize) -> usize {
    if token.len() < 5 {
        return distance(token, word, max);
    }
    let mut best = max + 1;
    let shortest = token.len().saturating_sub(max).max(1);
    let longest = word.len().min(token.len() + max);
    let mut length = shortest;
    while length <= longest && best > 1 {
        best = best.min(distance(token, &word[..length], best - 1));
        length += 1;
    }
    best
}

fn score_vocabulary(vocabulary: &[String], token: &str) -> Vec<f32> {
    let chars: Vec<char> = token.chars().collect();
    let fuzzy = if token.chars().any(|c| c.is_ascii_digit()) {
        0
    } else if chars.len() >= 8 {
        2
    } else if chars.len() >= 4 {
        1
    } else {
        0
    };
    vocabulary
        .iter()
        .map(|word| {
            if word == token {
                100.0
            } else if word.starts_with(token) {
                70.0
            } else if chars.len() >= 3 && word.contains(token) {
                40.0
            } else if fuzzy > 0 {
                let word: Vec<char> = word.chars().collect();
                match typos_to(&chars, &word, fuzzy) {
                    1 => 30.0,
                    t if t <= fuzzy => 18.0,
                    _ => 0.0,
                }
            } else {
                0.0
            }
        })
        .collect()
}

// ---------------------------------------------------------------- the index

struct TermCourse {
    code: String,
    class_no: Option<String>,
    six: Option<String>,
    edunex: Option<String>,
    edunex_course_id: Option<f64>,
    sks: Option<f64>,
}

fn read<T: DeserializeOwned>(snapshot: &Snapshot, name: &str) -> Option<T> {
    serde_json::from_value(snapshot.dataset(name)?.clone()).ok()
}

/// This term's courses (`termCourses` in src/core/saved.ts): SIX's list, joined with Edunex's of the same
/// term, else Edunex's.
fn term_courses(snapshot: &Snapshot) -> Vec<TermCourse> {
    let edunex: Vec<edunex_core::models::Course> =
        read(snapshot, "edunex.courses").unwrap_or_default();
    let six: Option<Vec<SixCourse>> = read(snapshot, "six.courses");
    let term = snapshot
        .dataset("six.student")
        .and_then(|s| s["term"].as_str())
        .map(String::from);
    let from_edunex = |c: &edunex_core::models::Course| TermCourse {
        code: c.code.clone(),
        class_no: c.class_no.clone(),
        six: None,
        edunex: Some(c.name.clone()),
        edunex_course_id: Some(c.edunex.course_id),
        sks: None,
    };
    let Some(term) = term else {
        return edunex.iter().map(from_edunex).collect();
    };
    let same: Vec<&edunex_core::models::Course> =
        edunex.iter().filter(|c| c.term == term).collect();
    let Some(six) = six else {
        return same.into_iter().map(from_edunex).collect();
    };
    six.iter()
        .map(|c| {
            let found = same
                .iter()
                .find(|e| e.code == c.code && e.class_no == c.class_no)
                .or_else(|| same.iter().find(|e| e.code == c.code));
            TermCourse {
                code: c.code.clone(),
                class_no: c.class_no.clone(),
                six: Some(c.name.clone()),
                edunex: found.map(|e| e.name.clone()),
                edunex_course_id: found.map(|e| e.edunex.course_id),
                sks: c.sks,
            }
        })
        .collect()
}

fn first_line(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if line.chars().count() > 140 {
        format!("{}…", line.chars().take(139).collect::<String>())
    } else {
        line.to_string()
    }
}

struct Builder {
    entries: Vec<Entry>,
    vocabulary: Vec<String>,
    places: HashMap<String, usize>,
}

impl Builder {
    fn add(
        &mut self,
        item: Item,
        fields: &[(Option<&str>, f32)],
        own_code: Option<&str>,
        done: bool,
    ) {
        let mut words: Vec<usize> = Vec::new();
        let mut weights: Vec<f32> = Vec::new();
        for (text, weight) in fields {
            let Some(text) = text.filter(|t| !t.is_empty()) else {
                continue;
            };
            for word in words_of(&fold(text)) {
                let at = match self.places.get(&word) {
                    Some(&at) => at,
                    None => {
                        self.vocabulary.push(word.clone());
                        self.places.insert(word, self.vocabulary.len() - 1);
                        self.vocabulary.len() - 1
                    }
                };
                match words.iter().position(|&w| w == at) {
                    None => {
                        words.push(at);
                        weights.push(*weight);
                    }
                    Some(known) if weights[known] < *weight => weights[known] = *weight,
                    Some(_) => {}
                }
            }
        }
        self.entries.push(Entry {
            title: fold(&item.title),
            code: own_code.map(|c| fold(c).replace(' ', "")),
            item,
            words,
            weights,
            done,
        });
    }
}

/// One index over everything the Student can jump to, in `lang`.
pub fn index(snapshot: &Snapshot, lang: Lang) -> Index {
    let now = snapshot.now as f64;
    let mut b = Builder {
        entries: Vec::new(),
        vocabulary: Vec::new(),
        places: HashMap::new(),
    };
    let courses = term_courses(snapshot);
    let by_code: HashMap<&str, &TermCourse> =
        courses.iter().map(|c| (c.code.as_str(), c)).collect();
    let known = |code: &str| by_code.is_empty() || by_code.contains_key(code);
    let catalog: HashMap<String, String> = read::<CourseCatalog>(snapshot, "itb.catalog")
        .map(|c| {
            c.courses
                .into_iter()
                .filter(|c| by_code.contains_key(c.code.as_str()))
                .map(|c| (c.code, c.name))
                .collect()
        })
        .unwrap_or_default();
    let course_words = |code: &str| -> String {
        let course = by_code.get(code);
        [
            Some(code.to_string()),
            course.and_then(|c| c.six.clone()),
            course.and_then(|c| c.edunex.clone()),
            catalog.get(code).cloned(),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
    };
    let name_of = |c: &TermCourse| -> String {
        match lang {
            Lang::Id => c
                .six
                .clone()
                .or_else(|| catalog.get(&c.code).cloned())
                .or_else(|| c.edunex.clone())
                .unwrap_or_else(|| c.code.clone()),
            Lang::En => c
                .edunex
                .clone()
                .or_else(|| c.six.clone())
                .unwrap_or_else(|| c.code.clone()),
        }
    };
    let display_name = |code: &str| by_code.get(code).map_or(code.to_string(), |c| name_of(c));

    for course in &courses {
        let title = name_of(course);
        let aliases = format!(
            "{} {} {}",
            course.six.as_deref().unwrap_or(""),
            course.edunex.as_deref().unwrap_or(""),
            catalog.get(&course.code).map_or("", String::as_str)
        );
        b.add(
            Item {
                key: format!("course:{}", course.code),
                kind: Kind::Course,
                title: title.clone(),
                code: Some(course.code.clone()),
                target: route("course", course.code.clone(), ""),
                what: What::Course {
                    class_no: course.class_no.clone(),
                    sks: course.sks,
                },
            },
            &[
                (Some(&title), TITLE),
                (Some(&course.code), TITLE),
                (Some(&aliases), ALIAS),
            ],
            Some(&course.code),
            false,
        );
    }

    let tasks: Vec<Task> = read(snapshot, "edunex.tasks").unwrap_or_default();
    for task in &tasks {
        if take_home_kind(task).is_some() || !known(&task.course_code) {
            continue;
        }
        let done = !is_open_status(task_status(task, now));
        let words = course_words(&task.course_code);
        b.add(
            Item {
                key: format!("task:{}", task.id),
                kind: Kind::Task,
                title: task.title.clone(),
                code: Some(task.course_code.clone()),
                target: route("task", format!("{}", task.id as i64), ""),
                what: What::Task(Box::new(task.clone())),
            },
            &[
                (Some(&task.title), TITLE),
                (task.module.as_ref().map(|m| m.name.as_str()), CONTEXT),
                (Some(&words), CONTEXT),
            ],
            None,
            done,
        );
    }

    // Exams still ahead first, soonest first; a past one never beats one to come.
    let world = World::from_snapshot(snapshot);
    let mut exams = world.exams().unwrap_or_default();
    let time = |e: &Exam| {
        e.at.or(e.week.as_ref().map(|w| w.start))
            .unwrap_or(f64::MAX)
    };
    exams.sort_by(|a, b| {
        time(a)
            .partial_cmp(&time(b))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.course_code.cmp(&b.course_code))
    });
    let marks = world.marks.clone();
    let mut ordered: Vec<(Exam, bool)> = exams
        .into_iter()
        .map(|e| {
            let past = !exam_ahead(&e, now, &marks);
            (e, past)
        })
        .collect();
    ordered.sort_by_key(|(_, past)| *past);
    let outline: BTreeMap<String, CourseOutline> =
        read(snapshot, "edunex.outline").unwrap_or_default();
    for (exam, past) in ordered {
        let kind = translate(lang, &format!("exam.kind.{}", exam.kind.name()), &[]);
        let take_home_only =
            exam.six.is_empty() && exam.edunex.is_empty() && !exam.tasks.is_empty();
        let title = if take_home_only {
            exam.tasks[0].title.clone()
        } else {
            exam.edunex
                .first()
                .and_then(|e| e.title.clone())
                .unwrap_or_else(|| {
                    format!("{kind} {}", display_name(&exam.course_code))
                        .trim()
                        .to_string()
                })
        };
        let modules: Vec<String> = if exam.in_outline {
            outline
                .get(&exam.course_code)
                .map(|o| {
                    o.modules
                        .iter()
                        .filter(|m| exam_kind(Some(m.title.as_str())) == Some(exam.kind))
                        .map(|m| m.title.clone())
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let session = exam.six.first();
        let own: Vec<String> = session
            .map(|s| {
                format!(
                    "{} {} {}",
                    s.activity,
                    s.course_name,
                    s.room.as_deref().unwrap_or("")
                )
            })
            .into_iter()
            .chain(exam.tasks.iter().map(|t| t.title.clone()))
            .chain(exam.edunex.iter().filter_map(|e| e.title.clone()))
            .chain(modules)
            .chain(std::iter::once(kind.clone()))
            .filter(|s| !s.is_empty())
            .collect();
        let own = own.join(" ");
        let others: Vec<String> = exam
            .tasks
            .iter()
            .map(|t| t.title.clone())
            .chain(exam.edunex.iter().filter_map(|e| e.title.clone()))
            .filter(|n| !n.is_empty() && *n != title)
            .collect();
        let words = course_words(&exam.course_code);
        let mut fields: Vec<(Option<&str>, f32)> = vec![(Some(&title), TITLE)];
        fields.extend(others.iter().map(|n| (Some(n.as_str()), TITLE)));
        fields.push((Some(&own), CONTEXT));
        fields.push((Some(&words), CONTEXT));
        b.add(
            Item {
                key: format!("exam:{}", exam.id),
                kind: Kind::Exam,
                title: title.clone(),
                code: Some(exam.course_code.clone()),
                target: route("exam", exam.id.clone(), ""),
                what: What::Exam {
                    exam: Box::new(exam.clone()),
                    past,
                },
            },
            &fields,
            None,
            false,
        );
    }

    let edunex_courses: Vec<edunex_core::models::Course> =
        read(snapshot, "edunex.courses").unwrap_or_default();
    let main_of = |code: &str| -> f64 {
        by_code
            .get(code)
            .and_then(|c| c.edunex_course_id)
            .or_else(|| {
                edunex_courses
                    .iter()
                    .find(|c| c.code == code)
                    .map(|c| c.edunex.course_id)
            })
            .unwrap_or(-1.0)
    };
    let mut module_places: HashMap<String, HashMap<i64, ModulePlace>> = HashMap::new();
    for (code, o) in &outline {
        if !known(code) {
            continue;
        }
        let main = main_of(code);
        let mut counts: HashMap<i64, f64> = HashMap::new();
        let mut places = HashMap::new();
        let words = course_words(code);
        for module in &o.modules {
            let number = module.number.unwrap_or_else(|| {
                counts
                    .get(&(module.course_id as i64))
                    .copied()
                    .unwrap_or(0.0)
                    + 1.0
            });
            counts.insert(module.course_id as i64, number);
            let place = ModulePlace {
                id: module.id,
                title: module.title.clone(),
                number,
                parent: module.course_id != main,
            };
            places.insert(module.id as i64, place.clone());
            b.add(
                Item {
                    key: format!("module:{}", module.id),
                    kind: Kind::Module,
                    title: module.title.clone(),
                    code: Some(code.clone()),
                    target: Target::Route {
                        screen: "course".into(),
                        key: code.clone(),
                        tab: format!("modules:{}", module.id as i64),
                    },
                    what: What::Module(place),
                },
                &[(Some(&module.title), TITLE), (Some(&words), CONTEXT)],
                None,
                false,
            );
        }
        module_places.insert(code.clone(), places);
    }

    let materials: BTreeMap<String, Vec<Material>> =
        read(snapshot, "edunex.materials").unwrap_or_default();
    for (code, list) in &materials {
        if !known(code) {
            continue;
        }
        let main = main_of(code);
        let words = course_words(code);
        for material in list {
            let module = material.module_id.and_then(|id| {
                module_places
                    .get(code)
                    .and_then(|p| p.get(&(id as i64)))
                    .cloned()
            });
            if material.module_id.is_some() && module.is_none() {
                continue;
            }
            let open_at = module.as_ref().map_or(-material.course_id, |m| m.id);
            let joint = module
                .as_ref()
                .map_or(material.course_id != main, |m| m.parent);
            let module_title = module.as_ref().map(|m| m.title.clone());
            b.add(
                Item {
                    key: format!("material:{}", material.id),
                    kind: Kind::Material,
                    title: material.title.clone(),
                    code: Some(code.clone()),
                    target: Target::Route {
                        screen: "course".into(),
                        key: code.clone(),
                        tab: format!("modules:{}", open_at as i64),
                    },
                    what: What::Material {
                        material: Box::new(material.clone()),
                        module,
                        joint,
                    },
                },
                &[
                    (Some(&material.title), TITLE),
                    (module_title.as_deref(), CONTEXT),
                    (Some(&words), CONTEXT),
                ],
                None,
                false,
            );
        }
    }

    let announcements: BTreeMap<String, Vec<Announcement>> =
        read(snapshot, "edunex.announcements").unwrap_or_default();
    for (code, list) in &announcements {
        if !known(code) {
            continue;
        }
        let words = course_words(code);
        for announcement in list {
            let title = first_line(&announcement.text);
            if title.is_empty() {
                continue;
            }
            b.add(
                Item {
                    key: format!("announcement:{}", announcement.id),
                    kind: Kind::Announcement,
                    title: title.clone(),
                    code: Some(code.clone()),
                    target: route("course", code.clone(), "announcements"),
                    what: What::Announcement(Box::new(announcement.clone())),
                },
                &[(Some(&title), TITLE), (Some(&words), CONTEXT)],
                None,
                false,
            );
        }
    }

    let other = if lang == Lang::Id { Lang::En } else { Lang::Id };
    let t = |l: Lang, key: &str| translate(l, key, &[]);
    for spec in SCREENS {
        let title = t(lang, spec.label);
        let alias = format!("search.alias.{}", spec.id);
        let aliases = format!(
            "{} {} {}",
            t(other, spec.label),
            t(Lang::Id, &alias),
            t(Lang::En, &alias)
        );
        let within_words = spec
            .within
            .map(|k| format!("{} {}", t(Lang::Id, k), t(Lang::En, k)));
        b.add(
            Item {
                key: format!("screen:{}", spec.id),
                kind: Kind::Screen,
                title: title.clone(),
                code: None,
                target: (spec.target)(),
                what: What::Screen {
                    id: spec.id,
                    within: spec.within.map(|k| t(lang, k)),
                    shortcut: spec.shortcut,
                },
            },
            &[
                (Some(&title), TITLE),
                (Some(&aliases), ALIAS),
                (within_words.as_deref(), CONTEXT),
            ],
            None,
            false,
        );
    }
    for (action, key) in [
        ("refresh", "search.action.refresh"),
        ("theme", "search.action.theme"),
    ] {
        let title = t(lang, key);
        let alias = format!("search.alias.action.{action}");
        let aliases = format!(
            "{} {} {}",
            t(other, key),
            t(Lang::Id, &alias),
            t(Lang::En, &alias)
        );
        b.add(
            Item {
                key: format!("action:{action}"),
                kind: Kind::Action,
                title: title.clone(),
                code: None,
                target: if action == "refresh" {
                    Target::Refresh
                } else {
                    Target::Theme
                },
                what: What::Action {
                    theme: action == "theme",
                },
            },
            &[(Some(&title), TITLE), (Some(&aliases), ALIAS)],
            None,
            false,
        );
    }
    Index {
        entries: b.entries,
        vocabulary: b.vocabulary,
    }
}

fn by_deadline(a: &Task, b: &Task) -> std::cmp::Ordering {
    let due = |t: &Task| t.due_at.unwrap_or(9_007_199_254_740_991.0);
    due(a)
        .partial_cmp(&due(b))
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| a.id.partial_cmp(&b.id).unwrap_or(std::cmp::Ordering::Equal))
}

fn task_of(item: &Item) -> Option<&Task> {
    match &item.what {
        What::Task(task) => Some(task),
        _ => None,
    }
}

/// Every item matching all the query's words, best first, grouped by kind in the order of their best item.
pub fn search(index: &Index, query: &str, per_group: usize) -> Vec<Group> {
    let folded = fold(query);
    if folded.is_empty() {
        return Vec::new();
    }
    let mut tokens: Vec<&str> = Vec::new();
    for t in folded.split(' ') {
        if !tokens.contains(&t) {
            tokens.push(t);
        }
    }
    let compact: String = tokens.concat();
    let scores: Vec<Vec<f32>> = tokens
        .iter()
        .map(|t| score_vocabulary(&index.vocabulary, t))
        .collect();
    let mut hits: Vec<(usize, f32)> = Vec::new();
    'entries: for (order, entry) in index.entries.iter().enumerate() {
        let mut score = 0.0;
        for token_scores in &scores {
            let best = entry
                .words
                .iter()
                .zip(&entry.weights)
                .map(|(&w, &weight)| token_scores[w] * weight)
                .fold(0.0, f32::max);
            if best == 0.0 {
                continue 'entries;
            }
            score += best;
        }
        if let Some(code) = &entry.code {
            if *code == compact {
                score += 1000.0;
            } else if compact.chars().count() >= 2 && code.starts_with(&compact) {
                score += 600.0;
            }
        }
        if entry.title.starts_with(&folded) {
            score += 300.0;
        } else if entry.title.contains(&format!(" {folded}")) {
            score += 120.0;
        }
        score += entry.item.kind.bias() + if entry.done { DONE_TASK } else { 0.0 };
        hits.push((order, score));
    }
    hits.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    let mut groups: Vec<(GroupKind, Vec<(usize, f32)>)> = Vec::new();
    for hit in hits {
        let entry = &index.entries[hit.0];
        let kind = if entry.done {
            GroupKind::DoneTask
        } else {
            GroupKind::Of(entry.item.kind)
        };
        match groups.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, list)) => list.push(hit),
            None => groups.push((kind, vec![hit])),
        }
    }
    groups
        .into_iter()
        .map(|(kind, mut found)| {
            if kind == GroupKind::Of(Kind::Task) {
                let best = found[0].1;
                let (mut close, far): (Vec<_>, Vec<_>) =
                    found.into_iter().partition(|h| best - h.1 < 100.0);
                close.sort_by(|a, b| {
                    let (ta, tb) = (
                        task_of(&index.entries[a.0].item),
                        task_of(&index.entries[b.0].item),
                    );
                    match (ta, tb) {
                        (Some(ta), Some(tb)) => by_deadline(ta, tb),
                        _ => std::cmp::Ordering::Equal,
                    }
                });
                close.extend(far);
                found = close;
            }
            Group {
                kind,
                items: found
                    .into_iter()
                    .take(per_group)
                    .map(|(i, _)| index.entries[i].item.clone())
                    .collect(),
            }
        })
        .collect()
}

/// Before anything is typed (`suggestions`).
pub fn suggestions(index: &Index, now: f64, recent: &[String]) -> Vec<Group> {
    let items: Vec<&Item> = index.entries.iter().map(|e| &e.item).collect();
    let lately: Vec<Item> = recent
        .iter()
        .filter_map(|key| items.iter().find(|i| i.key == *key).map(|i| (*i).clone()))
        .take(4)
        .collect();
    let shown: HashSet<&str> = lately.iter().map(|i| i.key.as_str()).collect();
    let mut tasks: Vec<Item> = items
        .iter()
        .filter(|i| {
            task_of(i).is_some_and(|t| is_open_status(task_status(t, now)))
                && !shown.contains(i.key.as_str())
        })
        .map(|i| (*i).clone())
        .collect();
    tasks.sort_by(|a, b| by_deadline(task_of(a).unwrap(), task_of(b).unwrap()));
    tasks.truncate(3);
    let of = |kind: Kind, keep: &dyn Fn(&Item) -> bool| -> Vec<Item> {
        items
            .iter()
            .filter(|i| i.kind == kind && keep(i))
            .map(|i| (*i).clone())
            .collect()
    };
    let groups = vec![
        Group {
            kind: GroupKind::Recent,
            items: lately.clone(),
        },
        Group {
            kind: GroupKind::Of(Kind::Task),
            items: tasks,
        },
        Group {
            kind: GroupKind::Of(Kind::Course),
            items: of(Kind::Course, &|i| !shown.contains(i.key.as_str())),
        },
        Group {
            kind: GroupKind::Of(Kind::Screen),
            items: of(Kind::Screen, &|i| {
                matches!(i.what, What::Screen { within: None, .. })
            }),
        },
        Group {
            kind: GroupKind::Of(Kind::Action),
            items: of(Kind::Action, &|_| true),
        },
    ];
    groups.into_iter().filter(|g| !g.items.is_empty()).collect()
}

// ---------------------------------------------------------------- rows

/// One row of the palette, as drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: String,
    pub title: String,
    pub detail: String,
    /// The mark's icon file under `icons/shell/`.
    pub icon: &'static str,
    pub code: Option<String>,
    /// "Ctrl" + this, for the six places.
    pub shortcut: String,
    /// Where kinds mix (lately opened): what it is.
    pub kind_word: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RowGroup {
    pub label: String,
    pub rows: Vec<Row>,
}

fn status_word(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::NotStarted => "not_started",
        TaskStatus::Draft => "draft",
        TaskStatus::Submitted => "submitted",
        TaskStatus::Overdue => "overdue",
        TaskStatus::Closed => "closed",
        TaskStatus::InReview => "in_review",
        TaskStatus::Returned => "returned",
    }
}

fn icon_of(item: &Item) -> &'static str {
    match &item.what {
        What::Screen { id, .. } => match *id {
            "home" => "home",
            "tasks" => "list-checks",
            "schedule" => "calendar",
            "presence" => "hand",
            "grades" => "graduation-cap",
            "plan" => "book-open",
            "plan.planner" => "route",
            "plan.curriculum" => "layers",
            "plan.krs" => "clipboard-check",
            "plan.bills" => "wallet",
            "plan.deadlines" => "calendar-clock",
            _ => "settings",
        },
        What::Material { material, .. } => match material.r#type.as_str() {
            "video" | "ms-teams" | "zoom" | "gmeet" | "vicon" => "video",
            "text" => "sticky-note",
            "url" => "link",
            _ => "file-text",
        },
        What::Action { theme } => {
            if *theme {
                "moon"
            } else {
                "refresh"
            }
        }
        What::Course { .. } => "book-open",
        What::Task(_) => "list-checks",
        What::Exam { .. } => "graduation-cap",
        What::Module(_) => "layout-grid",
        What::Announcement(_) => "megaphone",
    }
}

/// The row's second line: the course's code, then what this result is and when (`detailOf`).
fn detail_of(item: &Item, w: &Words, now: f64, next_theme: &str) -> String {
    let code = item.code.clone().unwrap_or_default();
    let mut parts: Vec<String> = vec![code];
    match &item.what {
        What::Course { class_no, sks } => {
            if let Some(no) = class_no {
                parts.push(w.ts("search.class", "classNo", no));
            }
            if let Some(sks) = sks {
                parts.push(w.tv("search.sks", &[("sks", Var::Num(*sks))]));
            }
        }
        What::Task(task) => {
            let status = task_status(task, now);
            if status != TaskStatus::NotStarted {
                parts.push(w.t(&format!("taskStatus.{}", status_word(status))));
            }
            if is_open_status(status)
                && let Some(due) = task.due_at
            {
                parts.push(w.ts("search.due", "when", &w.f.due_label(due)));
            }
        }
        What::Exam { exam, past } => {
            let take_home_only =
                exam.six.is_empty() && exam.edunex.is_empty() && !exam.tasks.is_empty();
            let kind = w.t(&format!("exam.kind.{}", exam.kind.name()));
            if take_home_only {
                parts.push(w.ts("task.takeHome", "kind", &kind));
            }
            let when = if let Some(s) = exam.six.first() {
                facts(&[
                    &format!(
                        "{}, {}",
                        w.f.relative_day(s.start),
                        w.f.time_range(s.start, s.end)
                    ),
                    s.room.as_deref().unwrap_or(""),
                ])
            } else if let Some(at) = exam.at {
                w.f.due_label(at)
            } else if let Some(week) = &exam.week {
                w.tv(
                    "search.examWeek",
                    &[
                        ("kind", Var::Str(kind.clone())),
                        (
                            "range",
                            Var::Str(w.f.day_range(&week.first_day, &week.last_day)),
                        ),
                    ],
                )
            } else {
                w.t("search.noDate")
            };
            parts.push(when);
            if *past {
                parts.push(w.t("deadlines.past"));
            }
        }
        What::Material { module, joint, .. } => {
            if *joint {
                parts.push(w.t("course.jointClass"));
            }
            match module {
                Some(m) => {
                    parts.push(w.tv("course.module", &[("no", Var::Num(m.number))]));
                    parts.push(m.title.clone());
                }
                None => parts.push(w.t("course.intro")),
            }
        }
        What::Module(m) => {
            if m.parent {
                parts.push(w.t("course.jointClass"));
            }
            parts.push(w.tv("course.module", &[("no", Var::Num(m.number))]));
        }
        What::Announcement(a) => {
            if let Some(at) = a.posted_at {
                parts.push(w.f.relative_day(at));
            }
        }
        What::Screen { within, .. } => {
            if let Some(within) = within {
                parts.push(within.clone());
            }
        }
        What::Action { theme } => {
            if *theme {
                return w.ts(
                    "search.action.themeTo",
                    "theme",
                    &w.t(&format!("settings.theme.{next_theme}")),
                );
            }
        }
    }
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    facts(&refs)
}

/// The groups as the palette draws them; `next_theme`: "light" or "dark", what the theme verb switches to.
pub fn rows(groups: &[Group], w: &Words, now: f64, next_theme: &str) -> Vec<RowGroup> {
    groups
        .iter()
        .map(|g| RowGroup {
            label: w.t(&format!("search.group.{}", g.kind.id())),
            rows: g
                .items
                .iter()
                .map(|item| Row {
                    key: item.key.clone(),
                    title: item.title.clone(),
                    detail: detail_of(item, w, now, next_theme),
                    icon: icon_of(item),
                    code: item.code.clone(),
                    shortcut: match &item.what {
                        What::Screen {
                            shortcut: Some(s), ..
                        } => (*s).to_string(),
                        _ => String::new(),
                    },
                    kind_word: if g.kind == GroupKind::Recent
                        && !matches!(
                            item.what,
                            What::Screen {
                                shortcut: Some(_),
                                ..
                            }
                        ) {
                        w.t(&format!("search.type.{}", item.kind.id()))
                    } else {
                        String::new()
                    },
                })
                .collect(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang as VmLang;

    fn demo() -> (Snapshot, Index) {
        let snapshot = Snapshot::demo();
        let index = index(&snapshot, Lang::Id);
        (snapshot, index)
    }

    fn keys(groups: &[Group]) -> Vec<String> {
        groups
            .iter()
            .flat_map(|g| g.items.iter().map(|i| i.key.clone()))
            .collect()
    }

    #[test]
    fn folding_drops_case_accents_and_punctuation() {
        assert_eq!(fold("  Ékonomi—dan  INOVASI! "), "ekonomi dan inovasi");
        assert_eq!(words_of("pl3002"), ["pl3002", "pl", "3002"]);
        assert_eq!(words_of("02"), ["02", "2"]);
        assert_eq!(words_of("modul02"), ["modul02", "modul", "02", "2"]);
    }

    #[test]
    fn an_exact_course_code_ranks_first() {
        let (_, index) = demo();
        let found = search(&index, "pl3002", 6);
        assert_eq!(found[0].kind, GroupKind::Of(Kind::Course));
        assert_eq!(found[0].items[0].key, "course:PL3002");
        let spaced = search(&index, "PL 3002", 6);
        assert_eq!(spaced[0].items[0].key, "course:PL3002");
    }

    #[test]
    fn a_typo_still_finds_a_place_but_a_code_never_fuzzes() {
        let (_, index) = demo();
        assert!(keys(&search(&index, "jadwl", 6)).contains(&"screen:schedule".to_string()));
        assert!(!keys(&search(&index, "pl3032", 6)).contains(&"course:PL3002".to_string()));
    }

    #[test]
    fn words_in_any_order_must_all_match() {
        let (_, index) = demo();
        assert!(search(&index, "zzzz qqqq", 6).is_empty());
        assert!(search(&index, "   ", 6).is_empty());
    }

    #[test]
    fn nothing_typed_offers_recent_next_tasks_courses_places_and_verbs() {
        let (snapshot, index) = demo();
        let groups = suggestions(
            &index,
            snapshot.now as f64,
            &["screen:grades".into(), "gone:1".into()],
        );
        let kinds: Vec<&str> = groups.iter().map(|g| g.kind.id()).collect();
        assert_eq!(kinds, ["recent", "task", "course", "screen", "action"]);
        assert_eq!(groups[0].items[0].key, "screen:grades");
        assert!(groups[1].items.len() <= 3);
        // The places, not their tabs.
        assert_eq!(groups[3].items.len(), 7);
    }

    #[test]
    fn rows_carry_the_shortcut_the_detail_and_the_theme_verb_says_where_it_goes() {
        let (snapshot, index) = demo();
        let now = snapshot.now as f64;
        let w = Words::new(VmLang::Id, now);
        let groups = suggestions(&index, now, &[]);
        let drawn = rows(&groups, &w, now, "dark");
        let places = drawn
            .iter()
            .find(|g| g.label == w.t("search.group.screen"))
            .unwrap();
        assert_eq!(places.rows[0].shortcut, "1");
        let verbs = drawn.last().unwrap();
        let theme = verbs.rows.iter().find(|r| r.key == "action:theme").unwrap();
        assert_eq!(
            theme.detail,
            w.ts(
                "search.action.themeTo",
                "theme",
                &w.t("settings.theme.dark")
            )
        );
        let course = drawn
            .iter()
            .find(|g| g.label == w.t("search.group.course"))
            .unwrap();
        assert!(
            course.rows[0]
                .detail
                .starts_with(course.rows[0].code.as_deref().unwrap())
        );
        assert!(!course.rows[0].detail.ends_with(" · "));
    }

    #[test]
    fn tasks_handed_in_sink_into_their_own_group() {
        let (_, index) = demo();
        let groups = search(&index, "tugas", 20);
        if let Some(done) = groups.iter().position(|g| g.kind == GroupKind::DoneTask) {
            let open = groups
                .iter()
                .position(|g| g.kind == GroupKind::Of(Kind::Task));
            assert!(open.is_none_or(|o| o < done));
        }
    }
}
