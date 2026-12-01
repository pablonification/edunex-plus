//! Edunex course pages (`edunex/course-page.ts`, #74): each course's outline (modules, lecturer, the
//! published grade) and materials, its Presence sessions, announcements and exams. A class's parent and child
//! Edunex courses are read together and kept under the course code. Calls go one after another, except a
//! course's module contents, a few at a time.

use super::client::EdunexClient;
use super::feeds::{MINUTE, fetch_courses};
use super::schema::Schema;
use super::schema::build::*;
use super::task_records::num;
use super::tasks::ids_of;
use super::times::{WIB_OFFSET, date_utc, parse_zoned};
use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::sources::source::{Datasets, Feed, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::js::{number_of as js_number, number_to_string as js_string};
use edunex_core::models::datasets as ds;
use edunex_core::models::{
    Announcement, Course, CourseModule, CourseOutline, EdunexExam, GradebookGrade, Material,
    PresenceSession, PresenceSessionCountsByItem, PresenceSessionRecorded, UnopenedModule,
};
use regex::Regex;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Weak};

const HOUR: Millis = 60 * MINUTE;
/// The page size Edunex's own website asks for.
const PRESENCE_PAGE: usize = 10;

// ---------------------------------------------------------------- vendor shapes

fn stamp() -> Schema {
    nullish(Schema::String)
}

static MODULE_RECORD: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![
        ("type", Schema::LitStr("modules")),
        ("id", Schema::String),
        (
            "attributes",
            obj(vec![
                ("course_id", Schema::Number),
                ("index", Schema::Number),
                ("name", Schema::String),
                ("is_active", union(vec![Schema::Bool, Schema::Number])),
                ("created_at", stamp()),
                ("start_at", stamp()),
                (
                    "is_date_restricted",
                    nullish(union(vec![Schema::Bool, Schema::Number])),
                ),
            ]),
        ),
    ])
});

/// GET /course/courses/{id}?include=modules,…
pub static COURSE_DETAIL: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![
        (
            "data",
            obj(vec![
                ("id", Schema::String),
                (
                    "attributes",
                    obj(vec![
                        ("lecturer", nullish(Schema::String)),
                        (
                            "credit",
                            nullish(union(vec![Schema::String, Schema::Number])),
                        ),
                        ("major", nullish(Schema::String)),
                        ("gradebook_publish", nullish(Schema::Bool)),
                    ]),
                ),
            ]),
        ),
        ("included", opt(arr(loose(vec![("type", Schema::String)])))),
    ])
});

/// GET /course/contents/?filter[contentable_id][is]=…&filter[contentable_type][is]=…
pub static CONTENTS: LazyLock<Schema> = LazyLock::new(|| {
    let name_or_id = || nullish(union(vec![Schema::String, Schema::Number]));
    obj(vec![
        ("meta", opt(obj(vec![("total", Schema::Number)]))),
        (
            "data",
            arr(obj(vec![
                ("id", union(vec![Schema::String, Schema::Number])),
                (
                    "attributes",
                    obj(vec![
                        ("contentable_type", Schema::String),
                        ("contentable_id", Schema::Number),
                        ("name", Schema::String),
                        ("type", Schema::String),
                        ("content", null(Schema::String)),
                        ("size", name_or_id()),
                        ("created_by", name_or_id()),
                        ("updated_by", name_or_id()),
                        ("created_at", stamp()),
                        ("updated_at", stamp()),
                    ]),
                ),
            ])),
        ),
    ])
});

