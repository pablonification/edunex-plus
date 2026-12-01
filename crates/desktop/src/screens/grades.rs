//! Nilai (src/app/screens/grades.tsx): its view model (`vm`) worked out in Rust from the snapshot by
//! `edunex_core::planner`, put on `GradesPage`; the Student's changes (the eye, an expected grade, the target,
//! a term opened) kept for the app's life and worked out again at once.

pub mod vm;

#[cfg(test)]
mod tests;

use crate::screens::schedule::world::{Words, World};
use crate::ui::{course_color, model};
use crate::vm::{self as shell, Lang};
use crate::{
    AppWindow, GradesPage, NilaiChart, NilaiCourse, NilaiEdunexRow, NilaiFact, NilaiGrid,
    NilaiNote, NilaiPart, NilaiPoint, NilaiSeg, NilaiSixNote, NilaiTag, NilaiTarget, NilaiTerm,
    NilaiTermRow, Route,
};
use edunex_core::honors::LETTERS;
use edunex_core::models::StudyPlan;
use edunex_core::planner::{self, TARGET_PICKS, Target};
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;
use vm::{GradeCell, Grades, Page, Part, Tone};

thread_local! {
    /// What the last `show` worked from, so a change on the page is worked out again without the shell.
    static NOW: RefCell<Option<(World, Lang)>> = const { RefCell::new(None) };
    static STATE: RefCell<vm::State> = RefCell::new(vm::State::default());
    static WIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn show(window: &AppWindow, data: &shell::Data, lang: Lang) {
    let world = World::of(data);
    NOW.with(|now| *now.borrow_mut() = Some((world, lang)));
    if !WIRED.with(|w| w.replace(true)) {
        wire(window);
        if let Some(share) = std::env::var("EDUNEX_SCROLL")
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
        {
            window.global::<GradesPage>().set_scroll_share(share);
        }
        // Pictures: grades hidden (the eye pressed).
        if std::env::var("EDUNEX_GRADES_HIDDEN").is_ok_and(|v| v == "1") {
            STATE.with(|s| s.borrow_mut().hidden = Some(true));
        }
        if let Ok(term) = std::env::var("EDUNEX_GRADES_OPEN") {
            STATE.with(|s| s.borrow_mut().open = Some(term));
        }
    }
    refresh(window);
}

/// Works the page out again from what the last `show` saw and the Student's changes.
fn refresh(window: &AppWindow) {
    let Some((world, lang)) = NOW.with(|now| now.borrow().clone()) else {
        return;
    };
    let words = Words::new(lang, world.now);
    let grades = STATE.with(|s| vm::build(&world, &words, &s.borrow()));
    put(window, &grades);
}

/// Changes the Student's state and works the page out again.
fn change(window: &AppWindow, edit: impl FnOnce(&mut vm::State, &World)) {
    let Some((world, _)) = NOW.with(|now| now.borrow().clone()) else {
        return;
    };
    STATE.with(|s| edit(&mut s.borrow_mut(), &world));
    refresh(window);
}

/// An edit of the plan as saved (`usePlan`'s `update`): it starts from the saved plan, else a starting one.
fn edit_plan(state: &mut vm::State, world: &World, edit: impl FnOnce(&mut StudyPlan)) {
    let Some(record) = vm::record_of(world) else {
        return;
    };
    let (mut base, _) = vm::plans(world, &record, state);
    edit(&mut base);
    state.plan = Some(base);
}

fn wire(window: &AppWindow) {
    let page = window.global::<GradesPage>();
    let weak = window.as_weak();
    page.on_toggle_hidden(move || {
        if let Some(w) = weak.upgrade() {
            change(&w, |s, world| {
                let hidden = vm::grades_hidden(world, s);
                s.hidden = Some(!hidden);
            });
        }
    });
    let weak = window.as_weak();
    page.on_pick_grade(move |code, letter| {
        if let Some(w) = weak.upgrade()
            && let Some(grade) = LETTERS.get(letter as usize).copied()
        {
            change(&w, |s, world| {
                edit_plan(s, world, |p| {
                    p.expected.insert(code.to_string(), grade);
                })
            });
        }
    });
    let weak = window.as_weak();
    page.on_pick_target(move |i| {
        if let Some(w) = weak.upgrade()
            && let Some(value) = TARGET_PICKS.get(i as usize).copied()
        {
            change(&w, |s, world| {
                s.typing = None;
                edit_plan(s, world, |p| p.target = Some(value));
            });
        }
    });
    let weak = window.as_weak();
    page.on_type_target(move |text| {
        if let Some(w) = weak.upgrade() {
            change(&w, |s, world| {
                s.typing = Some(text.to_string());
                if let Target::Ok(value) = planner::parse_target(&text) {
                    edit_plan(s, world, |p| p.target = Some(value));
                }
            });
        }
    });
    let weak = window.as_weak();
    page.on_end_typing(move || {
        if let Some(w) = weak.upgrade() {
            change(&w, |s, _| s.typing = None);
        }
    });
    let weak = window.as_weak();
    page.on_toggle_term(move |term| {
        if let Some(w) = weak.upgrade() {
            change(&w, |s, _| {
                s.open = if s.open.as_deref() == Some(term.as_str()) {
                    None
                } else {
                    Some(term.to_string())
                };
            });
        }
    });
    let weak = window.as_weak();
    page.on_to_planner_clicked(move || {
        if let Some(w) = weak.upgrade() {
            w.global::<Route>()
                .invoke_go("plan".into(), "".into(), "planner".into());
        }
    });
    let weak = window.as_weak();
    page.on_need(move |code| {
        if let Some(w) = weak.upgrade() {
            w.global::<Route>()
                .invoke_go("course".into(), code, "grades".into());
        }
    });
    let weak = window.as_weak();
    page.on_sign_in(move || {
        if let Some(w) = weak.upgrade() {
            w.invoke_sign_in(1);
        }
    });
    page.on_open_six(|| eprintln!("grades: would open SIX (no real host here)"));
    page.on_open_questionnaire(|| {
        eprintln!("grades: would open SIX's questionnaire (no real host here)")
    });
}

fn ss(text: impl AsRef<str>) -> SharedString {
    text.as_ref().into()
}

fn tone(t: Tone) -> i32 {
    match t {
        Tone::Plain => 0,
        Tone::Muted => 1,
        Tone::Warning => 2,
        Tone::Success => 4,
    }
}

fn part(p: &Part) -> NilaiPart {
    NilaiPart {
        text: ss(&p.text),
        why: ss(p.why.as_deref().unwrap_or_default()),
        tone: tone(p.tone),
        warn: p.warning_icon,
    }
}

fn six_note(note: Option<&vm::Note>) -> NilaiSixNote {
    match note {
        Some(n) => NilaiSixNote {
            shown: true,
            tone: n.tone,
            title: ss(&n.title),
            body: ss(if n.rows.is_empty() {
                n.body.clone()
            } else {
                format!("{}\n{}", n.body, n.rows.join("\n"))
            }),
            rows: model(n.rows.iter().map(ss).collect()),
            button: ss(&n.button),
        },
        None => NilaiSixNote::default(),
    }
}

fn chart(c: &vm::Chart) -> NilaiChart {
    let point = |v: &Option<f64>| NilaiPoint {
        has: v.is_some(),
        v: v.unwrap_or_default() as f32,
    };
    // The IPK line between neighbouring points, dashed into the estimate (as chart.tsx splits its path).
    let split = c.estimate_from.unwrap_or(c.columns.len());
    let segs = (1..c.ipk.len())
        .filter_map(|i| {
            let (a, b) = (c.ipk[i - 1]?, c.ipk[i]?);
            Some(NilaiSeg {
                i1: i as i32 - 1,
                v1: a as f32,
                i2: i as i32,
                v2: b as f32,
                dashed: i >= split,
            })
        })
        .collect();
    let room = c.target.as_ref().map_or(0.0, |(_, label)| {
        (label.chars().count() as f32 * 6.6 + 14.0).min(140.0)
    });
    NilaiChart {
        label: ss(&c.label),
        columns: model(c.columns.iter().map(ss).collect()),
        min: c.min as f32,
        max: c.max as f32,
        grid: model(
            c.gridlines
                .iter()
                .map(|(v, l)| NilaiGrid {
                    v: *v as f32,
                    label: ss(l),
                })
                .collect(),
        ),
        ipk: model(c.ipk.iter().map(point).collect()),
        ip: model(c.ip.iter().map(point).collect()),
        segs: model(segs),
        estimate_from: c.estimate_from.map_or(-1, |i| i as i32),
        has_target: c.target.is_some(),
        target: c.target.as_ref().map_or(0.0, |t| t.0 as f32),
        target_label: ss(c.target.as_ref().map_or("", |t| t.1.as_str())),
        ipk_name: ss(&c.ipk_name),
        ip_name: ss(&c.ip_name),
        estimate: ss(c.estimate.as_deref().unwrap_or_default()),
        room,
    }
}

/// Puts the view model on the page.
fn put(window: &AppWindow, g: &Grades) {
    let page = window.global::<GradesPage>();
    page.set_title(ss(&g.title));
    page.set_hidden(g.hidden);
    page.set_letters(model(LETTERS.iter().map(|l| ss(l.as_str())).collect()));
    match &g.page {
        Page::Record(p) => {
            page.set_record(true);
            page.set_six_note(six_note(p.six_note.as_ref()));
            page.set_unread(ss(p.unread.as_deref().unwrap_or_default()));
            let (dt, db) = p.disagreement.clone().unwrap_or_default();
            page.set_disagree_title(ss(dt));
            page.set_disagree_body(ss(db));
            page.set_standing_label(ss(&p.standing.label));
            page.set_standing_said(ss(&p.standing.said));
            page.set_ipk(ss(&p.standing.ipk));
            page.set_ipk_said(ss(&p.standing.ipk_said));
            page.set_eye(ss(p.standing.eye.as_deref().unwrap_or_default()));
            page.set_facts(model(
                p.standing
                    .facts
                    .iter()
                    .map(|f| NilaiFact {
                        label: ss(&f.label),
                        why: ss(f.why.as_deref().unwrap_or_default()),
                        value: ss(&f.value),
                        said: ss(&f.value_said),
                        hint: model(f.hint.iter().map(part).collect()),
                    })
                    .collect(),
            ));
            let (ht, hb, hs) = p.hidden_line.clone().unwrap_or_default();
            page.set_hidden_text(ss(ht));
            page.set_hidden_button(ss(hb));
            page.set_hidden_said(ss(hs));
            page.set_chart_title(ss(&p.chart_title));
            page.set_to_planner(ss(&p.to_planner));
            page.set_has_chart(p.chart.is_some());
            if let Some(c) = &p.chart {
                page.set_chart(chart(c));
            }
            page.set_honors(ss(p.honors_sentence.as_deref().unwrap_or_default()));
            page.set_without_what_ifs(ss(p.without_what_ifs.as_deref().unwrap_or_default()));
            page.set_has_term(p.this_term.is_some());
            if let Some(t) = &p.this_term {
                page.set_term_title(ss(&t.title));
                page.set_term_description(ss(t.description.as_deref().unwrap_or_default()));
                page.set_term_rows(model(
                    t.rows
                        .iter()
                        .map(|r| match &r.grade {
                            GradeCell::Six { grade, said } => NilaiTermRow {
                                code: ss(&r.code),
                                name: ss(&r.name),
                                meta: ss(&r.meta),
                                need_said: ss(&r.need_said),
                                six: true,
                                grade: ss(grade),
                                grade_said: ss(said),
                                ..Default::default()
                            },
                            GradeCell::Select {
                                value,
                                guess,
                                label,
                                ..
                            } => NilaiTermRow {
                                code: ss(&r.code),
                                name: ss(&r.name),
                                meta: ss(&r.meta),
                                need_said: ss(&r.need_said),
                                six: false,
                                value: *value as i32,
                                guess: *guess,
                                label: ss(label),
                                ..Default::default()
                            },
                        })
                        .collect(),
                ));
                page.set_ipk_after_label(ss(&t.ipk_after_label));
                page.set_ipk_after(ss(&t.ipk_after));
                page.set_target(NilaiTarget {
                    label: ss(&t.target.label),
                    picks: model(t.target.picks.iter().map(ss).collect()),
                    picks_said: model(t.target.picks_said.iter().map(ss).collect()),
                    picked: t.target.picked.map_or(-1, |i| i as i32),
                    placeholder: ss(&t.target.other_placeholder),
                    other_said: ss(&t.target.other_said),
                    other_text: ss(&t.target.other_text),
                    invalid: ss(t.target.invalid.as_deref().unwrap_or_default()),
                });
                page.set_need_line(part(&t.need));
                page.set_edunex_note(ss(t.edunex_note.as_deref().unwrap_or_default()));
                let (qt, qb) = t.questionnaire_now.clone().unwrap_or_default();
                page.set_questionnaire_now(ss(qt));
                page.set_questionnaire_button(ss(qb));
                page.set_notes(model(
                    t.notes
                        .iter()
                        .map(|n| NilaiNote {
                            icon: if n.icon == "clipboard" { 0 } else { 1 },
                            text: ss(&n.text),
                            why: ss(&n.why),
                        })
                        .collect(),
                ));
            }
            page.set_transcript_title(ss(&p.transcript_title));
            page.set_transcript(model(
                p.transcript
                    .iter()
                    .map(|t| NilaiTerm {
                        term: ss(&t.term),
                        name: ss(&t.name),
                        disagree: ss(t.disagree.as_deref().unwrap_or_default()),
                        ip: ss(&t.ip),
                        in_progress: t.in_progress,
                        open: t.open,
                        courses: model(
                            t.courses
                                .iter()
                                .map(|c| NilaiCourse {
                                    code: ss(&c.code),
                                    name: ss(&c.name),
                                    tags: model(
                                        c.tags
                                            .iter()
                                            .map(|(text, t)| NilaiTag {
                                                text: ss(text),
                                                tone: tone(*t),
                                            })
                                            .collect(),
                                    ),
                                    sks: ss(&c.sks),
                                    grade: ss(c.grade.as_deref().unwrap_or_default()),
                                    failing: c.failing,
                                    struck: c.struck,
                                })
                                .collect(),
                        ),
                    })
                    .collect(),
            ));
        }
        Page::WithoutSix(p) => {
            page.set_record(false);
            page.set_six_note(six_note(p.six_note.as_ref()));
            page.set_needed(p.needed.is_some());
            if let Some(n) = &p.needed {
                page.set_needed_title(ss(&n.title));
                page.set_needed_body(ss(&n.body));
                page.set_needed_sign_in(ss(n.sign_in.as_deref().unwrap_or_default()));
            }
            page.set_courses_title(ss(&p.courses_title));
            page.set_courses_hint(ss(&p.courses_hint));
            page.set_courses_eye(ss(p.eye.as_deref().unwrap_or_default()));
            page.set_courses(model(
                p.courses
                    .iter()
                    .map(|r| {
                        let (light, dark) = course_color(r.color.unwrap_or("cyan"));
                        NilaiEdunexRow {
                            code: ss(&r.code),
                            light,
                            dark,
                            known: r.color.is_some(),
                            name: ss(&r.name),
                            meta: ss(&r.meta),
                            trailing: ss(&r.trailing),
                        }
                    })
                    .collect(),
            ));
        }
    }
}
