//! Schedule and exam alerts (`alerts/schedule.ts`, #77), from SIX's timetable and Edunex: a class moved, an
//! extra meeting, overlapping classes (once per pair per week, Monday morning), a meeting announced only in
//! Edunex text, an exam scheduled and its reminders (a week before, the evening before, that morning), and a
//! class in 15 minutes once the Student turns that on. Days read as the app writes them ("Kam, 15 Okt").

use super::data::parse;
use super::shared::exams::{ExamKind, merge_exams};
use super::shared::meetings::{OutsideMeeting, meetings_outside_six};
use super::shared::schedule::{
    EXAM_TODAY_ALERT, EXAM_TOMORROW_ALERT, EXAM_WEEK_ALERT, OVERLAP_ALERT, hand_in_copies,
    hand_in_meetings, overlaps, pair_key, session_changes, slot_marks, task_windows,
};
use super::shared::time::{
    DAY, HOUR, LocalZone, MINUTE, clock_time, date_vars, day_start, same_local_day, week_start,
    wib_day,
};
use super::{AlertDraft, Change, Context, PlannedAlert, V, bare, text};
use edunex_core::attendance::is_exam_activity;
use edunex_core::json::number_to_string;
use edunex_core::models::{AlertKind, AlertText, ClassSession, Route, SourceId};
use edunex_core::{Lang, translate};
use std::collections::{HashMap, HashSet};

const MORNING: f64 = 7.0 * HOUR;
const CLASS_LEAD: f64 = 15.0 * MINUTE;
/// A day with a class the app couldn't read is said at 06:00 WIB, before the first classes.
const EARLY: f64 = 6.0 * HOUR;

/// "Kam, 15 Okt, 10:00–11:30 · 9009" in each language; just the time and room on `same_day_as`'s day.
fn when(
    zone: &LocalZone,
    start: f64,
    end: f64,
    room: Option<&str>,
    same_day_as: Option<f64>,
) -> (String, String) {
    let room = room
        .filter(|r| !r.is_empty())
        .map_or(String::new(), |r| format!(" · {r}"));
    let time = format!(
        "{}–{}{room}",
        clock_time(zone, start),
        clock_time(zone, end)
    );
    if same_day_as.is_some_and(|other| same_local_day(zone, start, other)) {
        return (time.clone(), time);
    }
    let (date_id, date_en) = date_vars(zone, start);
    (format!("{date_id}, {time}"), format!("{date_en}, {time}"))
}

fn when_of(zone: &LocalZone, s: &ClassSession, same_day_as: Option<f64>) -> (String, String) {
    when(zone, s.start, s.end, s.room.as_deref(), same_day_as)
}

fn moved_draft(
    zone: &LocalZone,
    session: &ClassSession,
    old: (String, String),
    old_start: f64,
) -> AlertDraft {
    let next = when_of(zone, session, Some(old_start));
    AlertDraft {
        id: format!(
            "schedule.moved:{}:{}:{}:{}",
            session.id,
            number_to_string(session.start),
            number_to_string(session.end),
            session.room.as_deref().unwrap_or("")
        ),
        kind: AlertKind::ScheduleChanged,
        source: SourceId::Six,
        title: text(
            "alert.moved",
            vec![("course", (&session.course_code).into())],
        ),
        body: Some(text(
            "alert.moved.body",
            vec![
                ("oldId", old.0.into()),
                ("oldEn", old.1.into()),
                ("newId", next.0.into()),
                ("newEn", next.1.into()),
            ],
        )),
        target: Route::Schedule {},
        check_in: None,
        urgent: None,
    }
}

