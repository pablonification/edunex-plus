//! Jadwal (src/app/screens/schedule.tsx): the week as a timetable and the month as what's unusual in it, worked
//! out in `view` from the datasets and put on `SchedulePage`. Where the Student is (the view, the week, the month)
//! is kept while the app is open, as `useViewChoice` keeps it.

#[cfg(test)]
mod tests;
pub mod view;
pub mod world;

use crate::ui::{course_color, model};
use crate::vm::{self, Lang};
use crate::{
    ActionData, AppWindow, BandData, BlockData, ChipData, DetailsData, FactData, GridDayData,
    MarkData, MonthCellData, MonthLineData, MonthWeekData, NoteData, Route, RowData, SchedulePage,
    WordData,
};
use edunex_core::timetable::{month_grid, shift_day};
use edunex_core::wib::{week_start, wib_day};
use slint::{Color, ComponentHandle};
use std::cell::RefCell;
use view::{
    Action, Block, BlockKind, Chip, Details, Glyph, Jadwal, Note, Place, Target, Tone, View,
};
use world::{Words, World};

thread_local! {
    /// Where the Student is; `EDUNEX_TAB=month` (with `EDUNEX_ROUTE=schedule`, for pictures) starts on the month.
    static PLACE: RefCell<Place> = RefCell::new(Place {
        view: if std::env::var("EDUNEX_TAB").is_ok_and(|t| t == "month") { View::Month } else { View::Week },
        ..Place::default()
    });
    /// What the screen was last shown from, so its own controls can show it again.
    static LAST: RefCell<Option<(World, Lang)>> = const { RefCell::new(None) };
    static WIRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    world::start_route(window);
    let world = World::of(data);
    LAST.with(|l| *l.borrow_mut() = Some((world.clone(), lang)));
    wire(window);
    put(window, &world, lang);
}

fn put(window: &AppWindow, world: &World, lang: Lang) {
    let place = PLACE.with(|p| p.borrow().clone());
    let words = Words::new(lang, world.now);
    let j = view::jadwal(world, &words, &place);
    set(window, &j);
}

fn again(window: &AppWindow) {
    if let Some((world, lang)) = LAST.with(|l| l.borrow().clone()) {
        put(window, &world, lang);
    }
}

fn wire(window: &AppWindow) {
    if WIRED.with(|w| w.replace(true)) {
        return;
    }
    let page = window.global::<SchedulePage>();
    let weak = window.as_weak();
    page.on_view_changed(move |i| {
        PLACE.with(|p| {
            p.borrow_mut().view = if i == 0 { View::Week } else { View::Month };
        });
        if let Some(w) = weak.upgrade() {
            again(&w);
        }
    });
    let weak = window.as_weak();
    page.on_step(move |by| {
        let Some(w) = weak.upgrade() else { return };
        let Some((world, _)) = LAST.with(|l| l.borrow().clone()) else {
            return;
        };
        PLACE.with(|p| step(&mut p.borrow_mut(), world.now, by as i64));
        again(&w);
    });
    let weak = window.as_weak();
    page.on_this_place(move || {
        PLACE.with(|p| {
            let mut p = p.borrow_mut();
            match p.view {
                View::Week => p.week = None,
                View::Month => p.month = None,
            }
        });
        if let Some(w) = weak.upgrade() {
            again(&w);
        }
    });
    let weak = window.as_weak();
    page.on_act(move |target| {
        let Some(w) = weak.upgrade() else { return };
        act(&w, &target);
    });
    page.on_export_clicked(|| {
        eprintln!("schedule: the phone calendar export's dialog isn't built yet");
    });
}

/// A week or a month on (`step` in schedule.tsx).
fn step(place: &mut Place, now: f64, by: i64) {
    let today = wib_day(now);
    match place.view {
        View::Week => {
            let monday = place.week.clone().unwrap_or_else(|| week_start(&today));
            place.week = Some(shift_day(&monday, by * 7));
        }
        View::Month => {
            let this = &today[..7];
            let shown = place.month.clone().unwrap_or_else(|| this.to_string());
            let offset = (shown[..4].parse::<i64>().unwrap_or(0)
                - this[..4].parse::<i64>().unwrap_or(0))
                * 12
                + shown[5..7].parse::<i64>().unwrap_or(0)
                - this[5..7].parse::<i64>().unwrap_or(0);
            place.month = Some(month_grid(now, offset + by).month);
        }
    }
}

