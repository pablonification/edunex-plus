//! Presensi (src/app/screens/presence.tsx): the next class day in one sentence, what needs the Student now, the
//! key to the absence bars, every course grouped by what it asks of the Student, and how it's counted. The view
//! model is worked out in `presence/view.rs` from the datasets by `crates/core`; this file puts it on the page.

pub mod labels;
#[cfg(test)]
mod tests;
pub mod view;

use crate::screens::schedule::world::World;
use crate::ui::{course_color, model};
use crate::vm::{self, Lang};
use crate::{AppWindow, PresencePage, Route};
use labels::BarTone;
use slint::{Color, ComponentHandle, SharedString};
use std::cell::Cell;
use view::{BarView, PresenceView, RowAction, Side};

use crate::{
    PBar, PCheckIn, PClash, PGroup, PKeyExample, PResult, PRow, PStatus, PTarget, PWindow,
};

thread_local! {
    /// "Mengerti" closes the key for as long as the app is open (Electron also saves `budgetExplained`).
    static KEY_CLOSED: Cell<bool> = const { Cell::new(false) };
    static WIRED: Cell<bool> = const { Cell::new(false) };
    /// What the page last showed, to draw it again after a choice of its own.
    static LAST: std::cell::RefCell<Option<(World, Lang)>> = const { std::cell::RefCell::new(None) };
}

/// Puts Presensi's words and rows on its page.
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let world = World::of(data);
    let v = view::build(&world, lang, KEY_CLOSED.with(Cell::get));
    put(window, &v, world.now);
    LAST.with(|l| *l.borrow_mut() = Some((world, lang)));
    wire(window);
}

fn colors(color: Option<vm::ColorId>) -> (Color, Color, bool) {
    match color {
        Some(id) => {
            let (light, dark) = course_color(id);
            (light, dark, true)
        }
        None => (Color::default(), Color::default(), false),
    }
}

fn strings(list: &[String]) -> slint::ModelRc<SharedString> {
    model(list.iter().map(|s| s.as_str().into()).collect())
}

pub fn bar(b: Option<&BarView>) -> PBar {
    match b {
        None => PBar::default(),
        Some(b) => PBar {
            shown: true,
            allowed: b.allowed as i32,
            used: b.used as i32,
            over: b.over as i32,
            estimate: b.estimate,
            used_amber: b.used_tone != BarTone::Neutral,
            over_width: b.over_width as f32,
        },
    }
}

fn status_icon(key: &str) -> i32 {
    match key {
        "checkIn" | "window" => 0,
        "lecturer" => 1,
        "needed" => 2,
        "clash" => 3,
        "maybe" => 4,
        "lab" => 5,
        _ => -1,
    }
}

fn group_icon(group: edunex_core::attendance_health::PresenceGroup) -> i32 {
    use edunex_core::attendance_health::PresenceGroup as G;
    match group {
        G::Out => 0,
        G::None => 1,
        G::Edunex => 2,
        G::Spare => 3,
        G::Unknown => 4,
        G::Missed => 5,
        G::Met => 6,
        G::Courses => 7,
    }
}

fn row(r: &view::Row) -> PRow {
    let (light, dark, known) = colors(r.color);
    let mut out = PRow {
        code: r.code.as_str().into(),
        name: r.name.as_str().into(),
        light,
        dark,
        known,
        meta: strings(&r.meta),
        said: r.said.as_str().into(),
        ..PRow::default()
    };
    match &r.side {
        Side::None => {}
        Side::Budget {
            bar: b,
            bold,
            bold_tone,
            own,
            share,
            share_said,
            label,
        } => {
            out.side = 1;
            out.bar = bar(b.as_ref());
            out.bold = bold.as_str().into();
            out.bold_tone = bold_tone.index();
            out.own = own.as_str().into();
            out.share = share.as_str().into();
            out.share_said = share_said.as_str().into();
            out.bar_said = label.as_str().into();
        }
        Side::Text { text, danger } => {
            out.side = 2;
            out.side_text = text.as_str().into();
            out.side_danger = *danger;
        }
    }
    if let Some(line) = &r.line {
        out.has_line = true;
        out.why = line.why.as_str().into();
        out.statuses = model(
            line.statuses
                .iter()
                .map(|s| PStatus {
                    icon: status_icon(s.key),
                    text: s.text.as_str().into(),
                    tone: s.tone.index(),
                })
                .collect(),
        );
        for action in &line.actions {
            match action {
                RowAction::Six { text, url } => {
                    out.six = text.as_str().into();
                    out.six_url = url.as_str().into();
                }
                RowAction::Target { text, said } => {
                    out.target = text.as_str().into();
                    out.target_said = said.as_str().into();
                }
            }
        }
    }
    out
}