/// GET /course/presences?filter[course_id][is]=&filter[class_id][is]=&sort=start_at&page[limit]=&page[offset]=
pub static PRESENCES: LazyLock<Schema> = LazyLock::new(|| {
    let id = || union(vec![Schema::String, Schema::Number]);
    obj(vec![
        ("meta", obj(vec![("total", Schema::Number)])),
        (
            "data",
            arr(obj(vec![
                ("id", id()),
                (
                    "attributes",
                    obj(vec![
                        ("course_id", Schema::Number),
                        ("class_id", Schema::Number),
                        ("start_at", Schema::String),
                        ("end_at", Schema::String),
                        ("presence_start", null(Schema::String)),
                        ("presence_end", null(Schema::String)),
                        ("topic", null(Schema::String)),
                        ("note", nullish(Schema::String)),
                        (
                            "presentable",
                            nullish(arr(obj(vec![
                                ("presentable", Schema::String),
                                ("presentable_id", id()),
                            ]))),
                        ),
                        ("url", nullish(Schema::String)),
                        (
                            "attandance",
                            null(obj(vec![
                                ("status", null(Schema::Number)),
                                ("presence_at", null(Schema::String)),
                            ])),
                        ),
                    ]),
                ),
            ])),
        ),
    ])
});

/// GET /course/announcements/course/{id}
pub static ANNOUNCEMENTS: LazyLock<Schema> = LazyLock::new(|| {
    arr(obj(vec![
        ("id", Schema::Number),
        ("announcement", Schema::String),
        ("created_at", stamp()),
        ("creator", nullish(obj(vec![("name", Schema::String)]))),
    ]))
});

/// GET /exam/exams?filter[course_id][is]=. No exam was ever recorded, so only the envelope and an id.
pub static EXAMS: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![(
        "data",
        arr(obj(vec![
            ("id", union(vec![Schema::String, Schema::Number])),
            ("attributes", opt(record(Schema::Unknown))),
        ])),
    )])
});

/// GET /gradebook?course_id=&class_id=
pub static GRADEBOOK: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![(
        "students",
        arr(obj(vec![
            ("code", Schema::String),
            ("total", null(Schema::Number)),
            ("index", null(Schema::String)),
        ])),
    )])
});

// ---------------------------------------------------------------- helpers on parsed values

fn str_of<'v>(value: &'v Value, key: &str) -> Option<&'v str> {
    value.get(key).and_then(Value::as_str)
}

/// `value?.trim() || null`.
fn trimmed(value: Option<&str>) -> Option<String> {
    value
        .map(crate::html::js_trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
}

/// JavaScript truthiness of a JSON value.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}

// ---------------------------------------------------------------- feeds

/// The courses a run reads for: the courses feed's read when there is one, else one more read of the list.
fn courses(context: &dyn SourceContext, client: &EdunexClient) -> Result<Vec<Course>, EngineError> {
    if context.get::<ds::EdunexCourses>().is_none() {
        context.run_now_and_wait(Box::new(|feed| feed == "edunex.courses"));
    }
    // TS awaits `courses`, an async function: the run goes on a moment later, once the runs started with it
    // have reached Edunex's line.
    context.clock().hold_result();
    match context.get::<ds::EdunexCourses>() {
        Some(courses) => Ok(courses),
        None => fetch_courses(client),
    }
}

type Reader<T> = fn(&EdunexClient, &Course) -> Result<Vec<T>, EngineError>;
type Store<T> = fn(&dyn SourceContext, &BTreeMap<String, Vec<T>>) -> Result<bool, EngineError>;

fn per_course<T: 'static>(
    context: &Arc<dyn SourceContext>,
    client: &EdunexClient,
    name: &str,
    priority: Priority,
    every: Millis,
    read: Reader<T>,
    store: Store<T>,
) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let client = client.clone();
    let mut feed = Feed::new(name, every, every / 10, move |current, notes| {
        let Some(context) = weak.upgrade() else {
            return Ok(());
        };
        let context = context.for_read(notes.clone());
        let client = client.noted(notes);
        let mut value = BTreeMap::new();
        for course in courses(&*context, &client)? {
            if !current() {
                return Ok(());
            }
            value.insert(course.code.clone(), read(&client, &course)?);
        }
        if current() {
            store(&*context, &value)?;
        }
        Ok(())
    });
    feed.priority = priority;
    context.feed(feed);
}