fn act(window: &AppWindow, target: &str) {
    let mut parts = target.splitn(4, '|');
    match parts.next() {
        Some("route") => {
            let screen = parts.next().unwrap_or_default();
            let key = parts.next().unwrap_or_default();
            let tab = parts.next().unwrap_or_default();
            window
                .global::<Route>()
                .invoke_go(screen.into(), key.into(), tab.into());
        }
        Some("week") => {
            let day = parts.next().unwrap_or_default().to_string();
            PLACE.with(|p| {
                let mut p = p.borrow_mut();
                p.view = View::Week;
                p.week = Some(week_start(&day));
            });
            again(window);
        }
        // Out of the app (Edunex, SIX, a meeting, a sign-in): never a real host from here.
        _ => eprintln!("schedule: would open {target}"),
    }
}

fn encode(target: &Target) -> String {
    match target {
        Target::Route(screen, key, tab) => format!("route|{screen}|{key}|{tab}"),
        Target::External(url) if url.starts_with("sign-in:") => {
            format!("signin|{}", &url["sign-in:".len()..])
        }
        Target::External(url) => format!("url|{url}"),
        Target::Week(day) => format!("week|{day}"),
    }
}

// ---------------------------------------------------------------- onto the page

fn colors(color: Option<vm::ColorId>) -> (bool, Color, Color) {
    match color {
        Some(id) => {
            let (light, dark) = course_color(id);
            (true, light, dark)
        }
        None => (false, Color::default(), Color::default()),
    }
}

fn glyph(icon: Option<Glyph>) -> i32 {
    icon.map_or(-1, |g| g as i32)
}

fn tone(t: Tone) -> i32 {
    match t {
        Tone::Plain => 0,
        Tone::Muted => 1,
        Tone::Warning => 2,
        Tone::Danger => 3,
        Tone::Success => 4,
        Tone::Faint => 5,
        Tone::Accent => 6,
        Tone::Itb => 7,
    }
}

fn action(a: &Action) -> ActionData {
    ActionData {
        label: a.label.clone().into(),
        primary: a.primary,
        icon: glyph(a.icon),
        onward: a.onward,
        target: encode(&a.target).into(),
    }
}

fn details(d: &Details) -> DetailsData {
    let (has_color, light, dark) = colors(d.color);
    let (has_presence, presence, presence_why, presence_action) = match &d.presence {
        Some((text, why, a)) => (true, text.clone(), why.clone(), action(a)),
        None => (false, String::new(), String::new(), ActionData::default()),
    };
    DetailsData {
        code: d.code.clone().into(),
        has_color,
        light,
        dark,
        kind: d.kind.clone().into(),
        title: d.title.clone().into(),
        period: d.period.clone().into(),
        lead: d.lead.clone().into(),
        facts: model(
            d.facts
                .iter()
                .map(|f| FactData {
                    icon: f.icon as i32,
                    text: f.text.clone().into(),
                    tone: tone(f.tone),
                    strong: f.strong,
                    big: f.big,
                    why: f.why.clone().unwrap_or_default().into(),
                    sub: f.sub.clone().unwrap_or_default().into(),
                })
                .collect(),
        ),
        rows: model(
            d.rows
                .iter()
                .map(|r| {
                    let (has_color, light, dark) = colors(r.color);
                    RowData {
                        time: r.time.clone().into(),
                        icon: glyph(r.icon),
                        icon_tone: tone(r.icon_tone),
                        has_color,
                        light,
                        dark,
                        code: r.code.clone().into(),
                        title: r.title.clone().into(),
                        strong: r.strong,
                        tone: tone(r.tone),
                        sub: r.sub.clone().into(),
                        clash: r.clash.clone().into(),
                    }
                })
                .collect(),
        ),
        has_presence,
        presence: presence.into(),
        presence_why: presence_why.into(),
        presence_action,
        actions: model(d.actions.iter().map(action).collect()),
        said: d.said.clone().into(),
    }
}

