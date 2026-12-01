//! Edunex's core feeds (`edunex/feeds.ts`, #71): who is signed in (also the liveness check) and this term's
//! courses.

use super::client::EdunexClient;
use super::schema::Schema;
use super::schema::build::*;
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::sources::source::{Datasets, Feed, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::models::datasets as ds;
use edunex_core::models::{Account, Course, CourseEdunex, LocalOwner, SourceAsks};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use std::sync::{Arc, LazyLock, Mutex, Weak};

pub const MINUTE: i64 = 60_000;

/// GET /login/me: also the liveness check. Edunex keeps the student number in `code`.
pub static LOGIN_ME: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![
        ("id", Schema::Number),
        ("name", Schema::String),
        ("code", Schema::String),
    ])
});

/// GET /course/presences/list: the Student's course and class pairs for the current period.
pub static COURSE_PAIRS: LazyLock<Schema> = LazyLock::new(|| {
    arr(obj(vec![
        ("course_id", Schema::Number),
        ("course_code", Schema::String),
        ("courses_name", Schema::String),
        ("class_id", Schema::Number),
        ("class_name", Schema::String),
        ("semester", Schema::String),
        ("year", Schema::String),
    ]))
});

#[derive(Debug, Clone, PartialEq, Deserialize, serde::Serialize)]
pub struct Me {
    pub id: f64,
    pub name: String,
    pub code: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Pair {
    course_id: f64,
    course_code: String,
    courses_name: String,
    class_id: f64,
    class_name: String,
    semester: String,
    year: String,
}

/// The signed-in user's Edunex id, from the account feed's /login/me: the notification feed's address.
#[derive(Debug, Default)]
pub struct EdunexUser {
    pub id: Mutex<Option<f64>>,
}

fn shaped<T: serde::de::DeserializeOwned>(path: &str, value: Value) -> Result<T, EngineError> {
    serde_json::from_value(value)
        .map_err(|error| EngineError::new(ErrorKind::VendorChanged, format!("{path}: {error}")))
}

/// GET /login/me: who is signed in. A lecturer's account is asked to sign in with a Student's.
pub fn fetch_me(client: &EdunexClient) -> Result<Me, EngineError> {
    match client.get_answer("/login/me", &[], &LOGIN_ME, Place::Normal) {
        Ok(value) => shaped("/login/me", value),
        Err(failure) => Err(not_a_student(failure.error, failure.body.as_deref())),
    }
}

fn not_a_student(error: EngineError, body: Option<&str>) -> EngineError {
    let Some(body) = body else { return error };
    if !error.message.starts_with("/login/me: code ") {
        return error;
    }
    let Ok(me) = serde_json::from_str::<Value>(body) else {
        return error;
    };
    let level = me.get("level");
    let has_code = me.as_object().is_some_and(|me| me.contains_key("code"));
    if level != Some(&Value::from("LECTURER")) || has_code {
        return error;
    }
    EngineError::action_needed(
        SourceAsks::Student,
        "Edunex signed in a lecturer account, not a student's",
    )
}

static PARENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)[\s\x{feff}]*\[Parent Class\][\s\x{feff}]*$").unwrap());
static CLASS_NO: LazyLock<Regex> = LazyLock::new(|| Regex::new("-([0-9]+)$").unwrap());

/// `localeCompare` on course codes (ICU's root order): punctuation, then digits, then letters, case aside;
/// at the first letter that differs only in case, lower case first.
pub fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |c: char| -> (u8, char) {
        let class = if c.is_alphabetic() {
            2
        } else if c.is_numeric() {
            1
        } else {
            0
        };
        (class, c.to_lowercase().next().unwrap_or(c))
    };
    let primary = a.chars().map(key).cmp(b.chars().map(key));
    if primary != std::cmp::Ordering::Equal {
        return primary;
    }
    for (x, y) in a.chars().zip(b.chars()) {
        if x != y {
            return if x.is_lowercase() {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Greater
            };
        }
    }
    a.len().cmp(&b.len())
}

/// The term's courses. Edunex lists a class's parent course ("… [Parent Class]") as a separate pair; both
/// are kept on one course, the child first.
pub fn fetch_courses(client: &EdunexClient) -> Result<Vec<Course>, EngineError> {
    let pairs: Vec<Pair> = shaped(
        "/course/presences/list",
        client.get("/course/presences/list", &[], &COURSE_PAIRS, Place::Normal)?,
    )?;
    Ok(courses_of(pairs))
}

