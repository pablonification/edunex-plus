//! The UI bake-off's Slint slice: Edunex Plus's shell and Beranda on the demo's snapshot (docs/adr/0019).
//! Run: `cargo run -p edunex-desktop` (Ctrl+Shift+T light/dark, Ctrl+Shift+L id/en, Ctrl+Shift+S sign-in,
//! Ctrl+Shift+P the PDF). Measurement hooks: see `script.rs`.

mod launcher;
mod script;
mod vm;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{Color, ComponentHandle, Image, ModelRc, VecModel};
use vm::{Icon, Lang, Pip, Tone};

slint::include_modules!();

/// The ten course colors, light and dark (`--course-<id>` in src/app/styles.css).
fn course_color(id: &str) -> (Color, Color) {
    let (light, dark) = match id {
        "cyan" => (0x028dab, 0x06bfe7),
        "indigo" => (0x6e46fb, 0x8370ff),
        "berry" => (0xa80165, 0xd44d8e),
        "blue" => (0x015f98, 0x3c8bc8),
        "orchid" => (0xbe49d8, 0xeb95ff),
        "magenta" => (0xb10ca6, 0xdc4ece),
        "purple" => (0x8500c2, 0xa551dd),
        "pink" => (0xd6459b, 0xff7ac3),
        "plum" => (0x843e8b, 0xac69b2),
        _ => (0x8d61bf, 0xb381ed),
    };
    (
        Color::from_argb_encoded(0xff00_0000 | light),
        Color::from_argb_encoded(0xff00_0000 | dark),
    )
}

fn icon(icon: Icon) -> Image {
    let svg: &[u8] = match icon {
        Icon::Home => include_bytes!("../icons/home.svg"),
        Icon::ListChecks => include_bytes!("../icons/list-checks.svg"),
        Icon::Calendar => include_bytes!("../icons/calendar.svg"),
        Icon::Hand => include_bytes!("../icons/hand.svg"),
        Icon::GraduationCap => include_bytes!("../icons/graduation-cap.svg"),
        Icon::BookOpen => include_bytes!("../icons/book-open.svg"),
        Icon::Palette => include_bytes!("../icons/palette.svg"),
        Icon::Settings => include_bytes!("../icons/settings.svg"),
        Icon::Search => include_bytes!("../icons/search.svg"),
        Icon::Bell => include_bytes!("../icons/bell.svg"),
        Icon::MapPin => include_bytes!("../icons/map-pin.svg"),
        Icon::CalendarClock => include_bytes!("../icons/calendar-clock.svg"),
        Icon::Alarm => include_bytes!("../icons/alarm.svg"),
        Icon::Video => include_bytes!("../icons/video.svg"),
        Icon::FileText => include_bytes!("../icons/file-text.svg"),
        Icon::ArrowUpRight => include_bytes!("../icons/arrow-up-right.svg"),
        Icon::AlertTriangle => include_bytes!("../icons/alert-triangle.svg"),
        Icon::Target => include_bytes!("../icons/target.svg"),
        // Status lines use the 16 px hand.
        Icon::Overlap => include_bytes!("../icons/overlap.svg"),
    };
    Image::load_from_svg_data(svg).expect("the icon is SVG")
}