/// Collects every panel the screen can open, each piece pointing at its own by index.
#[derive(Default)]
struct Panels(Vec<DetailsData>);

impl Panels {
    fn add(&mut self, d: &Details) -> i32 {
        self.0.push(details(d));
        (self.0.len() - 1) as i32
    }
}

fn block(b: &Block, panels: &mut Panels) -> BlockData {
    let (has_color, light, dark) = colors(b.color);
    BlockData {
        kind: match b.kind {
            BlockKind::Class => 0,
            BlockKind::Exam => 1,
            BlockKind::Meeting => 2,
        },
        from: b.from as f32,
        to: b.to as f32,
        column: b.column as i32,
        columns: b.columns as i32,
        depth: b.depth as i32,
        lines: b.lines as i32,
        has_color,
        light,
        dark,
        stripe_dashed: b.stripe_dashed,
        stripe_faded: b.stripe_faded,
        live: b.live,
        past: b.past,
        uncertain: b.uncertain,
        narrow: b.narrow,
        short: b.short.clone().into(),
        start: b.start.clone().into(),
        end: b.end.clone().into(),
        code: b.code.clone().into(),
        name: b.name.clone().into(),
        room: b.room.clone().into(),
        room_none: b.room_none,
        show_room: b.show_room,
        uncertain_word: b.uncertain_word.clone().into(),
        clash_line: b.clash_line.clone().into(),
        words: model(
            b.words
                .iter()
                .map(|w| WordData {
                    text: w.text.clone().into(),
                    tone: tone(w.tone),
                    strong: w.strong,
                })
                .collect(),
        ),
        icon_moved: b.icon_moved,
        icon_extra: b.icon_extra,
        icon_clash: b.icon_clash,
        online_word: b.online_word.clone().into(),
        online_icon: b.online_icon,
        not_in_six: b.not_in_six.clone().into(),
        join: b
            .join
            .as_ref()
            .map(|a| a.label.clone())
            .unwrap_or_default()
            .into(),
        join_target: b
            .join
            .as_ref()
            .map(|a| encode(&a.target))
            .unwrap_or_default()
            .into(),
        said: b.said.clone().into(),
        details: panels.add(&b.details),
    }
}

fn chip(c: &Chip, panels: &mut Panels) -> ChipData {
    let (has_color, light, dark) = colors(c.color);
    ChipData {
        kind: c.kind,
        time: c.time.clone().into(),
        code: c.code.clone().into(),
        has_color,
        light,
        dark,
        text: c.text.clone().into(),
        said: c.said.clone().into(),
        details: panels.add(&c.details),
    }
}

fn note(n: &Note) -> NoteData {
    NoteData {
        title: n.title.clone().into(),
        body: n.body.clone().into(),
        rows: model(n.rows.iter().map(|r| r.as_str().into()).collect()),
        tone: n.tone,
        has_button: n.button.is_some(),
        button: n.button.as_ref().map(action).unwrap_or_default(),
    }
}

/// Where the week opens: today's now line, else 20 minutes above its first block; the top otherwise.
fn focus(j: &Jadwal) -> f32 {
    let Some(week) = &j.week else { return -1.0 };
    if let Some(now) = week.days.iter().find_map(|d| d.now) {
        return now as f32;
    }
    week.days
        .iter()
        .flat_map(|d| d.blocks.iter().map(|b| b.from))
        .fold(None, |a: Option<f64>, m| Some(a.map_or(m, |a| a.min(m))))
        .map_or(-1.0, |m| (m - 20.0) as f32)
}

