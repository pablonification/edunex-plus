//! A Task's page as the window's types (`ui/screens/task.slint`).

use super::html::Block;
use super::{EditNotice, FileItem, MarkLine, Page, TaskView};
use crate::screens::tasks::slint_rows::{note, status, tone};
use crate::screens::tasks::world::facts_label;
use crate::ui::{course_color, model};
use crate::{
    TaskAnswerFileData, TaskBlockData, TaskEmptyData, TaskFactData, TaskFileData, TaskMessageData,
    TaskPage, TaskStepData,
};
use slint::{ModelRc, SharedString};

pub fn blocks(list: &[Block]) -> ModelRc<TaskBlockData> {
    model(
        list.iter()
            .map(|b| match b {
                Block::Para(t) => TaskBlockData {
                    marker: SharedString::new(),
                    text: t.as_str().into(),
                },
                Block::Item(m, t) => TaskBlockData {
                    marker: m.as_str().into(),
                    text: t.as_str().into(),
                },
            })
            .collect(),
    )
}

pub fn file(f: &FileItem) -> TaskFileData {
    TaskFileData {
        name: f.name.as_str().into(),
        url: f.url.as_str().into(),
        badge: f.badge.as_str().into(),
        viewable: f.viewable,
        said: f.said.as_str().into(),
    }
}

fn s(text: &str) -> SharedString {
    text.into()
}

/// Puts a Task's page on its global.
pub fn put(page: &TaskPage, p: &Page) {
    match p {
        Page::Loading => page.set_state(2),
        Page::NotFound { title, back } => {
            page.set_state(1);
            page.set_missing(TaskEmptyData {
                shown: true,
                icon: 1,
                title: s(title),
                hint: SharedString::new(),
                button: s(back),
            });
        }
        Page::Task(v) => {
            page.set_state(0);
            put_task(page, v);
        }
    }
}