/// One run of "edunex.materials": the outline and the materials together (a module's materials by its id).
pub fn run_materials(
    context: &dyn SourceContext,
    client: &EdunexClient,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let nim = context.get::<ds::EdunexAccount>().map(|a| a.nim);
    let mut outlines = BTreeMap::new();
    let mut materials = BTreeMap::new();
    for course in courses(context, client)? {
        if !current() {
            return Ok(());
        }
        let outline = fetch_outline(client, &course, nim.as_deref())?;
        materials.insert(
            course.code.clone(),
            fetch_materials(client, &course, &outline.modules)?,
        );
        outlines.insert(course.code.clone(), outline);
    }
    if !current() {
        return Ok(());
    }
    context.set::<ds::EdunexOutline>(&outlines, &[])?;
    context.set::<ds::EdunexMaterials>(&materials, &[])?;
    Ok(())
}

pub fn register_course_page_feeds(context: &Arc<dyn SourceContext>, client: &EdunexClient) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let materials_client = client.clone();
    let mut materials = Feed::new(
        "edunex.materials",
        HOUR,
        6 * MINUTE,
        move |current, read| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let client = materials_client.noted(read);
            run_materials(&*context, &client, current)
        },
    );
    // A call per module of every course (60 or so): after everything else; a new material comes on its
    // notification anyway, so a refresh soon after a read leaves it be.
    materials.priority = Priority::Later;
    materials.refresh_after = Some(30 * MINUTE);
    context.feed(materials);
    // Today's Presence windows, on Beranda.
    per_course(
        context,
        client,
        "edunex.presence",
        Priority::Now,
        30 * MINUTE,
        fetch_presence,
        |c, v| c.set::<ds::EdunexPresence>(v, &[]),
    );
    per_course(
        context,
        client,
        "edunex.announcements",
        Priority::Soon,
        HOUR,
        fetch_announcements,
        |c, v| c.set::<ds::EdunexAnnouncements>(v, &[]),
    );
    per_course(
        context,
        client,
        "edunex.exams",
        Priority::Soon,
        3 * HOUR,
        fetch_exams,
        |c, v| c.set::<ds::EdunexExams>(v, &[]),
    );
}

const OUTLINE_INCLUDE: &str = "modules,modules.activities,lecturer,lecturer.user,assistant,class";

fn vendor_changed(what: &str) -> EngineError {
    EngineError::new(
        ErrorKind::VendorChanged,
        format!("{what} isn't what Edunex used to send"),
    )
}

