//! Rencana studi (src/app/screens/plan.tsx): its tabs, the KRS, UKT and ITB's academic calendar. The words and rows
//! come from `plan/view.rs`. The Rencana (planner) and Kurikulum tabs aren't drawn yet.

#[cfg(test)]
mod tests;
pub mod view;

use crate::ui::{course_color, model};
use crate::vm::{self, Lang};
use crate::{AppWindow, PlanBill, PlanCourse, PlanDeadline, PlanPage, PlanRound, PlanStep};
use slint::{Color, ComponentHandle};

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let route = window.global::<crate::Route>();
    if route.get_screen() != "plan" {
        return;
    }
    let p = view::plan(data, lang, &route.get_tab());
    let page = window.global::<PlanPage>();
    page.set_title(p.title.clone().into());
    page.set_tabs(model(p.tabs.iter().map(|t| t.clone().into()).collect()));
    page.set_tab(p.tab as i32);
    let (title, body, action) = p.need_six.clone().unwrap_or_default();
    page.set_need_six_title(title.into());
    page.set_need_six_body(body.into());
    page.set_need_six_action(action.into());
    page.set_has_krs(p.krs.is_some());
    page.set_krs_empty(p.krs_empty.clone().unwrap_or_default().into());
    if let Some(k) = &p.krs {
        page.set_krs_tone(k.tone.index());
        page.set_krs_title(k.title.clone().into());
        page.set_krs_overlap(k.overlap.clone().unwrap_or_default().into());
        page.set_krs_hint(k.hint.clone().into());
        page.set_krs_advisor(k.advisor.clone().unwrap_or_default().into());
        page.set_krs_window(k.window.clone().unwrap_or_default().into());
        page.set_krs_to_schedule(k.to_schedule.clone().unwrap_or_default().into());
        page.set_courses_title(k.courses_title.clone().into());
        page.set_sks(k.sks.clone().into());
        page.set_share(k.share);
        page.set_over(k.over);
        page.set_courses(model(
            k.courses
                .iter()
                .map(|c| {
                    let (known, light, dark) = match c.color {
                        Some(id) => {
                            let (l, d) = course_color(id);
                            (true, l, d)
                        }
                        None => (false, Color::default(), Color::default()),
                    };
                    PlanCourse {
                        code: c.code.clone().into(),
                        known,
                        light,
                        dark,
                        name: c.name.clone().into(),
                        sks: c.sks.clone().into(),
                        clash: c.clash.clone().unwrap_or_default().into(),
                        note: c.note.clone().unwrap_or_default().into(),
                    }
                })
                .collect(),
        ));
        page.set_same_class(k.same_class.clone().unwrap_or_default().into());
        page.set_rounds(model(
            k.rounds
                .iter()
                .map(|(title, steps)| PlanRound {
                    title: title.clone().into(),
                    steps: model(
                        steps
                            .iter()
                            .map(|s| PlanStep {
                                label: s.label.clone().into(),
                                when: s.when.clone().into(),
                                done: s.done,
                            })
                            .collect(),
                    ),
                })
                .collect(),
        ));
    }
    page.set_bills(model(
        p.bills
            .iter()
            .map(|b| PlanBill {
                term: b.term.clone().into(),
                amount: b.amount.clone().into(),
                status: b.status.clone().into(),
                tone: b.tone.index(),
                detail: b.detail.clone().into(),
            })
            .collect(),
    ));
    page.set_bills_note(p.bills_note.clone().into());
    page.set_bills_empty(p.bills_empty.clone().unwrap_or_default().into());
    page.set_deadlines(model(
        p.deadlines
            .iter()
            .map(|d| PlanDeadline {
                date: d.date.clone().into(),
                title: d.title.clone().into(),
                meaning: d.meaning.clone().into(),
                tone: d.tone.index(),
                when: d.when.clone().unwrap_or_default().into(),
                past: d.past,
            })
            .collect(),
    ));
    page.set_deadlines_empty(p.deadlines_empty.clone().unwrap_or_default().into());
    let weak = window.as_weak();
    page.on_pressed(move |what, i| {
        let Some(w) = weak.upgrade() else { return };
        let go = |screen: &str, tab: &str| {
            w.global::<crate::Route>()
                .invoke_go(screen.into(), "".into(), tab.into())
        };
        match what.as_str() {
            "tab" => {
                if let Some(tab) = view::TABS.get(i as usize) {
                    w.global::<PlanPage>().set_tab(i);
                    go("plan", tab);
                }
            }
            "to-schedule" => go("schedule", ""),
            "sign-in-six" => eprintln!("plan: would open SIX's sign-in window"),
            _ => {}
        }
    });
}
