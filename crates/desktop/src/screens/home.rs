//! Beranda (src/app/screens/home.tsx): what's on now, today and tomorrow, what needs the Student, what changed,
//! and each course's absences left.

use crate::ui::{course_color, model, statuses, tone};
use crate::vm::{self, Lang, Pip};
use crate::{AppWindow, ChangeData, CourseRowData, DayData, HomePage, NeedData, NowData, StepData};
use slint::ComponentHandle;

/// Puts Beranda's words and rows on its page.
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let page = window.global::<HomePage>();
    let b = data.beranda(lang);
    page.set_greeting(b.greeting.into());
    page.set_exam_week(b.exam_week.unwrap_or_default().into());
    page.set_exam_week_said(b.exam_week_said.unwrap_or_default().into());
    page.set_now_label(b.now_label.into());
    page.set_now(match &b.now {
        Some(card) => {
            let (light, dark) = course_color(card.color);
            NowData {
                shown: true,
                start: card.start.clone().into(),
                end: card.end.clone().into(),
                live: card.live,
                eyebrow: card.eyebrow.clone().into(),
                title: card.title.clone().into(),
                code: card.code.clone().into(),
                light,
                dark,
                room: card.room.clone().unwrap_or_default().into(),
                statuses: statuses(&card.statuses),
                steps: model(
                    card.steps
                        .iter()
                        .map(|s| StepData {
                            six: s.source == vm::Source::Six,
                            label: s.label.clone().into(),
                            status: s.status.clone().into(),
                            left: s.left.unwrap_or_default(),
                            has_bar: s.left.is_some(),
                            button: s.button.clone().into(),
                            button_said: s.button_label.clone().into(),
                            primary: s.primary,
                        })
                        .collect(),
                ),
            }
        }
        None => NowData::default(),
    });
    page.set_today_title(b.today_title.into());
    page.set_today(model(b.today.iter().map(day).collect()));
    page.set_tomorrow_title(b.tomorrow_title.into());
    page.set_tomorrow(model(b.tomorrow.iter().map(day).collect()));
    page.set_needs_title(b.needs_title.into());
    page.set_needs(model(
        b.needs
            .iter()
            .map(|n| NeedData {
                title: n.title.clone().into(),
                meta: n.meta.join(" · ").into(),
                when: n.when.clone().into(),
                snooze: n.snooze.clone().into(),
            })
            .collect(),
    ));
    page.set_changes_title(b.changes_title.into());
    page.set_changes_all(b.changes_all.into());
    page.set_changes(model(
        b.changes
            .iter()
            .map(|c| {
                let (light, dark) = course_color(c.color);
                ChangeData {
                    kind: c.kind.clone().into(),
                    code: c.code.clone().into(),
                    light,
                    dark,
                    when: c.when.clone().into(),
                }
            })
            .collect(),
    ));
    page.set_changes_empty(b.changes_empty.unwrap_or_default().into());
    page.set_courses_title(b.courses_title.into());
    page.set_budget_label(b.budget_label.into());
    page.set_courses(model(
        b.courses
            .iter()
            .map(|c| {
                let (light, dark) = course_color(c.color);
                CourseRowData {
                    code: c.code.clone().into(),
                    name: c.name.clone().into(),
                    light,
                    dark,
                    pips: model(
                        c.pips
                            .iter()
                            .map(|p| match p {
                                Pip::Used => 0,
                                Pip::Left => 1,
                                Pip::Over => 2,
                            })
                            .collect(),
                    ),
                    full: c.full,
                    word: c.word.clone().into(),
                    tone: tone(c.tone),
                    said: c.said.clone().into(),
                }
            })
            .collect(),
    ));
}

fn day(row: &vm::DayRow) -> DayData {
    let (light, dark) = course_color(row.color);
    let words: Vec<&str> = row.statuses.iter().map(|s| s.text.as_str()).collect();
    DayData {
        start: row.start.clone().into(),
        end: row.end.clone().into(),
        title: row.title.clone().into(),
        code: row.code.clone().into(),
        light,
        dark,
        room: row.room.clone().unwrap_or_default().into(),
        statuses: statuses(&row.statuses),
        note: row.note.clone().unwrap_or_default().into(),
        join: row.join.clone().unwrap_or_default().into(),
        said: vm::row_label(&[
            &format!("{}–{}", row.start, row.end),
            &row.title,
            &row.code,
            row.room.as_deref().unwrap_or(""),
            &words.join(", "),
            row.note.as_deref().unwrap_or(""),
        ])
        .into(),
    }
}
