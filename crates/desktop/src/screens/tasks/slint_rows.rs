//! The tasks screens' view models as the window's types (`ui/screens/tasks/data.slint`).

use super::rows::{Item, Mark, Note, Row, RowAction, Tone, When};
use super::{Body, EmptyIcon, Group, TasksView};
use crate::ui::{course_color, model};
use crate::{TaskChipData, TaskEmptyData, TaskGroupData, TaskNoteData, TaskRowData, TasksPage};
use edunex_core::models::TaskStatus;
use slint::SharedString;

pub fn tone(t: Tone) -> i32 {
    match t {
        Tone::Plain => 0,
        Tone::Muted => 1,
        Tone::Warning => 2,
        Tone::Danger => 3,
        Tone::Success => 4,
        Tone::Faint => 5,
    }
}

pub fn status(s: TaskStatus) -> i32 {
    match s {
        TaskStatus::NotStarted => 0,
        TaskStatus::Draft => 1,
        TaskStatus::Submitted => 2,
        TaskStatus::Overdue => 3,
        TaskStatus::Closed => 4,
        TaskStatus::InReview => 5,
        TaskStatus::Returned => 6,
    }
}

pub fn mark(m: Option<Mark>) -> i32 {
    match m {
        None => 0,
        Some(Mark::Check) => 1,
        Some(Mark::Pen) => 2,
        Some(Mark::Hand) => 3,
        Some(Mark::Zap) => 4,
        Some(Mark::Alert) => 5,
        Some(Mark::CheckCircle) => 6,
    }
}

pub fn note(n: &Note, why: &str) -> TaskNoteData {
    TaskNoteData {
        text: n.text.as_str().into(),
        mark: mark(n.mark),
        tone: tone(n.tone),
        strong: n.strong,
        why: why.into(),
    }
}

fn when_parts(when: &Option<When>) -> (SharedString, SharedString, i32, bool) {
    match when {
        Some(w) => (
            w.main.as_str().into(),
            w.sub.clone().unwrap_or_default().into(),
            tone(w.tone),
            w.sub_faint,
        ),
        None => (SharedString::new(), SharedString::new(), 0, true),
    }
}

pub fn row(r: &Row, first: bool, kind: i32) -> TaskRowData {
    let (light, dark) = course_color(r.color);
    let (when_main, when_sub, when_tone, sub_faint) = when_parts(&r.when);
    let (action, action_label, action_text, action_key) = match &r.action {
        None => (0, "", "", ""),
        Some(RowAction::Snooze { label, key }) => (1, label.as_str(), "", key.as_str()),
        Some(RowAction::MarkDone { label, .. }) => (2, label.as_str(), "", r.key.as_str()),
        Some(RowAction::Unmark { label, .. }) => (3, label.as_str(), "", r.key.as_str()),
        Some(RowAction::Why { label, .. }) => (4, label.as_str(), "", ""),
        Some(RowAction::Wake { label, text, key }) => {
            (5, label.as_str(), text.as_str(), key.as_str())
        }
    };
    let why = match &r.action {
        Some(RowAction::Why { why, .. }) => why.as_str(),
        _ => "",
    };
    TaskRowData {
        kind,
        key: r.key.as_str().into(),
        screen: r.go.as_ref().map(|g| g.screen).unwrap_or_default().into(),
        go: r
            .go
            .as_ref()
            .map(|g| g.key.as_str())
            .unwrap_or_default()
            .into(),
        tag: r.tag.clone().unwrap_or_default().into(),
        title: r.title.as_str().into(),
        code: r.code.clone().unwrap_or_default().into(),
        light,
        dark,
        facts: model(r.facts.iter().map(|f| f.as_str().into()).collect()),
        notes: model(
            r.notes
                .iter()
                .map(|n| note(n, if n.mark == Some(Mark::Hand) { why } else { "" }))
                .collect(),
        ),
        chip: r
            .chip
            .as_ref()
            .map(|c| c.1.as_str())
            .unwrap_or_default()
            .into(),
        chip_status: r.chip.as_ref().map_or(-1, |c| status(c.0)),
        when_main,
        when_sub,
        when_tone,
        sub_faint,
        action,
        action_label: action_label.into(),
        action_text: action_text.into(),
        action_key: action_key.into(),
        open: false,
        first,
        said: r.said.as_str().into(),
    }
}