pub fn schedule_moves(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "six.schedule" {
        return Vec::new();
    }
    let (Some(previous), Some(next)) = (
        change.previous.and_then(parse::<Vec<ClassSession>>),
        parse::<Vec<ClassSession>>(change.next),
    ) else {
        return Vec::new();
    };
    let zone = ctx.zone;
    let now = ctx.now;
    let mut drafts = Vec::new();
    // SIX's roomless copy of a Task window moving isn't a class moving.
    let tasks = ctx.data.tasks().map_or(&[][..], Vec::as_slice);
    let hand_in = hand_in_copies(&task_windows(ctx.data.presence(), &previous, tasks));
    for change in session_changes(&previous, &next) {
        if hand_in.contains(&change.before.id)
            && change.after.room.as_deref().is_none_or(str::is_empty)
        {
            continue;
        }
        if change.after.end > now {
            drafts.push(moved_draft(
                zone,
                change.after,
                when_of(zone, change.before, None),
                change.before.start,
            ));
        }
    }
    // A meeting SIX lists for the first time, off the course's usual slot: standing in, or extra.
    let known: HashSet<&str> = previous.iter().map(|s| s.id.as_str()).collect();
    let marks = slot_marks(&next);
    for session in &next {
        if known.contains(session.id.as_str()) || session.start <= now {
            continue;
        }
        if let Some(usual) = marks.moved.get(&session.id).map(|moved| &moved.usual) {
            let day = day_start(&week_start(&wib_day(session.start))) + usual.weekday as f64 * DAY;
            let usual_start = day + usual.start * MINUTE;
            let old = when(
                zone,
                usual_start,
                day + usual.end * MINUTE,
                usual.room.as_deref(),
                None,
            );
            drafts.push(moved_draft(zone, session, old, usual_start));
        } else if marks.extra.contains(&session.id) {
            let at = when_of(zone, session, None);
            drafts.push(AlertDraft {
                id: format!(
                    "schedule.extra:{}:{}:{}:{}",
                    session.id,
                    number_to_string(session.start),
                    number_to_string(session.end),
                    session.room.as_deref().unwrap_or("")
                ),
                kind: AlertKind::ScheduleChanged,
                source: SourceId::Six,
                title: text(
                    "alert.extra",
                    vec![("course", (&session.course_code).into())],
                ),
                body: Some(text(
                    "alert.extra.body",
                    vec![("whenId", at.0.into()), ("whenEn", at.1.into())],
                )),
                target: Route::Schedule {},
                check_in: None,
                urgent: None,
            });
        }
    }
    drafts
}

pub fn schedule_overlaps(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let schedule = ctx.data.schedule().map_or(&[][..], Vec::as_slice);
    let tasks = ctx.data.tasks().map_or(&[][..], Vec::as_slice);
    let hand_in = hand_in_copies(&task_windows(ctx.data.presence(), schedule, tasks));
    let classes: Vec<&ClassSession> = schedule
        .iter()
        .filter(|s| !hand_in.contains(&s.id))
        .collect();
    struct Week {
        key: String,
        codes: Vec<String>,
        from: f64,
        to: f64,
        until: f64,
    }
    let mut weeks: Vec<Week> = Vec::new();
    for overlap in overlaps(&classes) {
        let to = overlap.a.end.min(overlap.b.end);
        if to <= ctx.now {
            continue;
        }
        let pair = pair_key(&overlap);
        let key = format!("{pair}:{}", week_start(&wib_day(overlap.from)));
        match weeks.iter_mut().find(|w| w.key == key) {
            Some(week) => week.until = week.until.max(to),
            None => weeks.push(Week {
                codes: pair.split('+').map(str::to_string).collect(),
                key,
                from: overlap.from,
                to: overlap.to,
                until: to,
            }),
        }
    }
    weeks
        .into_iter()
        .map(|w| {
            let (a, b) = (
                w.codes[0].clone(),
                w.codes.get(1).cloned().unwrap_or_default(),
            );
            let monday = w.key.split(':').nth(1).unwrap_or("");
            let (date_id, date_en) = date_vars(ctx.zone, w.from);
            PlannedAlert {
                draft: AlertDraft {
                    id: format!("{OVERLAP_ALERT}{}", w.key),
                    kind: AlertKind::ScheduleChanged,
                    source: SourceId::Six,
                    title: text(
                        "alert.overlap",
                        vec![
                            ("a", (&a).into()),
                            ("b", (&b).into()),
                            ("course", format!("{a} · {b}").into()),
                        ],
                    ),
                    body: Some(text(
                        "alert.overlap.body",
                        vec![
                            ("dateId", date_id.into()),
                            ("dateEn", date_en.into()),
                            ("from", clock_time(ctx.zone, w.from).into()),
                            ("to", clock_time(ctx.zone, w.to).into()),
                        ],
                    )),
                    target: Route::Schedule {},
                    check_in: None,
                    urgent: None,
                },
                // Monday 06:00 WIB of that week.
                at: day_start(monday) + 6.0 * HOUR,
                until: w.until,
            }
        })
        .collect()
}

