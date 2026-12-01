//! An exam's page as the window's types (`ui/screens/exam.slint`).

use super::{Card, ExamView, Page};
use crate::screens::task::slint_file;
use crate::screens::tasks::slint_rows::{status, tone};
use crate::ui::{course_color, model};
use crate::{ExamCardData, ExamLinkData, ExamModuleData, ExamOtherData, ExamPage, TaskEmptyData};
use slint::SharedString;

fn s(text: &str) -> SharedString {
    text.into()
}

pub fn put(page: &ExamPage, p: &Page) {
    match p {
        Page::Loading => page.set_state(2),
        Page::NotFound(title) => {
            page.set_state(1);
            page.set_missing(TaskEmptyData {
                shown: true,
                icon: 2,
                title: s(title),
                hint: SharedString::new(),
                button: SharedString::new(),
            });
        }
        Page::Exam(v) => {
            page.set_state(0);
            put_exam(page, v);
        }
    }
}

fn card(c: &Card) -> ExamCardData {
    match c {
        Card::Class {
            label,
            day,
            time,
            length,
            room,
            no_room,
        } => ExamCardData {
            kind: 0,
            label: s(label),
            day: s(day),
            time: s(time),
            length: s(length),
            room: s(room.as_deref().unwrap_or("")),
            has_room: room.is_some(),
            title: s(no_room),
            chip_status: -1,
            ..Default::default()
        },
        Card::Edunex {
            label,
            day,
            time,
            title,
        } => ExamCardData {
            kind: 1,
            label: s(label),
            day: s(day),
            time: s(time.as_deref().unwrap_or("")),
            title: s(title.as_deref().unwrap_or("")),
            chip_status: -1,
            ..Default::default()
        },
        Card::TakeHome {
            label,
            chip,
            day,
            due,
            link,
            link_sub,
            task_id,
        } => ExamCardData {
            kind: 2,
            label: s(label),
            chip: s(chip.as_ref().map(|c| c.1.as_str()).unwrap_or("")),
            chip_status: chip.as_ref().map_or(-1, |c| status(c.0)),
            day: s(day),
            time: s(due.as_deref().unwrap_or("")),
            link: s(link),
            link_sub: s(link_sub.as_deref().unwrap_or("")),
            task: s(task_id),
            ..Default::default()
        },
    }
}

fn put_exam(page: &ExamPage, v: &ExamView) {
    let (light, dark) = course_color(v.color);
    page.set_tag(s(&v.tag));
    page.set_code(s(&v.code));
    page.set_light(light);
    page.set_dark(dark);
    page.set_title(s(&v.title));
    page.set_description(s(&v.description));
    page.set_export(s(&v.export));
    page.set_when_title(s(&v.when_title));
    page.set_cards(model(v.cards.iter().map(card).collect()));
    page.set_week(s(v.week.as_deref().unwrap_or("")));
    page.set_outline_only(s(v.outline_only.as_deref().unwrap_or("")));
    match &v.disagree {
        Some(d) => {
            page.set_disagree_title(s(&d.title));
            page.set_disagree_body(s(&d.body));
            page.set_disagree_copy(s(&d.copy));
            page.set_disagree_announcements(s(&d.announcements));
        }
        None => page.set_disagree_title(SharedString::new()),
    }
    page.set_check_announcements(s(v.check_announcements.as_deref().unwrap_or("")));
    match &v.before {
        Some(b) => {
            page.set_before_attended(s(&b.attended));
            page.set_before_budget(s(&b.budget));
            page.set_before_tone(tone(b.tone));
            page.set_before_link(s(&b.link));
        }
        None => page.set_before_attended(SharedString::new()),
    }
    match &v.study {
        Some(st) => {
            page.set_study_title(s(&st.title));
            page.set_files_label(s(st.files_label.as_deref().unwrap_or("")));
            page.set_files(model(st.files.iter().map(slint_file).collect()));
            page.set_modules_label(s(st.modules_label.as_deref().unwrap_or("")));
            page.set_open_modules(s(&st.open_modules));
            page.set_modules(model(
                st.modules
                    .iter()
                    .map(|m| ExamModuleData {
                        n: s(&m.n),
                        title: s(&m.title),
                        items: s(&m.items),
                    })
                    .collect(),
            ));
        }
        None => {
            page.set_study_title(SharedString::new());
            page.set_files(model(vec![]));
            page.set_modules(model(vec![]));
        }
    }
    page.set_official(s(v.official.as_deref().unwrap_or("")));
    page.set_links(model(
        v.links
            .iter()
            .map(|l| ExamLinkData {
                label: s(&l.label),
                sub: s(l.sub.as_deref().unwrap_or("")),
                url: s(&l.url),
            })
            .collect(),
    ));
    page.set_others_title(s(&v.others_title));
    page.set_others(model(
        v.others
            .iter()
            .map(|o| {
                let (light, dark) = course_color(o.color);
                ExamOtherData {
                    id: s(&o.id),
                    tag: s(&o.tag),
                    code: s(&o.code),
                    light,
                    dark,
                    when: s(&o.when),
                }
            })
            .collect(),
    ));
}