/// The course's outline: its lecturer, credits and program (the first said), its modules (opened, and the
/// ones Edunex lists but the lecturer hasn't opened, by Edunex's own number), and its published grade.
pub fn fetch_outline(
    client: &EdunexClient,
    course: &Course,
    nim: Option<&str>,
) -> Result<CourseOutline, EngineError> {
    let mut outline = CourseOutline {
        lecturer: None,
        credits: None,
        program: Some(None),
        modules: Vec::new(),
        unopened: Some(Vec::new()),
        grade: None,
    };
    for id in ids_of(course) {
        let detail = client.get(
            &format!("/course/courses/{}", num(id)),
            &[("include", OUTLINE_INCLUDE.to_string())],
            &COURSE_DETAIL,
            Place::Normal,
        )?;
        let attributes = &detail["data"]["attributes"];
        if outline.lecturer.is_none() {
            outline.lecturer = trimmed(str_of(attributes, "lecturer"));
        }
        if outline.credits.is_none() {
            let credit = attributes.get("credit").filter(|c| !c.is_null());
            let credits = credit.map(js_number);
            outline.credits = credits.filter(|c| c.is_finite());
        }
        if matches!(outline.program, None | Some(None)) {
            outline.program = Some(trimmed(str_of(attributes, "major")));
        }
        let mut records = Vec::new();
        for item in list(&detail["included"]) {
            if str_of(item, "type") != Some("modules") {
                continue;
            }
            let parsed = MODULE_RECORD
                .parse(item)
                .map_err(|_| vendor_changed(&format!("/course/courses/{}: a module", num(id))))?;
            records.push(parsed);
        }
        // Edunex lists every module, the ones the lecturer hasn't opened greyed, and numbers them by place.
        records.sort_by(|a, b| {
            let (x, y) = (
                a["attributes"]["index"].as_f64().unwrap_or(0.0),
                b["attributes"]["index"].as_f64().unwrap_or(0.0),
            );
            (x - y)
                .partial_cmp(&0.0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for (at, record) in records.iter().enumerate() {
            let m = &record["attributes"];
            let module_id = js_number(&record["id"]);
            let course_id = m["course_id"].as_f64().unwrap_or(f64::NAN);
            let title = crate::html::js_trim(str_of(m, "name").unwrap_or("")).to_string();
            let number = (at + 1) as f64;
            if truthy(&m["is_active"]) {
                outline.modules.push(CourseModule {
                    id: module_id,
                    course_id,
                    title,
                    posted_at: edunex_time(str_of(m, "created_at")),
                    number: Some(number),
                });
            } else {
                let restricted = m.get("is_date_restricted").map_or(0.0, js_number) == 1.0;
                outline
                    .unopened
                    .get_or_insert_with(Vec::new)
                    .push(UnopenedModule {
                        id: module_id,
                        course_id,
                        title,
                        number,
                        opens_at: if restricted {
                            edunex_time(str_of(m, "start_at"))
                        } else {
                            None
                        },
                    });
            }
        }
        // Before the lecturer publishes, Edunex's gradebook says 0 · E for everyone: never a grade.
        if outline.grade.is_none()
            && attributes.get("gradebook_publish") == Some(&Value::Bool(true))
        {
            outline.grade = fetch_grade(client, id, course.edunex.class_id, nim)?;
        }
    }
    Ok(outline)
}

fn fetch_grade(
    client: &EdunexClient,
    course_id: f64,
    class_id: f64,
    nim: Option<&str>,
) -> Result<Option<GradebookGrade>, EngineError> {
    let book = client.get(
        "/gradebook",
        &[("course_id", num(course_id)), ("class_id", num(class_id))],
        &GRADEBOOK,
        Place::Normal,
    )?;
    let students = list(&book["students"]);
    let me = students
        .iter()
        .find(|s| nim.is_some() && str_of(s, "code") == nim)
        .or_else(|| (students.len() == 1).then(|| &students[0]));
    let Some(me) = me else { return Ok(None) };
    let (Some(total), Some(index)) = (me["total"].as_f64(), str_of(me, "index")) else {
        return Ok(None);
    };
    if index.is_empty() {
        return Ok(None);
    }
    let letter = crate::html::js_trim(index);
    if total == 0.0 && letter.to_uppercase() == "E" {
        return Ok(None);
    }
    Ok(Some(GradebookGrade {
        total,
        letter: letter.to_string(),
    }))
}

struct Owner {
    kind: &'static str,
    id: f64,
    course_id: f64,
}

/// A course's own contents and each module's, a few modules at a time as Edunex's website loads them.
pub fn fetch_materials(
    client: &EdunexClient,
    course: &Course,
    modules: &[CourseModule],
) -> Result<Vec<Material>, EngineError> {
    let mut owners: Vec<Owner> = ids_of(course)
        .into_iter()
        .map(|id| Owner {
            kind: "App\\Models\\Courses",
            id,
            course_id: id,
        })
        .collect();
    owners.extend(modules.iter().map(|m| Owner {
        kind: "App\\Models\\Modules",
        id: m.id,
        course_id: m.course_id,
    }));
    let read = |owner: &Owner| {
        client.get(
            "/course/contents/",
            &[
                ("filter[contentable_id][is]", num(owner.id)),
                ("filter[contentable_type][is]", owner.kind.to_string()),
                ("sort", "index".to_string()),
                ("page[limit]", "0".to_string()),
            ],
            &CONTENTS,
            Place::Normal,
        )
    };
    let mut docs: Vec<Value> = Vec::with_capacity(owners.len());
    for group in owners.chunks(4) {
        // Four at once, as the website does; Edunex's line lets two through at a time.
        let results: Vec<Result<Value, EngineError>> = std::thread::scope(|scope| {
            let handles: Vec<_> = group
                .iter()
                .map(|owner| scope.spawn(|| read(owner)))
                .collect();
            handles
                .into_iter()
                .map(|h| {
                    h.join()
                        .unwrap_or_else(|_| Err(vendor_changed("/course/contents/")))
                })
                .collect()
        });
        for result in results {
            docs.push(result?);
        }
    }
    let mut out = Vec::new();
    for (owner, doc) in owners.iter().zip(&docs) {
        for item in list(&doc["data"]) {
            let a = &item["attributes"];
            let size = a.get("size").filter(|s| !s.is_null());
            let size_bytes = size.map(js_number).filter(|s| s.is_finite() && *s > 0.0);
            out.push(Material {
                id: js_number(&item["id"]),
                course_id: owner.course_id,
                module_id: (owner.kind == "App\\Models\\Modules").then_some(owner.id),
                title: crate::html::js_trim(str_of(a, "name").unwrap_or("")).to_string(),
                r#type: str_of(a, "type").unwrap_or("").to_string(),
                content: str_of(a, "content").map(str::to_string),
                size_bytes,
                posted_at: edunex_time(str_of(a, "created_at")),
                updated_at: edunex_time(str_of(a, "updated_at")),
                created_by: Some(person(a.get("created_by"))),
                updated_by: Some(person(a.get("updated_by"))),
            });
        }
    }
    Ok(out)
}

/// A name as Edunex writes it on an item; a bare number is an account id, never shown.
fn person(value: Option<&Value>) -> Option<String> {
    trimmed(value.and_then(Value::as_str))
}

/// Every Presence session of the class, page by page (Edunex's "next" link never ends on its own).
pub fn fetch_presence(
    client: &EdunexClient,
    course: &Course,
) -> Result<Vec<PresenceSession>, EngineError> {
    let mut out = Vec::new();
    for course_id in ids_of(course) {
        let mut offset = 0usize;
        loop {
            let page = client.get(
                "/course/presences",
                &[
                    ("filter[course_id][is]", num(course_id)),
                    ("filter[class_id][is]", num(course.edunex.class_id)),
                    ("sort", "start_at".to_string()),
                    ("page[limit]", PRESENCE_PAGE.to_string()),
                    ("page[offset]", offset.to_string()),
                ],
                &PRESENCES,
                Place::Normal,
            )?;
            let data = list(&page["data"]);
            for item in data {
                out.push(presence_session(item)?);
            }
            offset += data.len();
            let total = page["meta"]["total"].as_f64().unwrap_or(0.0);
            if data.is_empty() || offset as f64 >= total {
                break;
            }
        }
    }
    out.sort_by(|a, b| {
        (a.start - b.start)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

fn presence_session(item: &Value) -> Result<PresenceSession, EngineError> {
    let a = &item["attributes"];
    let start = required(str_of(a, "start_at").unwrap_or(""))?;
    let end = required(str_of(a, "end_at").unwrap_or(""))?;
    let attendance = &a["attandance"];
    let recorded = attendance
        .get("status")
        .and_then(Value::as_f64)
        .map(|status| PresenceSessionRecorded {
            present: status == 1.0,
            at: edunex_time(str_of(attendance, "presence_at")),
        });
    let id_text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => js_string(other.as_f64().unwrap_or(f64::NAN)),
    };
    Ok(PresenceSession {
        id: js_number(&item["id"]),
        course_id: a["course_id"].as_f64().unwrap_or(f64::NAN),
        class_id: a["class_id"].as_f64().unwrap_or(f64::NAN),
        start,
        end,
        opens_at: edunex_time(str_of(a, "presence_start")).unwrap_or(start),
        closes_at: edunex_time(str_of(a, "presence_end")).unwrap_or(end),
        topic: trimmed(str_of(a, "topic")),
        note: trimmed(str_of(a, "note")),
        counts_by: list(&a["presentable"])
            .iter()
            .map(|p| PresenceSessionCountsByItem {
                kind: str_of(p, "presentable").unwrap_or("").to_string(),
                id: id_text(&p["presentable_id"]),
            })
            .collect(),
        // The lecturer's form joins one link per chosen topic with ";": the first is the page to open.
        url: str_of(a, "url").and_then(|url| {
            url.split(';')
                .map(crate::html::js_trim)
                .find(|link| !link.is_empty())
                .map(str::to_string)
        }),
        recorded,
    })
}

pub fn fetch_announcements(
    client: &EdunexClient,
    course: &Course,
) -> Result<Vec<Announcement>, EngineError> {
    let mut out = Vec::new();
    for course_id in ids_of(course) {
        let items = client.get(
            &format!("/course/announcements/course/{}", num(course_id)),
            &[],
            &ANNOUNCEMENTS,
            Place::Normal,
        )?;
        for item in list(&items) {
            out.push(Announcement {
                id: item["id"].as_f64().unwrap_or(f64::NAN),
                course_id,
                text: crate::html::js_trim(str_of(item, "announcement").unwrap_or("")).to_string(),
                author: item.get("creator").and_then(|c| trimmed(str_of(c, "name"))),
                posted_at: edunex_time(str_of(item, "created_at")),
            });
        }
    }
    out.sort_by(|a, b| {
        (b.posted_at.unwrap_or(0.0) - a.posted_at.unwrap_or(0.0))
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(out)
}

pub fn fetch_exams(client: &EdunexClient, course: &Course) -> Result<Vec<EdunexExam>, EngineError> {
    let mut out = Vec::new();
    for course_id in ids_of(course) {
        let doc = client.get(
            "/exam/exams",
            &[
                ("filter[course_id][is]", num(course_id)),
                ("page[limit]", "0".to_string()),
            ],
            &EXAMS,
            Place::Normal,
        )?;
        for item in list(&doc["data"]) {
            let a = &item["attributes"];
            let text = |key: &str| trimmed(str_of(a, key));
            out.push(EdunexExam {
                id: match &item["id"] {
                    Value::String(s) => s.clone(),
                    other => js_string(other.as_f64().unwrap_or(f64::NAN)),
                },
                course_id,
                title: text("name").or_else(|| text("title")),
                start: edunex_time(text("start_at").as_deref()),
                end: edunex_time(text("end_at").as_deref()),
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- time

static ZONED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(Z|[+-][0-9]{2}:?[0-9]{2})$").unwrap());
static WALL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{4})-([0-9]{2})-([0-9]{2})[ T]([0-9]{2}):([0-9]{2})(?::([0-9]{2}))?")
        .unwrap()
});

/// Edunex's course-record times in ms: with an offset or Z taken as written; without one, WIB.
pub fn edunex_time(value: Option<&str>) -> Option<f64> {
    let text = crate::html::js_trim(value.filter(|v| !v.is_empty())?);
    if ZONED.is_match(text) {
        return parse_zoned(text).map(|ms| ms as f64);
    }
    let m = WALL.captures(text)?;
    let n = |i: usize| {
        m.get(i)
            .map_or(0, |g| g.as_str().parse::<i64>().unwrap_or(0))
    };
    Some((date_utc(n(1), n(2), n(3), n(4), n(5), n(6)) - WIB_OFFSET) as f64)
}

fn required(value: &str) -> Result<f64, EngineError> {
    edunex_time(Some(value)).ok_or_else(|| {
        let units: Vec<u16> = value.encode_utf16().take(30).collect();
        vendor_changed(&format!(
            "/course/presences: a time \"{}\"",
            String::from_utf16_lossy(&units)
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn course_times_with_a_zone_as_written_and_without_as_wib() {
        assert_eq!(
            edunex_time(Some("2026-08-27 08:00:00")),
            Some(1_787_792_400_000.0)
        );
        assert_eq!(
            edunex_time(Some("2026-08-27T01:00:00.000Z")),
            Some(1_787_792_400_000.0)
        );
        assert_eq!(
            edunex_time(Some("2026-08-27 08:00")),
            Some(1_787_792_400_000.0)
        );
        assert_eq!(edunex_time(Some("")), None);
        assert_eq!(edunex_time(None), None);
        assert_eq!(edunex_time(Some("soon")), None);
        assert_eq!(
            edunex_time(Some("2026-02-31 08:00:00x")),
            Some(date_utc(2026, 3, 3, 1, 0, 0) as f64)
        );
    }
}