/// Meetings a lecturer announced only in Edunex text, on a day SIX doesn't list them.
fn outside_six(ctx: &Context<'_>) -> Vec<OutsideMeeting> {
    let materials = ctx.data.materials();
    let announcements = ctx.data.announcements();
    let mut codes: Vec<String> = Vec::new();
    for code in materials
        .into_iter()
        .flat_map(|m| m.keys())
        .chain(announcements.into_iter().flat_map(|a| a.keys()))
    {
        if !codes.contains(code) {
            codes.push(code.clone());
        }
    }
    meetings_outside_six(
        &codes,
        ctx.data.schedule().map(Vec::as_slice),
        ctx.data.schedule_months().map(Vec::as_slice),
        materials,
        announcements,
        ctx.data.presence(),
        ctx.data.schedule_unread().map_or(&[][..], Vec::as_slice),
    )
}

pub fn meetings_outside(_change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    // Not one on a day SIX shows a class the app couldn't read: it may be that one.
    outside_six(ctx)
        .into_iter()
        .filter(|m| m.start > ctx.now && !m.maybe_in_six)
        .map(|m| {
            let (date_id, date_en) = date_vars(ctx.zone, m.start);
            AlertDraft {
                // The id Beranda's "what changed" gives the same meeting.
                id: format!("meeting:{}:{}", m.code, number_to_string(m.start)),
                kind: AlertKind::Meeting,
                source: SourceId::Edunex,
                title: text("alert.meetingOutside", vec![("course", (&m.code).into())]),
                body: Some(text(
                    "alert.meetingOutside.body",
                    vec![
                        ("n", m.number.into()),
                        ("dateId", date_id.into()),
                        ("dateEn", date_en.into()),
                        (
                            "time",
                            format!(
                                "{}–{}",
                                clock_time(ctx.zone, m.start),
                                clock_time(ctx.zone, m.end)
                            )
                            .into(),
                        ),
                    ],
                )),
                target: Route::Schedule {},
                check_in: None,
                urgent: None,
            }
        })
        .collect()
}

/// A dated exam sitting, SIX's or Edunex's, with the exam it belongs to.
struct DatedExam {
    key: String,
    code: String,
    kind: ExamKind,
    start: f64,
    end: f64,
    room: Option<String>,
    exam_id: String,
    source: SourceId,
}

fn dated_exams(ctx: &Context<'_>) -> Vec<DatedExam> {
    let mut out = Vec::new();
    for exam in merge_exams(ctx.data.schedule().map(Vec::as_slice), ctx.data.exams()) {
        for s in &exam.six {
            out.push(DatedExam {
                key: format!("six:{}", s.id),
                code: exam.course_code.clone(),
                kind: exam.kind,
                start: s.start,
                end: s.end,
                room: s.room.clone(),
                exam_id: exam.id.clone(),
                source: SourceId::Six,
            });
        }
        for e in &exam.edunex {
            let Some(start) = e.start else { continue };
            out.push(DatedExam {
                key: format!("edunex:{}", e.id),
                code: exam.course_code.clone(),
                kind: exam.kind,
                start,
                end: e.end.unwrap_or(start),
                room: None,
                exam_id: exam.id.clone(),
                source: SourceId::Edunex,
            });
        }
    }
    out
}

/// The exam's kind as each language names it ("Kuis", "Quiz").
fn kind_vars(kind: ExamKind) -> Vec<(&'static str, V)> {
    let key = format!("exam.kind.{}", kind.word());
    vec![
        ("kindId", translate(Lang::Id, &key, &[]).into()),
        ("kindEn", translate(Lang::En, &key, &[]).into()),
    ]
}

