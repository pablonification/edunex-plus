//! Edunex's notification feed (GET /notifications/{userId}, `edunex/notifications.ts`), read every two to
//! three minutes as the new-item signal: ASSIGNMENT (a new Task) and CONTENT (a new material). The app only
//! reads it: it never marks anything read and never sends Edunex "online", "viewed" or presence signals.

use super::client::EdunexClient;
use super::feeds::{EdunexUser, MINUTE, fetch_me};
use super::schema::Schema;
use super::schema::build::*;
use super::times::{date_utc, parse_zoned};
use crate::errors::{EngineError, ErrorKind};
use crate::http::pace::Place;
use crate::sources::source::{Datasets, Feed, SourceContext};
use crate::sync::scheduler::Priority;
use edunex_core::js::{number_of as js_number, number_to_string as js_string};
use edunex_core::models::datasets as ds;
use edunex_core::models::{EdunexNotification, EdunexNotificationType};
use regex::Regex;
use serde_json::Value;
use std::collections::HashSet;
use std::sync::{Arc, LazyLock, Weak};

/// GET /notifications/{userId}. `isRead` is never changed by the app.
pub static NOTIFICATION_FEED: LazyLock<Schema> = LazyLock::new(|| {
    obj(vec![(
        "data",
        obj(vec![(
            "notifications",
            arr(obj(vec![
                ("type", Schema::String),
                ("title", Schema::String),
                ("objectId", union(vec![Schema::String, Schema::Number])),
                ("date", Schema::String),
                ("message", nullish(Schema::String)),
            ])),
        )]),
    )])
});

static COURSE_IN_MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r" has been added new [A-Za-z0-9_]+ in ([^\n\r\x{2028}\x{2029}]+)$").unwrap()
});

/// `Date.parse` on a notification's date: ISO with a zone (Edunex's real UTC), a bare date (UTC), or a date
/// and time with no zone (the computer's, WIB). NaN otherwise.
pub fn date_parse(text: &str) -> Option<i64> {
    if let Some(ms) = parse_zoned(text) {
        return Some(ms);
    }
    let b = text.as_bytes();
    let digits = |s: &[u8]| s.iter().all(u8::is_ascii_digit);
    if b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && digits(&b[..4])
        && digits(&b[5..7])
        && digits(&b[8..])
    {
        let (y, m, d) = (
            text[..4].parse().ok()?,
            text[5..7].parse().ok()?,
            text[8..].parse().ok()?,
        );
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        return Some(date_utc(y, m, d, 0, 0, 0));
    }
    // With no zone: as if written in WIB.
    parse_zoned(&format!("{text}+07:00"))
}

/// One of Edunex's notifications as the app's; types the app doesn't use are skipped, and a known type with
/// a broken field is a vendor change.
fn to_notification(item: &Value) -> Result<Option<EdunexNotification>, EngineError> {
    let kind = match item["type"].as_str() {
        Some("ASSIGNMENT") => EdunexNotificationType::Task,
        Some("CONTENT") => EdunexNotificationType::Material,
        _ => return Ok(None),
    };
    let raw_id = &item["objectId"];
    let object_id = js_number(raw_id);
    let date = item["date"].as_str().unwrap_or("");
    let at = date_parse(date);
    let whole = object_id.is_finite() && object_id.fract() == 0.0;
    let (true, Some(at)) = (whole, at) else {
        let shown = match raw_id {
            Value::String(s) => s.clone(),
            other => js_string(other.as_f64().unwrap_or(f64::NAN)),
        };
        return Err(EngineError::new(
            ErrorKind::VendorChanged,
            format!(
                "/notifications: {} item with objectId {shown}, date {date}",
                item["type"].as_str().unwrap_or("")
            ),
        ));
    };
    let message = item.get("message").and_then(Value::as_str).unwrap_or("");
    Ok(Some(EdunexNotification {
        key: format!(
            "{}:{}:{date}",
            item["type"].as_str().unwrap_or(""),
            js_string(object_id)
        ),
        r#type: kind,
        object_id,
        title: crate::html::js_trim(item["title"].as_str().unwrap_or("")).to_string(),
        course_name: COURSE_IN_MESSAGE
            .captures(message)
            .map(|caps| crate::html::js_trim(&caps[1]).to_string()),
        at: at as f64,
    }))
}