/// A list's items as lines: an open period line is followed by its exams.
pub fn rows(items: &[Item]) -> Vec<TaskRowData> {
    let mut out = Vec::new();
    for item in items {
        let first = out.is_empty();
        match item {
            Item::Row(r) => out.push(row(r, first, if r.go.is_none() { 3 } else { 0 })),
            Item::Period(p) => {
                let (when_main, when_sub, when_tone, sub_faint) = when_parts(&Some(p.when.clone()));
                out.push(TaskRowData {
                    kind: 1,
                    key: p.key.as_str().into(),
                    title: p.title.as_str().into(),
                    facts: model(vec![p.fact.as_str().into()]),
                    when_main,
                    when_sub,
                    when_tone,
                    sub_faint,
                    open: p.open,
                    first,
                    said: format!("{}, {}, {}", p.title, p.fact, p.when.main).into(),
                    ..Default::default()
                });
                if p.open {
                    for exam in &p.exams {
                        out.push(row(exam, false, 2));
                    }
                }
            }
        }
    }
    out
}

fn group(g: &Group) -> TaskGroupData {
    let (put_off, toggle, open, put_rows) = match &g.put_off {
        Some(p) => (
            p.count.as_str(),
            p.toggle.as_str(),
            p.open,
            p.rows
                .iter()
                .enumerate()
                .map(|(i, r)| row(r, i == 0, 3))
                .collect(),
        ),
        None => ("", "", false, vec![]),
    };
    TaskGroupData {
        label: g.label.as_str().into(),
        put_off_label: g
            .put_off
            .as_ref()
            .map(|p| p.label.as_str())
            .unwrap_or_default()
            .into(),
        title: g.title.clone().unwrap_or_default().into(),
        count: g.count.map(|c| c.to_string()).unwrap_or_default().into(),
        rows: model(rows(&g.items)),
        put_off: put_off.into(),
        put_off_toggle: toggle.into(),
        put_off_open: open,
        put_off_rows: model(put_rows),
    }
}

pub fn empty(e: Option<&super::Empty>) -> TaskEmptyData {
    match e {
        Some(e) => TaskEmptyData {
            shown: true,
            icon: match e.icon {
                EmptyIcon::CheckCircle => 0,
                EmptyIcon::ListChecks => 1,
            },
            title: e.title.as_str().into(),
            hint: e.hint.clone().unwrap_or_default().into(),
            button: e.button.clone().unwrap_or_default().into(),
        },
        None => TaskEmptyData::default(),
    }
}

/// Puts Tugas & Ujian on its page.
pub fn put_tasks(page: &TasksPage, v: &TasksView) {
    page.set_title(v.title.as_str().into());
    page.set_show_label(v.show_label.as_str().into());
    page.set_open_label(v.open_label.as_str().into());
    page.set_done_label(v.done_label.as_str().into());
    page.set_done(v.done);
    page.set_filter_label(v.filter_label.as_str().into());
    page.set_chips(model(
        v.chips
            .iter()
            .map(|c| {
                let (light, dark) = course_color(c.color.unwrap_or("cyan"));
                TaskChipData {
                    label: c.label.as_str().into(),
                    code: c.code.clone().unwrap_or_default().into(),
                    has_dot: c.code.is_some(),
                    light,
                    dark,
                    on: c.on,
                }
            })
            .collect(),
    ));
    match &v.body {
        Body::Loading => {
            page.set_loading(true);
            page.set_top(model(vec![]));
            page.set_empty(TaskEmptyData::default());
            page.set_groups(model(vec![]));
            page.set_no_six("".into());
            page.set_no_six_button("".into());
        }
        Body::Lists {
            top,
            empty: e,
            groups,
            no_six,
        } => {
            page.set_loading(false);
            page.set_top(model(top.iter().map(group).collect()));
            page.set_empty(empty(e.as_ref()));
            page.set_groups(model(groups.iter().map(group).collect()));
            let (text, button) = no_six.clone().unwrap_or_default();
            page.set_no_six(text.into());
            page.set_no_six_button(button.into());
        }
    }
}
