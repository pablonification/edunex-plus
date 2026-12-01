//! Beranda (src/app/screens/home.tsx): what's on now, today and tomorrow, what needs the Student, what changed,
//! and each course's absences left. The words and rows come from `home/view.rs`, worked out by `crates/core`.

#[cfg(test)]
mod ledger;
#[cfg(test)]
mod tests;
pub mod view;

use crate::screens::presence::labels::Tone;
use crate::ui::{course_color, model};
use crate::vm::{self, ColorId, Lang};
use crate::{
    AppWindow, HomeChange, HomeCourse, HomeDay, HomeMeta, HomeNeed, HomeNow, HomePage, HomeStep,
    StatusData,
};
use slint::{Color, ComponentHandle, Image, ModelRc};
use view::{ButtonStyle, Go, Now, Pip, StepIcon};

/// A course's color for the window: (known, light, dark); an outline when the app doesn't know it.
fn colors(id: Option<ColorId>) -> (bool, Color, Color) {
    match id {
        Some(id) => {
            let (light, dark) = course_color(id);
            (true, light, dark)
        }
        None => (false, Color::default(), Color::default()),
    }
}

/// A row's statuses with their icons (`STATUS_ICON`); the card says them without (`icons` false).
fn statuses(
    list: &[view::ClassStatus],
    icons: bool,
) -> (ModelRc<StatusData>, ModelRc<slint::SharedString>) {
    let whys = model(list.iter().map(|s| s.why.clone().into()).collect());
    if !icons {
        // On the card each status is `Explained` (dotted, its why in its name), without icons.
        let shown: Vec<vm::Status> = list
            .iter()
            .map(|s| vm::Status {
                icon: None,
                explained: true,
                ..s.status.clone()
            })
            .collect();
        return (crate::ui::statuses(&shown), whys);
    }
    let shown = list
        .iter()
        .map(|s| {
            let svg: Option<&[u8]> = match s.key {
                "out" => Some(include_bytes!("../../ui/screens/home/icons/target-16.svg")),
                "clash" => Some(include_bytes!("../../ui/screens/home/icons/overlap-16.svg")),
                "moved" => Some(include_bytes!("../../ui/screens/home/icons/clock-16.svg")),
                "none" => Some(include_bytes!("../../ui/screens/home/icons/hand-16.svg")),
                "notInSix" => Some(include_bytes!(
                    "../../ui/screens/home/icons/megaphone-16.svg"
                )),
                _ => None,
            };
            let svg = svg.filter(|_| icons);
            StatusData {
                text: s.status.text.clone().into(),
                tone: crate::ui::tone(s.status.tone),
                icon: svg
                    .map(|b| Image::load_from_svg_data(b).expect("SVG"))
                    .unwrap_or_default(),
                has_icon: svg.is_some(),
                // A row's reason is behind its info button.
                explained: false,
            }
        })
        .collect();
    (model(shown), whys)
}

fn change_icon(name: &str) -> Image {
    let svg: &[u8] = match name {
        "list-checks" => include_bytes!("../../ui/screens/home/icons/list-checks-16.svg"),
        "file-text" => include_bytes!("../../ui/screens/home/icons/file-text-16.svg"),
        "pen-line" => include_bytes!("../../ui/screens/home/icons/pen-line-16.svg"),
        "handed-back" => include_bytes!("../../ui/screens/home/icons/handed-back-16.svg"),
        "chat" => include_bytes!("../../ui/screens/home/icons/chat-16.svg"),
        "calendar-clock" => include_bytes!("../../ui/screens/home/icons/calendar-clock-16.svg"),
        "megaphone" => include_bytes!("../../ui/screens/home/icons/megaphone-16.svg"),
        "graduation-cap" => include_bytes!("../../ui/screens/home/icons/graduation-cap-16.svg"),
        "star" => include_bytes!("../../ui/screens/home/icons/star-16.svg"),
        "shield-check" => include_bytes!("../../ui/screens/home/icons/shield-check-16.svg"),
        _ => include_bytes!("../../ui/screens/home/icons/bell-16.svg"),
    };
    Image::load_from_svg_data(svg).expect("the icon is SVG")
}