fn exam_body(zone: &LocalZone, exam: &DatedExam) -> AlertText {
    let (date_id, date_en) = date_vars(zone, exam.start);
    let mut vars = vec![
        ("dateId", date_id.into()),
        ("dateEn", date_en.into()),
        ("time", clock_time(zone, exam.start).into()),
    ];
    match exam.room.as_deref().filter(|r| !r.is_empty()) {
        Some(room) => {
            vars.push(("room", room.into()));
            text("alert.exam.whenRoom", vars)
        }
        None => text("alert.exam.when", vars),
    }
}

fn exam_title(key: &str, exam: &DatedExam) -> AlertText {
    let mut vars = kind_vars(exam.kind);
    vars.push(("course", (&exam.code).into()));
    text(key, vars)
}

fn exam_draft(ctx: &Context<'_>, exam: &DatedExam, id: String, title: &str) -> AlertDraft {
    AlertDraft {
        id,
        kind: AlertKind::Exam,
        source: exam.source,
        title: exam_title(title, exam),
        body: Some(exam_body(ctx.zone, exam)),
        target: Route::Exam {
            exam_id: exam.exam_id.clone(),
        },
        check_in: None,
        urgent: None,
    }
}

pub fn exam_scheduled(change: &Change<'_>, ctx: &Context<'_>) -> Vec<AlertDraft> {
    if change.name != "six.schedule" && change.name != "edunex.exams" {
        return Vec::new();
    }
    dated_exams(ctx)
        .iter()
        .filter(|e| e.start > ctx.now)
        .map(|e| {
            exam_draft(
                ctx,
                e,
                format!("exam.scheduled:{}", e.key),
                "alert.examScheduled",
            )
        })
        .collect()
}

pub fn exam_reminders(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    let mut planned = Vec::new();
    for (exam, after) in reminded_sittings(dated_exams(ctx), ctx.now) {
        let day = day_start(&wib_day(exam.start));
        let at_start = number_to_string(exam.start);
        let mut reminders = vec![
            // The morning a week before, and only that day.
            PlannedAlert {
                draft: exam_draft(
                    ctx,
                    &exam,
                    format!("{EXAM_WEEK_ALERT}{}:{at_start}", exam.key),
                    "alert.examWeek",
                ),
                at: day - 7.0 * DAY + MORNING,
                until: day - 6.0 * DAY,
            },
            // 18:00 WIB the evening before, until midnight: then it's "today".
            PlannedAlert {
                draft: exam_draft(
                    ctx,
                    &exam,
                    format!("{EXAM_TOMORROW_ALERT}{}:{at_start}", exam.key),
                    "alert.examTomorrow",
                ),
                at: day - 6.0 * HOUR,
                until: day,
            },
        ];
        // That morning, and at least an hour ahead of an early exam. One before 01:00 has the evening before.
        let morning = (day + MORNING).min(exam.start - HOUR);
        if morning >= day {
            reminders.push(PlannedAlert {
                draft: exam_draft(
                    ctx,
                    &exam,
                    format!("{EXAM_TODAY_ALERT}{}:{at_start}", exam.key),
                    "alert.examToday",
                ),
                at: morning,
                until: exam.start,
            });
        }
        // The next sitting's, once the first is over.
        planned.extend(reminders.into_iter().filter(|r| r.at >= after));
    }
    planned
}