fn courses_of(mut pairs: Vec<Pair>) -> Vec<Course> {
    pairs.sort_by_key(|pair| PARENT.is_match(&pair.courses_name));
    let mut courses: Vec<(String, Course)> = Vec::new();
    for pair in pairs {
        let key = format!(
            "{}|{}",
            pair.course_code,
            edunex_core::json::number_to_string(pair.class_id)
        );
        if let Some((_, existing)) = courses.iter_mut().find(|(k, _)| *k == key) {
            existing.edunex.related_course_ids.push(pair.course_id);
            continue;
        }
        courses.push((
            key,
            Course {
                code: pair.course_code,
                name: PARENT.replace(&pair.courses_name, "").into_owned(),
                class_no: CLASS_NO
                    .captures(&pair.class_name)
                    .map(|caps| caps[1].to_string()),
                term: format!("{}-{}", pair.year, pair.semester),
                edunex: CourseEdunex {
                    course_id: pair.course_id,
                    class_id: pair.class_id,
                    related_course_ids: Vec::new(),
                },
            },
        ));
    }
    let mut courses: Vec<Course> = courses.into_iter().map(|(_, course)| course).collect();
    courses.sort_by(|a, b| locale_cmp(&a.code, &b.code));
    courses
}

/// One run of "edunex.account".
pub fn run_account(
    context: &dyn SourceContext,
    client: &EdunexClient,
    user: &EdunexUser,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    let me = fetch_me(client)?;
    let account = Account {
        name: crate::html::js_trim(&me.name).to_string(),
        nim: me.code,
    };
    if !current() {
        return Ok(());
    }
    *user.id.lock().expect("user") = Some(me.id);
    let previous = context.get::<ds::EdunexAccount>();
    let other = previous.as_ref().is_some_and(|p| p.nim != account.nim);
    // A different Student signed in on this computer: nothing of the last one may show.
    if other {
        context.remove("edunex.")?;
    }
    // Nor their snoozes, what they marked handled, or their highlights: Task ids and files are the whole class's.
    let owner = context.get::<ds::LocalOwner>();
    if other || owner.as_ref().is_some_and(|o| o.nim != account.nim) {
        context.remove("local.snoozes")?;
        context.remove("local.done")?;
        context.remove("local.highlights")?;
    }
    if owner.as_ref().map(|o| &o.nim) != Some(&account.nim) {
        context.set::<ds::LocalOwner>(
            &LocalOwner {
                nim: account.nim.clone(),
            },
            &[],
        )?;
    }
    context.set::<ds::EdunexAccount>(&account, &[])?;
    Ok(())
}

pub fn register_core_feeds(
    context: &Arc<dyn SourceContext>,
    client: &EdunexClient,
    user: &Arc<EdunexUser>,
) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let account_client = client.clone();
    let account_user = user.clone();
    let mut account = Feed::new(
        "edunex.account",
        10 * MINUTE,
        MINUTE,
        move |current, read| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let client = account_client.noted(read);
            run_account(&*context, &client, &account_user, current)
        },
    );
    // Whose session this is, and whether it still holds: before anything else is read.
    account.priority = Priority::Now;
    context.feed(account);

    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let courses_client = client.clone();
    let mut courses = Feed::new("edunex.courses", 30 * MINUTE, 3 * MINUTE, move |_, read| {
        let Some(context) = weak.upgrade() else {
            return Ok(());
        };
        let context = context.for_read(read.clone());
        let client = courses_client.noted(read);
        context.set::<ds::EdunexCourses>(&fetch_courses(&client)?, &[])?;
        Ok(())
    });
    // What the Tasks and Presence are read for (one call).
    courses.priority = Priority::Now;
    context.feed(courses);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn course_codes_in_locale_order() {
        assert_eq!(locale_cmp("DK4073", "II4091"), Ordering::Less);
        assert_eq!(locale_cmp("PL3002", "PL3032"), Ordering::Less);
        assert_eq!(locale_cmp("a1", "A1"), Ordering::Less);
        assert_eq!(locale_cmp("KU5014", "KU5014"), Ordering::Equal);
    }

    #[test]
    fn a_parent_class_joins_its_child() {
        let pair = |id: f64, name: &str| Pair {
            course_id: id,
            course_code: "II4091".into(),
            courses_name: name.into(),
            class_id: 87103.0,
            class_name: "II4091-01".into(),
            semester: "1".into(),
            year: "2026".into(),
        };
        let courses = courses_of(vec![
            pair(97602.0, "Final Project Proposal [Parent Class]"),
            pair(95326.0, "Final Project Proposal"),
        ]);
        assert_eq!(courses.len(), 1);
        assert_eq!(courses[0].name, "Final Project Proposal");
        assert_eq!(courses[0].class_no.as_deref(), Some("01"));
        assert_eq!(courses[0].edunex.course_id, 95326.0);
        assert_eq!(courses[0].edunex.related_course_ids, vec![97602.0]);
    }
}