fn day(row: &view::DayRow) -> HomeDay {
    let (known, light, dark) = colors(row.color);
    let (shown, _) = statuses(&row.statuses, true);
    let trailing = row.trailing.clone();
    HomeDay {
        start: row.start.clone().into(),
        end: row.end.clone().into(),
        start_tone: kit_tone(row.start_tone),
        past: row.past,
        title: row.title.clone().into(),
        code: row.code.clone().unwrap_or_default().into(),
        known,
        light,
        dark,
        meta: view::facts_label(&row.meta.iter().map(String::as_str).collect::<Vec<_>>()).into(),
        activity: row.activity.clone().unwrap_or_default().into(),
        statuses: shown,
        why: row.why.clone().unwrap_or_default().into(),
        trailing: trailing
            .as_ref()
            .map(|t| t.text.clone())
            .unwrap_or_default()
            .into(),
        trailing_tone: trailing.as_ref().map_or(1, |t| kit_tone(t.tone)),
        trailing_bold: trailing.as_ref().is_some_and(|t| t.bold),
        live_dot: trailing.as_ref().is_some_and(|t| t.live_dot),
        video: row.video,
        snooze: row.snooze.clone().unwrap_or_default().into(),
        said: row.said.clone().into(),
    }
}

/// A tone as the kit numbers it (Kit.tone: 5 is faint).
fn kit_tone(t: Tone) -> i32 {
    t.index()
}

fn now(n: &Now, now_label: &str) -> HomeNow {
    let _ = now_label;
    match n {
        Now::Hidden => HomeNow::default(),
        Now::Free(line) => HomeNow {
            kind: 1,
            line: line.clone().into(),
            ..HomeNow::default()
        },
        Now::Unread { text, hint, open } => HomeNow {
            kind: 2,
            line: text.clone().into(),
            hint: hint.clone().into(),
            open_label: open.clone().into(),
            ..HomeNow::default()
        },
        Now::Card(card) => {
            let (known, light, dark) = colors(card.color);
            let (shown, whys) = statuses(&card.statuses, false);
            let words: Vec<&str> = card
                .statuses
                .iter()
                .map(|s| s.status.text.as_str())
                .collect();
            HomeNow {
                kind: 3,
                has_time: card.start.is_some(),
                start: card.start.clone().unwrap_or_default().into(),
                end: card.end.clone().unwrap_or_default().into(),
                raised: card.raised,
                live: card.live,
                fresh: card.fresh,
                eyebrow: card.eyebrow.clone().into(),
                title: card.title.clone().into(),
                code: card.code.clone().into(),
                known,
                light,
                dark,
                room: card.room.clone().unwrap_or_default().into(),
                window_for: card.window_for.clone().unwrap_or_default().into(),
                activity: card.activity.clone().unwrap_or_default().into(),
                meeting: card.meeting.clone().unwrap_or_default().into(),
                statuses: shown,
                whys,
                not_in_six: card
                    .not_in_six
                    .as_ref()
                    .map(|(t, _)| t.clone())
                    .unwrap_or_default()
                    .into(),
                not_in_six_why: card
                    .not_in_six
                    .as_ref()
                    .map(|(_, w)| w.clone())
                    .unwrap_or_default()
                    .into(),
                join: card
                    .join
                    .as_ref()
                    .map(|j| j.text.clone())
                    .unwrap_or_default()
                    .into(),
                join_said: card
                    .join
                    .as_ref()
                    .map(|j| j.said.clone())
                    .unwrap_or_default()
                    .into(),
                join_primary: card.join.as_ref().is_some_and(|j| j.primary),
                steps: model(
                    card.steps
                        .iter()
                        .map(|s| HomeStep {
                            icon: match s.icon {
                                StepIcon::Six => 0,
                                StepIcon::Edunex => 1,
                                StepIcon::Done => 2,
                                StepIcon::Faint => 3,
                            },
                            label: s.label.clone().into(),
                            status: s.status.clone().unwrap_or_default().into(),
                            status_strong: s.status_strong,
                            left: s.left.as_ref().map_or(0.0, |(l, _)| *l),
                            has_bar: s.left.is_some(),
                            bar_said: s
                                .left
                                .as_ref()
                                .map(|(_, w)| w.clone())
                                .unwrap_or_default()
                                .into(),
                            why: s.why.clone().unwrap_or_default().into(),
                            button: s
                                .button
                                .as_ref()
                                .map(|b| b.text.clone())
                                .unwrap_or_default()
                                .into(),
                            button_said: s
                                .button
                                .as_ref()
                                .map(|b| b.said.clone())
                                .unwrap_or_default()
                                .into(),
                            button_variant: match s.button.as_ref().map(|b| b.style) {
                                Some(ButtonStyle::Primary) => 1,
                                Some(ButtonStyle::Ghost) => 2,
                                _ => 0,
                            },
                            has_button: s.button.is_some(),
                            arrow: s.button.as_ref().is_some_and(|b| b.arrow),
                        })
                        .collect(),
                ),
                unread: card.unread.clone().unwrap_or_default().into(),
                open_label: card.unread_open.clone().into(),
                said: vm::row_label(&[
                    &card.eyebrow,
                    &card.title,
                    &card.code,
                    card.room.as_deref().unwrap_or(""),
                    &words.join(", "),
                ])
                .into(),
                line: Default::default(),
                hint: Default::default(),
            }
        }
    }
}