fn put_task(page: &TaskPage, v: &TaskView) {
    let (light, dark) = course_color(v.color);
    page.set_code(s(&v.code));
    page.set_light(light);
    page.set_dark(dark);
    page.set_module(s(v.module.as_deref().unwrap_or("")));
    page.set_title(s(&v.title));
    page.set_facts(model(
        v.facts
            .iter()
            .map(|f| TaskFactData {
                text: s(&f.text),
                tone: tone(f.tone),
                strong: f.strong,
                clock: f.clock,
            })
            .collect(),
    ));
    let (label, id, why) = v
        .exam
        .as_ref()
        .map(|e| (e.label.as_str(), e.exam_id.as_str(), e.why.as_str()))
        .unwrap_or_default();
    page.set_exam_label(s(label));
    page.set_exam_id(s(id));
    page.set_exam_why(s(why));
    page.set_notes(model(
        v.notes
            .iter()
            .map(|(n, why)| note(n, why.as_deref().unwrap_or("")))
            .collect(),
    ));
    match &v.edit {
        None => page.set_edit_kind(0),
        Some(EditNotice::Box {
            warning,
            title,
            body,
            see,
            check,
            check_said,
            open,
        }) => {
            page.set_edit_kind(1);
            page.set_edit_warning(*warning);
            page.set_edit_title(s(title));
            page.set_edit_body(s(body.as_deref().unwrap_or("")));
            page.set_edit_see(s(see.as_deref().unwrap_or("")));
            page.set_edit_check(s(check));
            page.set_edit_check_said(s(check_said));
            page.set_edit_open(s(open.as_deref().unwrap_or("")));
        }
        Some(EditNotice::Nothing { text }) => {
            page.set_edit_kind(2);
            page.set_edit_title(s(text));
        }
    }
    page.set_instructions_title(s(&v.instructions_title));
    page.set_instructions(blocks(&v.instructions));
    page.set_no_instructions(s(v.no_instructions.as_deref().unwrap_or("")));
    page.set_files_title(s(&v.files_title));
    page.set_files(model(v.files.iter().map(file).collect()));
    match &v.history {
        Some(h) => {
            page.set_history_title(s(&h.title));
            page.set_history_shown(h.shown);
            page.set_steps(model(
                h.steps
                    .iter()
                    .map(|st| TaskStepData {
                        title: s(&st.title),
                        when: s(&st.when),
                        note: s(st.note.as_deref().unwrap_or("")),
                        dot: match st.dot {
                            super::Dot::Done => 0,
                            super::Dot::Submitted => 1,
                            super::Dot::Warning => 2,
                            super::Dot::Ahead => 3,
                        },
                        changes: model(st.changes.iter().map(|c| s(&c.text)).collect()),
                        what_to_do: s(st.what_to_do.as_deref().unwrap_or("")),
                    })
                    .collect(),
            ));
        }
        None => {
            page.set_history_shown(false);
            page.set_steps(model(vec![]));
        }
    }
    page.set_open_in_edunex(s(&v.open_in_edunex));

    let h = &v.hand_in;
    page.set_status(status(h.status));
    page.set_status_label(s(&h.status_label));
    page.set_subtitle(s(&h.subtitle));
    let (score_label, score) = h.score.clone().unwrap_or_default();
    page.set_score_label(score_label.into());
    page.set_score(score.into());
    match &h.note {
        Some((title, text)) => {
            page.set_note_title(s(title));
            page.set_note(blocks(text));
        }
        None => page.set_note(model(vec![])),
    }
    page.set_answer_label(s(h.answer_label.as_deref().unwrap_or("")));
    page.set_editor(s(h.editor.as_deref().unwrap_or("")));
    page.set_saved(blocks(&h.saved));
    page.set_answer_files(model(
        h.files
            .iter()
            .map(|f| TaskAnswerFileData {
                file: file(&f.file),
                can_preview: f.can_preview,
                can_download: f.can_download,
                can_remove: f.can_remove,
                preview_said: s(&f.preview_said),
                download_said: s(&f.download_said),
                remove_said: s(&f.remove_said),
            })
            .collect(),
    ));
    match &h.attach {
        Some((attach, drop, rules)) => {
            page.set_attach(s(attach));
            page.set_drop(s(drop));
            let rules: Vec<&str> = rules.iter().map(String::as_str).collect();
            page.set_rules(facts_label(&rules).into());
        }
        None => page.set_attach(SharedString::new()),
    }
    let (group, group_button) = h.group.clone().unwrap_or_default();
    page.set_group(group.into());
    page.set_group_button(group_button.into());
    page.set_info(s(h.info.as_deref().unwrap_or("")));
    match &h.buttons {
        Some(b) => {
            page.set_draft(s(&b.draft));
            page.set_submit(s(&b.submit));
            page.set_can_save(b.can_save);
            page.set_can_submit(b.can_submit);
            page.set_explainer(s(&b.explainer));
        }
        None => {
            page.set_draft(SharedString::new());
            page.set_submit(SharedString::new());
        }
    }
    match &h.why {
        Some((text, t)) => {
            page.set_why(s(text));
            page.set_why_tone(tone(*t));
        }
        None => page.set_why(SharedString::new()),
    }
    page.set_why_fix(s(h.why_fix.as_deref().unwrap_or("")));
    page.set_returned(s(h.returned.as_deref().unwrap_or("")));
    match &h.mark {
        None => page.set_mark_kind(0),
        Some(MarkLine::Ask {
            ask,
            menu,
            menu_said,
            ..
        }) => {
            page.set_mark_kind(1);
            page.set_mark_text(s(ask));
            page.set_mark_button(s(menu));
            page.set_mark_said(s(menu_said));
        }
        Some(MarkLine::Group { ask, button }) => {
            page.set_mark_kind(2);
            page.set_mark_text(s(ask));
            page.set_mark_button(s(button));
            page.set_mark_said(s(button));
        }
        Some(MarkLine::Marked { text, undo }) => {
            page.set_mark_kind(3);
            page.set_mark_text(s(text));
            page.set_mark_button(s(undo));
            page.set_mark_said(s(undo));
        }
    }
    page.set_sent(s(h.sent.as_deref().unwrap_or("")));

    match &v.thread {
        Some(t) => {
            page.set_thread(true);
            page.set_thread_title(s(&t.title));
            page.set_thread_count(t.count.map(|c| c.to_string()).unwrap_or_default().into());
            page.set_thread_empty(s(t.empty.as_deref().unwrap_or("")));
            page.set_thread_placeholder(s(&t.placeholder));
            page.set_thread_hint(s(t.hint.as_deref().unwrap_or("")));
            page.set_messages(model(
                t.messages
                    .iter()
                    .map(|m| TaskMessageData {
                        initials: s(&m.initials),
                        name: s(&m.name),
                        lecturer: s(m.lecturer.as_deref().unwrap_or("")),
                        when: s(&m.when),
                        text: blocks(&m.text),
                        mine: m.mine,
                        files: model(m.files.iter().map(file).collect()),
                    })
                    .collect(),
            ));
        }
        None => page.set_thread(false),
    }
}