/// The sittings worth reminding of: an exam's SIX sittings are one exam, the first not over yet (with
/// when the one before it ended); Edunex's each stand alone.
fn reminded_sittings(exams: Vec<DatedExam>, now: f64) -> Vec<(DatedExam, f64)> {
    let mut out = Vec::new();
    let mut order: Vec<String> = Vec::new();
    let mut by_six: HashMap<String, Vec<DatedExam>> = HashMap::new();
    for exam in exams {
        if exam.source != SourceId::Six {
            out.push((exam, f64::NEG_INFINITY));
            continue;
        }
        if !by_six.contains_key(&exam.exam_id) {
            order.push(exam.exam_id.clone());
        }
        by_six.entry(exam.exam_id.clone()).or_default().push(exam);
    }
    for id in order {
        let mut list = by_six.remove(&id).unwrap_or_default();
        list.sort_by(|a, b| {
            a.start
                .partial_cmp(&b.start)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        if let Some(next) = list.iter().position(|e| e.end > now) {
            let after = if next > 0 {
                list[next - 1].end
            } else {
                f64::NEG_INFINITY
            };
            out.push((list.swap_remove(next), after));
        }
    }
    out
}

/// "10:00–11:30".
fn span(zone: &LocalZone, start: f64, end: f64) -> String {
    format!("{}–{}", clock_time(zone, start), clock_time(zone, end))
}

pub fn class_soon(ctx: &Context<'_>) -> Vec<PlannedAlert> {
    if !ctx.settings.class_soon_alerts {
        return Vec::new();
    }
    let zone = ctx.zone;
    let schedule = ctx.data.schedule().map_or(&[][..], Vec::as_slice);
    let tasks = ctx.data.tasks().map_or(&[][..], Vec::as_slice);
    let hand_in = hand_in_meetings(&task_windows(ctx.data.presence(), schedule, tasks));
    let mut planned: Vec<PlannedAlert> = schedule
        .iter()
        .filter(|s| !is_exam_activity(&s.activity) && !hand_in.contains(&s.id))
        .map(|s| {
            let room = s.room.as_deref().filter(|r| !r.is_empty());
            PlannedAlert {
                draft: AlertDraft {
                    // The room is part of it: a class moved to another room is told again.
                    id: format!(
                        "class.soon:{}:{}:{}",
                        s.id,
                        number_to_string(s.start),
                        s.room.as_deref().unwrap_or("")
                    ),
                    kind: AlertKind::ClassSoon,
                    source: SourceId::Six,
                    title: text("alert.classSoon", vec![("course", (&s.course_code).into())]),
                    body: Some(match room {
                        Some(room) => text(
                            "alert.classSoon.room",
                            vec![
                                ("time", span(zone, s.start, s.end).into()),
                                ("room", room.into()),
                            ],
                        ),
                        None => text(
                            "alert.classSoon.time",
                            vec![("time", span(zone, s.start, s.end).into())],
                        ),
                    }),
                    target: Route::Schedule {},
                    check_in: None,
                    urgent: None,
                },
                at: s.start - CLASS_LEAD,
                until: s.start,
            }
        })
        .collect();
    for m in outside_six(ctx) {
        planned.push(PlannedAlert {
            draft: AlertDraft {
                id: format!(
                    "class.soon:meeting:{}:{}",
                    m.code,
                    number_to_string(m.start)
                ),
                kind: AlertKind::ClassSoon,
                source: SourceId::Edunex,
                title: text("alert.classSoon", vec![("course", (&m.code).into())]),
                body: Some(text(
                    if m.online {
                        "alert.classSoon.online"
                    } else {
                        "alert.classSoon.time"
                    },
                    vec![("time", span(zone, m.start, m.end).into())],
                )),
                target: Route::Schedule {},
                check_in: None,
                urgent: None,
            },
            at: m.start - CLASS_LEAD,
            until: m.start,
        });
    }
    let mut days: Vec<&str> = Vec::new();
    for one in ctx.data.schedule_unread().map_or(&[][..], Vec::as_slice) {
        if !days.contains(&one.day.as_str()) {
            days.push(&one.day);
        }
    }
    for day in days {
        planned.push(PlannedAlert {
            draft: AlertDraft {
                id: format!("class.unread:{day}"),
                kind: AlertKind::ClassSoon,
                source: SourceId::Six,
                title: bare("alert.classUnread"),
                body: Some(bare("alert.classUnread.body")),
                target: Route::Schedule {},
                check_in: None,
                urgent: None,
            },
            at: day_start(day) + EARLY,
            until: day_start(day) + DAY,
        });
    }
    planned
}