/// Puts Beranda's words and rows on its page, and what each press does.
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let page = window.global::<HomePage>();
    let b = view::beranda(data, lang);
    page.set_greeting(b.greeting.clone().into());
    page.set_exam_week(b.exam_week.clone().unwrap_or_default().into());
    page.set_exam_week_said(b.exam_week_said.clone().unwrap_or_default().into());
    page.set_page_note(b.page_note.clone().unwrap_or_default().into());
    page.set_loading(b.loading);
    page.set_now_label(b.now_label.clone().into());
    page.set_now(now(&b.now, &b.now_label));
    page.set_today_title(b.today_title.clone().into());
    page.set_no_six(
        b.no_six
            .as_ref()
            .map(|(t, _)| t.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_no_six_action(
        b.no_six
            .as_ref()
            .and_then(|(_, a)| a.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_today(model(b.today.iter().map(day).collect()));
    page.set_today_empty(b.today_empty.clone().unwrap_or_default().into());
    page.set_tomorrow_title(b.tomorrow_title.clone().into());
    page.set_tomorrow(model(b.tomorrow.iter().map(day).collect()));
    page.set_needs_title(b.needs_title.clone().into());
    page.set_needs_loading(b.needs_loading);
    page.set_needs(model(
        b.needs
            .iter()
            .map(|n| {
                let (known, light, dark) = colors(n.course.as_ref().and_then(|(_, c)| *c));
                HomeNeed {
                    title: n.title.clone().into(),
                    code: n
                        .course
                        .as_ref()
                        .map(|(c, _)| c.clone())
                        .unwrap_or_default()
                        .into(),
                    known,
                    light,
                    dark,
                    meta: model(
                        n.meta
                            .iter()
                            .map(|(text, t)| HomeMeta {
                                text: text.clone().into(),
                                tone: kit_tone(*t),
                            })
                            .collect(),
                    ),
                    note: n
                        .note
                        .as_ref()
                        .map(|(t, _)| t.clone())
                        .unwrap_or_default()
                        .into(),
                    note_tone: n.note.as_ref().map_or(1, |(_, t)| kit_tone(*t)),
                    when: n.when.clone().unwrap_or_default().into(),
                    when_tone: kit_tone(n.when_tone),
                    snooze: n.snooze.clone().unwrap_or_default().into(),
                    why: n.why.clone().unwrap_or_default().into(),
                    said: n.said.clone().into(),
                }
            })
            .collect(),
    ));
    let empty = b.needs_empty.clone();
    page.set_needs_empty(
        empty
            .as_ref()
            .map(|e| e.text.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_needs_empty_hint(
        empty
            .as_ref()
            .map(|e| e.hint.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_needs_clear(empty.as_ref().is_none_or(|e| e.clear));
    page.set_changes_title(b.changes_title.clone().into());
    page.set_changes_all(b.changes_all.clone().into());
    page.set_changes(model(
        b.changes
            .iter()
            .map(|c| {
                let (known, light, dark) = colors(c.color);
                HomeChange {
                    icon: change_icon(c.icon),
                    important: c.important,
                    title: c.title.clone().into(),
                    code: c.code.clone().unwrap_or_default().into(),
                    known,
                    light,
                    dark,
                    when: c.when.clone().into(),
                    said: c.said.clone().into(),
                }
            })
            .collect(),
    ));
    page.set_changes_empty(b.changes_empty.clone().unwrap_or_default().into());
    page.set_courses_title(b.courses_title.clone().into());
    page.set_courses_count(
        b.courses_count
            .map(|n| n.to_string())
            .unwrap_or_default()
            .into(),
    );
    page.set_budget_label(b.budget_label.clone().unwrap_or_default().into());
    page.set_courses(model(
        b.courses
            .iter()
            .map(|c| {
                let (known, light, dark) = colors(c.color);
                let budget = c.budget.as_ref();
                HomeCourse {
                    code: c.code.clone().into(),
                    name: c.name.clone().into(),
                    known,
                    light,
                    dark,
                    pips: model(
                        budget
                            .map(|b| {
                                b.pips
                                    .iter()
                                    .map(|p| match p {
                                        Pip::Used => 0,
                                        Pip::Left => 1,
                                        Pip::Over => 2,
                                        Pip::Estimate => 3,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    ),
                    full: budget.is_some_and(|b| b.full),
                    word: budget.map(|b| b.word.clone()).unwrap_or_default().into(),
                    tone: budget.map_or(0, |b| kit_tone(b.tone)),
                    said: budget.map(|b| b.said.clone()).unwrap_or_default().into(),
                    quiet: c.quiet.clone().unwrap_or_default().into(),
                    not_on_edunex: c.not_on_edunex.clone().unwrap_or_default().into(),
                    external: c
                        .external
                        .as_ref()
                        .map(|(l, _)| l.clone())
                        .unwrap_or_default()
                        .into(),
                    opens: c.opens,
                }
            })
            .collect(),
    ));
    page.set_courses_empty(b.courses_empty.clone().unwrap_or_default().into());

    let weak = window.as_weak();
    page.on_pressed(move |what, i| {
        let Some(w) = weak.upgrade() else { return };
        go(&w, &pressed(&b, &what, i as usize));
    });
}

/// What a press on Beranda does: the row's or button's `Go`.
pub fn pressed(b: &view::Beranda, what: &str, i: usize) -> Go {
    let card = match &b.now {
        Now::Card(card) => Some(card.as_ref()),
        _ => None,
    };
    let courses = |i: usize| b.courses.get(i);
    match what {
        "today" => b.today.get(i).map(|r| r.go.clone()),
        "tomorrow" => b.tomorrow.get(i).map(|r| r.go.clone()),
        "need" => b.needs.get(i).map(|r| r.go.clone()),
        "change" => b.changes.get(i).map(|r| r.go.clone()),
        "card" => card.map(|c| c.go.clone()),
        "join" => card
            .and_then(|c| c.join.as_ref())
            .map(|j| Go::Open(j.url.clone())),
        "step" => card
            .and_then(|c| c.steps.get(i))
            .and_then(|s| s.button.as_ref())
            .map(|b| b.go.clone()),
        "course" => courses(i).filter(|c| c.opens).map(|c| Go::Route {
            screen: "course".into(),
            key: c.code.clone(),
            tab: String::new(),
        }),
        "course-external" => courses(i)
            .and_then(|c| c.external.as_ref())
            .map(|(_, url)| Go::Open(url.clone())),
        "exam-week" => Some(Go::Route {
            screen: "schedule".into(),
            key: String::new(),
            tab: String::new(),
        }),
        _ => None,
    }
    .unwrap_or(Go::Nothing)
}

/// Moves the window, or says what page it would open (pages open in the webview window later; never a real host).
fn go(window: &AppWindow, to: &Go) {
    match to {
        Go::Route { screen, key, tab } => {
            window
                .global::<crate::Route>()
                .invoke_go(screen.into(), key.into(), tab.into());
        }
        Go::Open(url) => eprintln!("beranda: would open {url}"),
        Go::Nothing => {}
    }
}
