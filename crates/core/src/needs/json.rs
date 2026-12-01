//! Beranda's answers as the TS core writes them (field names, null vs absent): what the parity tests compare
//! against `src/core/needs.ts`, and what a tool can print to see what Beranda reasons.

use super::*;
use crate::attendance_health::{MeetingsLeft, UpcomingMeeting};
use serde_json::{Value, json};

fn v<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

pub fn health(h: &AttendanceHealth) -> Value {
    json!({
        "code": h.code,
        "countedIn": h.counted_in.key(),
        "attended": h.attended,
        "held": h.held,
        "left": left(&h.left),
        "absencesLeft": h.absences_left,
        "best": h.best,
        "needsUncertain": h.needs_uncertain,
        "toRecover": h.to_recover,
        "state": state_key(h.state),
        "target": h.target,
        "edunexClosed": h.edunex_closed,
        "edunexRecorded": h.edunex_recorded,
    })
}

fn left(l: &MeetingsLeft) -> Value {
    json!({
        "count": l.count,
        "estimated": l.estimated,
        "next": l.next.as_ref().map(v),
        "upcoming": l.upcoming.iter().map(upcoming).collect::<Vec<_>>(),
    })
}

fn upcoming(u: &UpcomingMeeting) -> Value {
    json!({ "start": u.start, "session": u.session.as_ref().map(v), "estimated": u.estimated, "uncertain": u.uncertain })
}

pub fn slot_change(c: &SlotChange) -> Value {
    json!({ "usualStart": c.usual_start, "usualEnd": c.usual_end, "usualRoom": c.usual_room })
}

pub fn class_facts_fields(f: &ClassFacts) -> serde_json::Map<String, Value> {
    let Value::Object(map) = json!({
        "session": v(&f.session),
        "live": f.live,
        "countedIn": f.counted_in.key(),
        "health": f.health.as_ref().map(health),
        "absencesLeft": f.absences_left,
        "state": state_key(f.state),
        "moved": f.moved.as_ref().map(slot_change),
        "link": f.link,
        "overlap": f.overlap.as_ref().map(|o| json!({ "code": o.code, "from": o.from, "to": o.to })),
    }) else {
        unreachable!()
    };
    map
}

pub fn class_facts(f: &ClassFacts) -> Value {
    Value::Object(class_facts_fields(f))
}

pub fn meeting(m: &AnnouncedMeeting) -> Value {
    json!({ "number": m.number, "start": m.start, "end": m.end, "note": m.note, "online": m.online, "link": m.link })
}

pub fn exam(e: &Exam) -> Value {
    json!({
        "id": e.id,
        "courseCode": e.course_code,
        "kind": e.kind.name(),
        "six": v(&e.six),
        "edunex": v(&e.edunex),
        "tasks": v(&e.tasks),
        "inOutline": e.in_outline,
        "week": e.week.as_ref().map(v),
        "at": e.at,
        "disagree": e.disagree,
        "takeHomeApart": e.take_home_apart,
    })
}

fn source_key(s: SittingSource) -> &'static str {
    match s {
        SittingSource::Six => "six",
        SittingSource::Edunex => "edunex",
    }
}

pub fn action(a: &NeedAction) -> Value {
    match a {
        NeedAction::Go(route) => json!({ "kind": "go", "route": v(route) }),
        NeedAction::Open { url, via } => json!({
            "kind": "open",
            "url": url,
            "via": match via { Via::Edunex => "edunex", Via::Six => "six", Via::Link => "link" },
        }),
    }
}