fn put(window: &AppWindow, v: &PresenceView, now: f64) {
    let page = window.global::<PresencePage>();
    page.set_title(v.title.as_str().into());
    page.set_loading(v.loading);
    page.set_day_line(v.day_line.as_str().into());
    page.set_now(now as f32);
    page.set_why_prefix(v.why_prefix.as_str().into());
    match &v.targets {
        Some(t) => {
            page.set_targets_label(t.label.as_str().into());
            page.set_targets_value(t.value.as_str().into());
            page.set_targets_title(t.title.as_str().into());
            page.set_targets_hint(t.hint.as_str().into());
            page.set_targets_default_name(t.default_name.as_str().into());
            page.set_targets_default_hint(t.default_hint.as_str().into());
            page.set_targets_default_value(t.default_value.as_str().into());
            page.set_targets_own_tag(t.own_tag.as_str().into());
            page.set_targets(model(
                t.courses
                    .iter()
                    .map(|c| {
                        let (light, dark, _) = colors(c.color);
                        PTarget {
                            code: c.code.as_str().into(),
                            name: c.name.as_str().into(),
                            light,
                            dark,
                            value: c.value.as_str().into(),
                            own: c.own,
                        }
                    })
                    .collect(),
            ));
        }
        None => page.set_targets_label("".into()),
    }
    page.set_key_button(v.key_button.clone().unwrap_or_default().into());
    let note = v.six_note.clone();
    page.set_note_title(
        note.as_ref()
            .map(|n| n.title.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_note_body(
        note.as_ref()
            .map(|n| n.body.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_note_button(
        note.as_ref()
            .map(|n| n.button.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_note_url(note.map(|n| n.url).unwrap_or_default().into());
    page.set_now_label(v.now_label.as_str().into());
    page.set_open_label(v.open_label.as_str().into());
    page.set_check_in_label(v.check_in_label.as_str().into());
    let sign_in = v.sign_in.clone();
    page.set_sign_in_title(
        sign_in
            .as_ref()
            .map(|s| s.title.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_sign_in_why(
        sign_in
            .as_ref()
            .map(|s| s.why.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_sign_in_button(
        sign_in
            .as_ref()
            .map(|s| s.button.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_sign_in_quiet(sign_in.is_some_and(|s| s.quiet));
    page.set_check_ins(model(
        v.check_ins
            .iter()
            .map(|c| PCheckIn {
                title: c.title.as_str().into(),
                line: c.line.as_str().into(),
                button: c.button.as_str().into(),
                said: c.said.as_str().into(),
                url: c.url.as_str().into(),
            })
            .collect(),
    ));
    page.set_windows(model(
        v.windows
            .iter()
            .map(|w| PWindow {
                title: w.title.as_str().into(),
                closes: w.closes.as_str().into(),
                meta: strings(&w.meta),
                why: w.why.as_str().into(),
                button: w.button.as_str().into(),
                primary: w.primary,
                task: w.task.is_some(),
                left: ((w.closes_at - now) / (w.closes_at - w.opens_at).max(1.0)).clamp(0.0, 1.0)
                    as f32,
                soon: w.closes_at - now < 15.0 * 60_000.0,
                left_label: w.left_label.as_str().into(),
                said: w.said.as_str().into(),
                url: w.url.as_str().into(),
                task_id: w
                    .task
                    .map(edunex_core::json::number_to_string)
                    .unwrap_or_default()
                    .into(),
            })
            .collect(),
    ));
    page.set_results(model(
        v.results
            .iter()
            .map(|r| PResult {
                danger: r.danger,
                title: r.title.as_str().into(),
                body: r.body.as_str().into(),
                button: r
                    .button
                    .as_ref()
                    .map(|b| b.0.clone())
                    .unwrap_or_default()
                    .into(),
                url: r
                    .button
                    .as_ref()
                    .map(|b| b.1.clone())
                    .unwrap_or_default()
                    .into(),
            })
            .collect(),
    ));
    page.set_receipt(strings(&v.receipt));
    page.set_clashes(model(
        v.clashes
            .iter()
            .map(|c| PClash {
                title: c.title.as_str().into(),
                answer: c.answer.as_str().into(),
                why: c.why.as_str().into(),
            })
            .collect(),
    ));
    page.set_week_note(
        v.week_note
            .as_ref()
            .map(|w| w.0.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_week_note_why(
        v.week_note
            .as_ref()
            .map(|w| w.1.clone())
            .unwrap_or_default()
            .into(),
    );
    match &v.key {
        Some(k) => {
            page.set_key_title(k.title.as_str().into());
            page.set_key_lead(k.lead.as_str().into());
            page.set_key_got_it(k.got_it.as_str().into());
            page.set_key_examples(model(
                k.examples
                    .iter()
                    .map(|e| PKeyExample {
                        bar: bar(Some(&e.bar)),
                        tone: match e.tone {
                            BarTone::Neutral => 0,
                            BarTone::Warning => 2,
                            BarTone::Danger => 3,
                        },
                        word: e.word.as_str().into(),
                        means: e.means.as_str().into(),
                    })
                    .collect(),
            ));
        }
        None => page.set_key_title("".into()),
    }
    page.set_empty_title(
        v.empty
            .as_ref()
            .map(|e| e.0.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_empty_hint(
        v.empty
            .as_ref()
            .map(|e| e.1.clone())
            .unwrap_or_default()
            .into(),
    );
    page.set_groups(model(
        v.groups
            .iter()
            .map(|g| PGroup {
                icon: group_icon(g.group),
                title: g.title.as_str().into(),
                count: g.rows.len().to_string().into(),
                rows: model(g.rows.iter().map(row).collect()),
            })
            .collect(),
    ));
    match &v.how {
        Some(h) => {
            page.set_how_title(h.title.as_str().into());
            page.set_how_items(strings(&h.items));
            page.set_how_button(
                h.button
                    .as_ref()
                    .map(|b| b.0.clone())
                    .unwrap_or_default()
                    .into(),
            );
            page.set_how_url(
                h.button
                    .as_ref()
                    .map(|b| b.1.clone())
                    .unwrap_or_default()
                    .into(),
            );
        }
        None => page.set_how_title("".into()),
    }
    if let Ok(share) = std::env::var("BAKEOFF_SCROLL")
        && std::env::var("EDUNEX_ROUTE").is_ok_and(|r| r == "presence")
    {
        page.set_scroll_share(share.parse().unwrap_or(0.0));
    }
}

/// The page's callbacks, once: rows go to the course, links would open Edunex or SIX (never a real host here).
fn wire(window: &AppWindow) {
    if WIRED.with(|w| w.replace(true)) {
        return;
    }
    let page = window.global::<PresencePage>();
    {
        let weak = window.as_weak();
        page.on_open_course(move |code| {
            if let Some(w) = weak.upgrade() {
                w.global::<Route>()
                    .invoke_go("course".into(), code, "meetings".into());
            }
        });
    }
    page.on_open_url(|url| eprintln!("presence: would open {url} (no real host here)"));
    {
        let weak = window.as_weak();
        page.on_open_task(move |id| {
            if let Some(w) = weak.upgrade() {
                w.global::<Route>().invoke_go("task".into(), id, "".into());
            }
        });
    }
    page.on_sign_in_six(|| eprintln!("presence: would open SIX's sign-in"));
    {
        let weak = window.as_weak();
        page.on_close_key(move || {
            KEY_CLOSED.with(|k| k.set(true));
            if let Some(w) = weak.upgrade() {
                redraw(&w);
            }
        });
    }
    {
        let weak = window.as_weak();
        page.on_open_key(move || {
            KEY_CLOSED.with(|k| k.set(false));
            if let Some(w) = weak.upgrade() {
                redraw(&w);
            }
        });
    }
}

/// The page again, after a choice of its own (the key opened or closed).
fn redraw(window: &AppWindow) {
    LAST.with(|l| {
        if let Some((world, lang)) = &*l.borrow() {
            let v = view::build(world, *lang, KEY_CLOSED.with(Cell::get));
            put(window, &v, world.now);
        }
    });
}