fn set(window: &AppWindow, j: &Jadwal) {
    let page = window.global::<SchedulePage>();
    let h = &j.header;
    page.set_title(h.title.clone().into());
    page.set_description(h.description.clone().into());
    page.set_view_label(h.view_label.clone().into());
    page.set_week_label(h.week_label.clone().into());
    page.set_month_label(h.month_label.clone().into());
    page.set_week(h.week);
    page.set_prev(h.prev.clone().into());
    page.set_this(h.this.clone().into());
    page.set_next(h.next.clone().into());
    page.set_current(h.current);
    page.set_export(h.export.clone().into());
    page.set_export_enabled(h.export_enabled);
    page.set_export_why(h.export_why.clone().into());
    page.set_waiting(j.waiting);
    page.set_notes(model(j.notes.iter().map(note).collect()));
    page.set_not_covered(j.not_covered.clone().into());
    let mut panels = Panels::default();
    if let Some(week) = &j.week {
        page.set_from(week.from as f32);
        page.set_to(week.to as f32);
        page.set_marks(model(
            week.marks
                .iter()
                .map(|(minute, label)| MarkData {
                    minute: *minute as f32,
                    label: label.clone().into(),
                })
                .collect(),
        ));
        page.set_lane_label(week.lane_label.clone().into());
        page.set_has_lane(week.has_lane);
        let wide: Vec<bool> = week.days.iter().map(|d| d.wide).collect();
        let count = |range: std::ops::Range<usize>, w: bool| {
            wide[range].iter().filter(|x| **x == w).count() as i32
        };
        page.set_bands(model(
            week.bands
                .iter()
                .map(|b| BandData {
                    row: b.row as i32,
                    wide_before: count(0..b.from, true),
                    slim_before: count(0..b.from, false),
                    wide_in: count(b.from..b.to + 1, true),
                    slim_in: count(b.from..b.to + 1, false),
                    name: b.name.clone().into(),
                    span: b.span.clone().into(),
                    uncertain: b.uncertain.clone().into(),
                    said: b.said.clone().into(),
                })
                .collect(),
        ));
        page.set_band_rows(week.band_rows as i32);
        page.set_wide_count(count(0..wide.len(), true));
        page.set_slim_count(count(0..wide.len(), false));
        let days = week
            .days
            .iter()
            .map(|d| GridDayData {
                key: d.key.clone().into(),
                said: d.said.clone().into(),
                weekday: d.weekday.clone().into(),
                date: d.date.clone().into(),
                today: d.today,
                wide: d.wide,
                tone: d.tone,
                note: d.note.clone().into(),
                has_unread: d.unread.is_some(),
                unread: d
                    .unread
                    .as_ref()
                    .map(|c| chip(c, &mut panels))
                    .unwrap_or_default(),
                lane: model(d.lane.iter().map(|c| chip(c, &mut panels)).collect()),
                blocks: model(d.blocks.iter().map(|b| block(b, &mut panels)).collect()),
                has_now: d.now.is_some(),
                now: d.now.unwrap_or(0.0) as f32,
            })
            .collect();
        page.set_days(model(days));
    }
    page.set_focus_minute(focus(j));
    if let Some(month) = &j.month {
        page.set_weekdays(model(
            month.weekdays.iter().map(|w| w.as_str().into()).collect(),
        ));
        let weeks = month
            .cells
            .chunks(7)
            .map(|week| MonthWeekData {
                cells: model(
                    week.iter()
                        .map(|c| MonthCellData {
                            day: c.day.clone().into(),
                            number: c.number.clone().into(),
                            in_month: c.in_month,
                            today: c.today,
                            period: c.period,
                            named: c.named.clone().into(),
                            lines: model(
                                c.lines
                                    .iter()
                                    .map(|l| MonthLineData {
                                        icon: glyph(l.icon),
                                        tag: l.tag.clone().into(),
                                        text: l.text.clone().into(),
                                        full: l.full.clone().into(),
                                        tone: tone(l.tone),
                                        strong: l.strong,
                                    })
                                    .collect(),
                            ),
                            more: c.more.clone().into(),
                            routine: c.routine.clone().into(),
                            clash_quiet: c.clash_quiet,
                            clash_loud: c.clash_loud.clone().into(),
                            said: c.said.clone().into(),
                            details: panels.add(&c.details),
                        })
                        .collect(),
                ),
            })
            .collect();
        page.set_month_weeks(model(weeks));
    }
    page.set_details(model(panels.0));
}