/// Reads the feed's answer into the app's notifications, newest first.
pub fn read_notifications(feed: &Value) -> Result<Vec<EdunexNotification>, EngineError> {
    let mut items = Vec::new();
    for item in feed["data"]["notifications"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(&[])
    {
        items.extend(to_notification(item)?);
    }
    items.sort_by(|a, b| {
        (b.at - a.at)
            .partial_cmp(&0.0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(items)
}

/// One run of "edunex.notifications".
pub fn run_notifications(
    context: &dyn SourceContext,
    client: &EdunexClient,
    user: &EdunexUser,
    current: &dyn Fn() -> bool,
) -> Result<(), EngineError> {
    // The feed is per user id, which only /login/me gives: the account feed's read of it, once per session.
    if user.id.lock().expect("user").is_none() {
        context.run_now_and_wait(Box::new(|feed| feed == "edunex.account"));
    }
    let known_id = *user.id.lock().expect("user");
    let user_id = match known_id {
        Some(id) => id,
        None => {
            let id = fetch_me(client)?.id;
            *user.id.lock().expect("user") = Some(id);
            id
        }
    };
    let feed = client.get(
        &format!("/notifications/{}", js_string(user_id)),
        &[],
        &NOTIFICATION_FEED,
        Place::Normal,
    )?;
    if !current() {
        return Ok(());
    }
    let items = read_notifications(&feed)?;
    let previous = context.get::<ds::EdunexNotifications>();
    context.set::<ds::EdunexNotifications>(&items, &[])?;
    let Some(previous) = previous else {
        return Ok(());
    };
    let known: HashSet<&str> = previous.iter().map(|item| item.key.as_str()).collect();
    let tasks: HashSet<u64> = context
        .get::<ds::EdunexTasks>()
        .unwrap_or_default()
        .iter()
        .map(|task| task.id.to_bits())
        .collect();
    // A new Task's notification carries its id: one the Tasks already read needs no read again.
    if items.iter().any(|item| {
        item.r#type == EdunexNotificationType::Task
            && !known.contains(item.key.as_str())
            && !tasks.contains(&item.object_id.to_bits())
    }) {
        context.run_now_and_wait(Box::new(|feed| feed.starts_with("edunex.tasks")));
    }
    if items.iter().any(|item| {
        item.r#type == EdunexNotificationType::Material && !known.contains(item.key.as_str())
    }) {
        context.run_now_and_wait(Box::new(|feed| feed == "edunex.materials"));
    }
    Ok(())
}

pub fn register_notification_feed(
    context: &Arc<dyn SourceContext>,
    client: &EdunexClient,
    user: &Arc<EdunexUser>,
) {
    let weak: Weak<dyn SourceContext> = Arc::downgrade(context);
    let client = client.clone();
    let user = user.clone();
    let mut feed = Feed::new(
        "edunex.notifications",
        150_000,
        MINUTE / 2,
        move |current, read| {
            let Some(context) = weak.upgrade() else {
                return Ok(());
            };
            let context = context.for_read(read.clone());
            let client = client.noted(read);
            run_notifications(&*context, &client, &user, current)
        },
    );
    feed.priority = Priority::Soon;
    context.feed(feed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_new_task_and_material_signals() {
        let items = read_notifications(&json!({ "data": { "notifications": [
            { "type": "CONTENT", "title": " K5 ", "objectId": "95059", "date": "2026-10-08T09:21:32.000Z",
              "message": "Lecturer has been added new content in Infrastructure Economics " },
            { "type": "ASSIGNMENT", "title": "Tugas", "objectId": 117003, "date": "2026-10-09T09:21:32.000Z" },
            { "type": "MESSAGE", "title": "x", "objectId": "x", "date": "?" },
        ] } }))
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].key, "ASSIGNMENT:117003:2026-10-09T09:21:32.000Z");
        assert_eq!(
            items[1].course_name.as_deref(),
            Some("Infrastructure Economics")
        );
        assert_eq!(items[1].title, "K5");
        assert_eq!(items[1].at, 1_791_451_292_000.0);
        let broken = read_notifications(&json!({ "data": { "notifications": [
            { "type": "CONTENT", "title": "x", "objectId": "9a", "date": "2026-10-08T09:21:32.000Z" },
        ] } }));
        assert_eq!(
            broken.unwrap_err().message,
            "/notifications: CONTENT item with objectId 9a, date 2026-10-08T09:21:32.000Z"
        );
    }
}