pub fn need(n: &Need) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("id".into(), json!(n.id));
    out.insert("kind".into(), json!(n.facts.kind()));
    out.insert("course".into(), json!(n.course));
    out.insert("band".into(), json!(n.band.key()));
    out.insert("rank".into(), json!(n.rank));
    out.insert("at".into(), json!(n.at));
    out.insert(
        "sources".into(),
        json!(n.sources.iter().map(|s| s.key()).collect::<Vec<_>>()),
    );
    out.insert("action".into(), action(&n.action));
    let mut put = |k: &str, value: Value| {
        out.insert(k.into(), value);
    };
    match &n.facts {
        NeedFacts::Presence {
            session,
            open,
            activity,
            task,
            counted_in,
            class,
            class_moved,
        } => {
            put("session", v(session));
            put("open", json!(open));
            put("activity", json!(activity.key()));
            put("task", task.as_ref().map_or(Value::Null, v));
            put("countedIn", json!(counted_in.key()));
            put("class", class.as_ref().map_or(Value::Null, v));
            put(
                "classMoved",
                class_moved.as_ref().map_or(Value::Null, slot_change),
            );
        }
        NeedFacts::Class(facts) => {
            for (k, value) in class_facts_fields(facts) {
                put(&k, value);
            }
        }
        NeedFacts::Task {
            task,
            reason,
            draft,
            edit_at,
        } => {
            put("task", v(task));
            put("reason", json!(reason.key()));
            put("draft", json!(draft));
            if *reason == TaskReason::Edited {
                put("editAt", json!(edit_at));
            }
        }
        NeedFacts::Attendance { health: h } => put("health", health(h)),
        NeedFacts::Meeting {
            meeting: m,
            maybe_in_six,
        } => {
            put("meeting", meeting(m));
            if *maybe_in_six {
                put("maybeInSix", json!(true));
            }
        }
        NeedFacts::Exam {
            exam: e,
            sitting,
            disagree,
            take_home_due,
            window,
        } => {
            put("exam", exam(e));
            put(
                "sitting",
                json!({ "start": sitting.start, "end": sitting.end, "room": sitting.room, "source": source_key(sitting.source) }),
            );
            put("disagree", json!(disagree));
            put("takeHomeDue", json!(take_home_due));
            put("window", json!(window));
        }
        NeedFacts::Krs { closes_at, open } => {
            put("closesAt", json!(closes_at));
            put("open", json!(open));
            put("window", json!("drs"));
        }
        NeedFacts::Bill { bill, overdue } => {
            put("bill", v(bill));
            put("overdue", json!(overdue));
        }
    }
    Value::Object(out)
}

fn announced_soon(a: &AnnouncedSoon) -> Value {
    let mut out = json!({ "code": a.code, "meeting": meeting(&a.meeting) });
    if a.maybe_in_six {
        out["maybeInSix"] = json!(true);
    }
    out
}

pub fn today_plan(p: &TodayPlan) -> Value {
    json!({
        "classes": p.classes.iter().map(class_facts).collect::<Vec<_>>(),
        "unread": v(&p.unread),
        "next": p.next.as_ref().map(v),
        "announced": p.announced.iter().map(announced_soon).collect::<Vec<_>>(),
        "due": v(&p.due),
    })
}

pub fn now_card(c: &NowCard) -> Value {
    json!({
        "state": c.state.key(),
        "class": c.class.as_ref().map(class_facts),
        "meeting": c.meeting.as_ref().map(announced_soon),
        "presence": c.presence.as_ref().map(|p| json!({
            "code": p.code,
            "session": v(&p.session),
            "class": p.class.as_ref().map(v),
            "activity": p.activity.key(),
            "task": p.task.as_ref().map(v),
            "url": p.url,
            "edunexOnly": p.edunex_only,
            "noSix": p.no_six,
        })),
        "after": c.after.as_ref().map(|a| match a {
            After::Class(s) => v(s),
            After::Meeting { course_code, start } => json!({ "courseCode": course_code, "start": start, "room": null }),
        }),
        "unreadDay": c.unread_day,
    })
}

pub fn needs_range(r: &NeedsRange) -> Value {
    json!({ "days": r.days, "until": r.until, "next": r.next })
}

pub fn health_map(context: &HomeContext) -> Value {
    Value::Object(
        context
            .health
            .iter()
            .map(|(code, h)| (code.clone(), health(h)))
            .collect(),
    )
}