fn filled(i: Icon) -> Image {
    match i {
        Icon::Home => {
            Image::load_from_svg_data(include_bytes!("../icons/home-fill.svg")).expect("SVG")
        }
        other => icon(other),
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn tone(t: Tone) -> i32 {
    match t {
        Tone::Plain => 0,
        Tone::Muted => 1,
        Tone::Warning => 2,
        Tone::Danger => 3,
        Tone::Success => 4,
    }
}

fn statuses(list: &[vm::Status]) -> ModelRc<StatusData> {
    model(
        list.iter()
            .map(|s| StatusData {
                text: s.text.clone().into(),
                tone: tone(s.tone),
                icon: s
                    .icon
                    .map(|i| {
                        if i == Icon::Hand {
                            Image::load_from_svg_data(include_bytes!("../icons/hand-16.svg"))
                                .expect("SVG")
                        } else {
                            icon(i)
                        }
                    })
                    .unwrap_or_default(),
                has_icon: s.icon.is_some(),
                explained: s.explained,
            })
            .collect(),
    )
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

/// Puts the view model's words and rows on the window, in `lang`.
fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let shell = data.shell(lang);
    window.set_nav(model(
        shell
            .nav
            .iter()
            .map(|n| NavData {
                label: n.label.clone().into(),
                icon: icon(n.icon),
                icon_on: filled(n.icon),
                badge: n
                    .badge
                    .as_ref()
                    .map(|b| b.text.clone())
                    .unwrap_or_default()
                    .into(),
                warning: n.badge.as_ref().is_some_and(|b| b.warning),
                said: n
                    .badge
                    .as_ref()
                    .map(|b| b.said.clone())
                    .unwrap_or_default()
                    .into(),
            })
            .collect(),
    ));
    window.set_menu_label(shell.menu_label.into());
    window.set_courses_label(shell.courses_label.into());
    window.set_course_colors_label(shell.course_colors_label.into());
    window.set_courses(model(
        shell
            .courses
            .iter()
            .map(|c| {
                let (light, dark) = course_color(c.color);
                CourseData {
                    code: c.code.clone().into(),
                    name: c.name.clone().into(),
                    light,
                    dark,
                }
            })
            .collect(),
    ));
    window.set_account_name(shell.account_name.into());
    window.set_account_initials(shell.account_initials.into());
    window.set_settings_label(shell.settings_label.into());
    window.set_search_label(shell.search_label.into());
    window.set_alerts_label(shell.alerts_label.into());
    window.set_status_title(shell.status_title.into());
    window.set_status_text(shell.status_text.into());
    window.set_status_live(shell.status_live);
    window.set_pdf_label(shell.pdf_label.into());
    window.set_sources(model(
        shell
            .sources
            .iter()
            .map(|s| SourceData {
                six: s.source == vm::Source::Six,
                name: s.name.clone().into(),
                state: s.state.clone().into(),
                live: s.live,
                updated: s.updated.clone().into(),
                sign_in: s.sign_in.clone().into(),
            })
            .collect(),
    ));

    let b = data.beranda(lang);
    window.set_greeting(b.greeting.into());
    window.set_exam_week(b.exam_week.unwrap_or_default().into());
    window.set_exam_week_said(b.exam_week_said.unwrap_or_default().into());
    window.set_now_label(b.now_label.into());
    window.set_now(match &b.now {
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
    window.set_today_title(b.today_title.into());
    window.set_today(model(b.today.iter().map(day).collect()));
    window.set_tomorrow_title(b.tomorrow_title.into());
    window.set_tomorrow(model(b.tomorrow.iter().map(day).collect()));
    window.set_needs_title(b.needs_title.into());
    window.set_needs(model(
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
    window.set_changes_title(b.changes_title.into());
    window.set_changes_all(b.changes_all.into());
    window.set_changes(model(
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
    window.set_changes_empty(b.changes_empty.unwrap_or_default().into());
    window.set_courses_title(b.courses_title.into());
    window.set_budget_label(b.budget_label.into());
    window.set_course_rows(model(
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

thread_local! {
    /// A scripted run waits here while a webview window is open.
    static WEBVIEW_OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Opens a webview window; in a scripted run it closes itself, and the script goes on once its processes are gone.
fn open_window(kind: launcher::Kind, scripted: bool) {
    let close_after = scripted.then_some(script::WEBVIEW_OPEN);
    let opened = Instant::now();
    WEBVIEW_OPEN.with(|open| open.set(true));
    let result = launcher::open(kind, close_after, move |news| match news {
        launcher::News::Children(pids) => eprintln!("webview {kind:?}: web processes {pids:?}"),
        launcher::News::SignedIn => eprintln!("webview {kind:?}: signed in (pretend token)"),
        launcher::News::Closed { leftover } => {
            eprintln!(
                "webview {kind:?}: closed after {:.1}s, web processes left: {}",
                opened.elapsed().as_secs_f64(),
                if leftover.is_empty() {
                    "none".to_string()
                } else {
                    format!("{leftover:?}")
                }
            );
            let _ = slint::invoke_from_event_loop(|| WEBVIEW_OPEN.with(|open| open.set(false)));
        }
    });
    if let Err(error) = result {
        eprintln!("webview {kind:?}: couldn't start ({error})");
        WEBVIEW_OPEN.with(|open| open.set(false));
    }
}

fn main() -> Result<(), slint::PlatformError> {
    let window = AppWindow::new()?;
    let data = Rc::new(vm::Data::load());
    let (dark, english, scroll) = script::start();
    let lang = Rc::new(Cell::new(if english { Lang::En } else { Lang::Id }));
    show(&window, &data, lang.get());
    window.global::<Theme>().set_dark(dark);
    let tab_timer = slint::Timer::default();
    if script::tabs() > 0 {
        let weak = window.as_weak();
        tab_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(500),
            move || {
                if let Some(w) = weak.upgrade() {
                    for _ in 0..script::tabs() {
                        let tab: slint::SharedString = slint::platform::Key::Tab.into();
                        w.window()
                            .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                                text: tab.clone(),
                            });
                        w.window()
                            .dispatch_event(slint::platform::WindowEvent::KeyReleased {
                                text: tab,
                            });
                    }
                }
            },
        );
    }
    let scroll_timer = slint::Timer::default();
    if scroll > 0.0 {
        let weak = window.as_weak();
        scroll_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(300),
            move || {
                if let Some(w) = weak.upgrade() {
                    w.invoke_scroll_to(scroll);
                }
            },
        );
    }

    let scripted = script::scripted();
    let screens = vm::SCREENS;
    {
        let weak = window.as_weak();
        window.on_navigate(move |i| {
            if let Some(w) = weak.upgrade()
                && (0..screens.len() as i32).contains(&i)
            {
                w.set_selected(i);
            }
        });
    }
    {
        let weak = window.as_weak();
        window.on_toggle_theme(move || {
            if let Some(w) = weak.upgrade() {
                let theme = w.global::<Theme>();
                theme.set_dark(!theme.get_dark());
            }
        });
    }
    {
        let weak = window.as_weak();
        let data = data.clone();
        let lang = lang.clone();
        window.on_toggle_language(move || {
            if let Some(w) = weak.upgrade() {
                lang.set(if lang.get() == Lang::Id {
                    Lang::En
                } else {
                    Lang::Id
                });
                show(&w, &data, lang.get());
            }
        });
    }
    window.on_sign_in(move |_| open_window(launcher::Kind::SignIn, false));
    window.on_open_pdf(move || open_window(launcher::Kind::Pdf, false));
    window.on_step_clicked(|i| {
        eprintln!("step {i}: would open Edunex or SIX (no real host in the slice)")
    });

    // Frame times: Slint calls back around each frame it renders (FemtoVG / OpenGL).
    window
        .window()
        .set_rendering_notifier(|state, _| match state {
            slint::RenderingState::BeforeRendering => {
                script::FRAMES.lock().expect("frames").begin()
            }
            slint::RenderingState::AfterRendering => script::FRAMES.lock().expect("frames").end(),
            _ => {}
        })
        .ok();

    // --screenshot: once the window has drawn, a picture of it, then quit.
    let shot_timer = slint::Timer::default();
    if let Some(path) = script::screenshot_path() {
        let weak = window.as_weak();
        shot_timer.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(1500),
            move || {
                if let Some(w) = weak.upgrade() {
                    match w.window().take_snapshot() {
                        Ok(buffer) => {
                            let ok = script::write_png(
                                &path,
                                buffer.width(),
                                buffer.height(),
                                buffer.as_bytes(),
                            );
                            eprintln!(
                                "screenshot {path}: {}",
                                if ok.is_ok() { "written" } else { "failed" }
                            );
                        }
                        Err(error) => eprintln!("screenshot: {error}"),
                    }
                }
                let _ = slint::quit_event_loop();
            },
        );
    }

    // BAKEOFF_SCRIPT=1: the scripted sequence.
    let script_timer = slint::Timer::default();
    if scripted {
        let steps = script::steps();
        let at = Rc::new(Cell::new(0usize));
        let due = Rc::new(Cell::new(Instant::now() + steps[0].0));
        let started = Instant::now();
        let weak = window.as_weak();
        let steps = Rc::new(RefCell::new(steps));
        script_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(4),
            move || {
                let Some(w) = weak.upgrade() else { return };
                if WEBVIEW_OPEN.with(Cell::get) || Instant::now() < due.get() {
                    return;
                }
                let steps = steps.borrow();
                let Some(&(_, step)) = steps.get(at.get()) else {
                    return;
                };
                match step {
                    script::Step::Select(screen) => {
                        let i = screens.iter().position(|s| *s == screen).unwrap_or(0) as i32;
                        w.invoke_navigate(i);
                    }
                    script::Step::Scroll(share) => w.invoke_scroll_to(share),
                    script::Step::Theme => w.invoke_toggle_theme(),
                    script::Step::Language => w.invoke_toggle_language(),
                    script::Step::Pdf | script::Step::SignIn => {
                        let kind = if step == script::Step::Pdf {
                            launcher::Kind::Pdf
                        } else {
                            launcher::Kind::SignIn
                        };
                        // The next step waits for the window to be gone.
                        open_window(kind, true);
                    }
                    script::Step::Exit => {
                        eprintln!("script done in {:.1}s", started.elapsed().as_secs_f64());
                        let _ = slint::quit_event_loop();
                        return;
                    }
                }
                at.set(at.get() + 1);
                if let Some(&(wait, _)) = steps.get(at.get()) {
                    due.set(Instant::now() + wait);
                }
            },
        );
    }

    window.run()?;
    launcher::close_all();
    let summary = script::FRAMES.lock().expect("frames").summary();
    if script::frame_log() || scripted {
        eprintln!("{summary}");
    }
    Ok(())
}
