//! Edunex Plus's native window (docs/adr/0019), drawing what the engine has saved and then what it reads
//! (`edunex_desktop::data`). Run: `cargo run -p edunex-desktop` (`-- --demo`, or `EDUNEX_DEMO=1`: the demo's
//! data, no network). Ctrl+Shift+T light/dark, Ctrl+Shift+L id/en, Ctrl+Shift+S sign-in, Ctrl+Shift+P the
//! PDF. Measurement hooks: see `script.rs`.

mod route;
mod screens;
mod script;
mod shell;
mod ui;
mod vm;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use edunex_desktop::data::{DataLayer, Options};
use edunex_desktop::launcher;
use edunex_desktop::notify;
use edunex_desktop::os;
use slint::ComponentHandle;
use ui::{course_color, filled, icon, model};
use vm::Lang;

slint::include_modules!();

/// Puts the shell's words (sidebar, top bar, data status) on the window, in `lang`; then the screens'.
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
    window.set_settings_label(shell.settings_label.into());
    screens::show_all(window, data, lang);
    shell::show(window, data, lang);
}

/// Draws a snapshot the engine published, on the window's thread.
type Apply = Box<dyn Fn(edunex_desktop::data::Snapshot)>;

thread_local! {
    /// A scripted run waits here while a webview window is open.
    static WEBVIEW_OPEN: Cell<bool> = const { Cell::new(false) };
    /// Draws a snapshot the engine published (set once the window is up).
    static APPLY: RefCell<Option<Apply>> = const { RefCell::new(None) };
    /// The tray icon (os::tray), and what a link into the app does (os::deeplink).
    static TRAY: RefCell<Option<os::tray::Tray>> = const { RefCell::new(None) };
    static OPEN_LINK: RefCell<Option<OpenLink>> = const { RefCell::new(None) };
}

/// Shows the window on a link's route.
type OpenLink = Box<dyn Fn(os::deeplink::Link)>;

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
        _ => {}
    });
    if let Err(error) = result {
        eprintln!("webview {kind:?}: couldn't start ({error})");
        WEBVIEW_OPEN.with(|open| open.set(false));
    }
}

fn main() -> Result<(), slint::PlatformError> {
    // Before the window (src/os/app.rs): the Electron app's data carried over, one copy at a time, the OS side.
    let demo = std::env::args().any(|a| a == "--demo")
        || std::env::var("EDUNEX_DEMO").is_ok_and(|v| v == "1");
    let measured = script::scripted() || script::screenshot_path().is_some();
    let started = os::app::start(demo, measured, |link| {
        let _ = slint::invoke_from_event_loop(move || {
            OPEN_LINK.with(|open| {
                if let (Some(open), Some(link)) = (&*open.borrow(), link.clone()) {
                    open(link)
                }
            })
        });
    });
    if started.told {
        return Ok(());
    }
    let window = AppWindow::new()?;
    // Saved data first: the engine loads what this computer kept and the window draws it before anything
    // is read. Every change after that arrives here on the window's thread.
    let data: Rc<RefCell<vm::Data>> = Rc::new(RefCell::new(vm::Data::load()));
    let (dark, english, scroll) = script::start();
    let lang = Rc::new(Cell::new(if english { Lang::En } else { Lang::Id }));
    let layer = {
        let weak = window.as_weak();
        let data = data.clone();
        let lang = lang.clone();
        APPLY.with(|apply| {
            *apply.borrow_mut() = Some(Box::new(move |snapshot| {
                if let Some(w) = weak.upgrade() {
                    os::app::snapshot_changed(&snapshot);
                    let menu = os::app::menu_for(&snapshot, lang.get() == Lang::En);
                    TRAY.with(|tray| tray.borrow().as_ref().map(|t| t.show(&menu)));
                    *data.borrow_mut() = vm::Data::from_snapshot(snapshot);
                    show(&w, &data.borrow(), lang.get());
                }
            }))
        });
        let deliver = std::sync::Arc::new(|snapshot: edunex_desktop::data::Snapshot| {
            let _ = slint::invoke_from_event_loop(move || {
                APPLY.with(|apply| {
                    if let Some(apply) = &*apply.borrow() {
                        apply(snapshot);
                    }
                })
            });
        });
        DataLayer::start(Options::from_env(notify::system()), deliver)
    };
    match &layer {
        Ok(layer) => *data.borrow_mut() = vm::Data::from_snapshot(layer.snapshot()),
        Err(error) => eprintln!("data: couldn't start ({error}); showing the demo's"),
    }
    show(&window, &data.borrow(), lang.get());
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
                    w.global::<HomePage>().set_scroll_share(scroll);
                }
            },
        );
    }

    let scripted = script::scripted();
    let screens = vm::SCREENS;
    {
        let data = data.clone();
        let lang = lang.clone();
        route::wire(&window, move |w| {
            screens::show_all(w, &data.borrow(), lang.get());
            shell::render(w);
        });
    }
    {
        let weak = window.as_weak();
        window.on_navigate(move |i| {
            if let Some(w) = weak.upgrade()
                && let Some(route) = route::of_place(i as usize)
            {
                w.global::<Route>()
                    .invoke_go(route.into(), "".into(), "".into());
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
                show(&w, &data.borrow(), lang.get());
            }
        });
    }

    {
        let weak = window.as_weak();
        window.on_open_course(move |code| {
            if let Some(w) = weak.upgrade() {
                w.global::<Route>()
                    .invoke_go("course".into(), code, "".into());
            }
        });
    }
    // The shell acts through the engine; Settings' language and theme redraw everything at once.
    {
        let data = data.clone();
        let lang = lang.clone();
        let (engine, wiring, demo) = match &layer {
            Ok(layer) => (
                Some(layer.engine().clone()),
                layer.wiring().cloned(),
                layer.is_demo(),
            ),
            Err(_) => (None, None, true),
        };
        shell::attach(&window, engine, wiring, demo, move |w, new_lang, dark| {
            if let Some(dark) = dark {
                w.global::<Theme>().set_dark(dark);
            }
            if let Some(new_lang) = new_lang {
                lang.set(new_lang);
                show(w, &data.borrow(), new_lang);
            }
        });
    }
    window.on_sign_in(move |_| open_window(launcher::Kind::SignIn, false));
    // The tray, and links into the app (a second launch, a notification): the window, on the route.
    {
        let weak = window.as_weak();
        OPEN_LINK.with(|open| {
            *open.borrow_mut() = Some(Box::new(move |link: os::deeplink::Link| {
                if let Some(w) = weak.upgrade() {
                    let _ = w.show();
                    w.global::<Route>().invoke_go(
                        link.route.into(),
                        link.key.into(),
                        link.tab.into(),
                    );
                }
            }))
        });
        if !measured {
            let (show, go, quit) = (window.as_weak(), window.as_weak(), window.as_weak());
            let tray = os::app::tray(os::app::Hooks {
                show: Box::new(move || {
                    if let Some(w) = show.upgrade() {
                        let _ = w.show();
                    }
                }),
                go: Box::new(move |link| {
                    if go.upgrade().is_some() {
                        OPEN_LINK.with(|open| open.borrow().as_ref().map(|o| o(link)));
                    }
                }),
                settings: Box::new(|| {
                    eprintln!("tray: would open Settings (no Settings screen yet)")
                }),
                refresh: Box::new(|| {
                    eprintln!("tray: would refresh now (DataLayer::engine().refresh(None))")
                }),
                quit: Box::new(move || {
                    if let Some(w) = quit.upgrade() {
                        let _ = w.hide();
                    }
                    let _ = slint::quit_event_loop();
                }),
            });
            if let (Some(tray), Ok(layer)) = (&tray, &layer) {
                tray.show(&os::app::menu_for(
                    &layer.snapshot(),
                    lang.get() == Lang::En,
                ));
            }
            TRAY.with(|t| *t.borrow_mut() = tray);
        }
        if let Some(link) = started.link.clone() {
            OPEN_LINK.with(|open| open.borrow().as_ref().map(|o| o(link)));
        }
        if !demo && !measured {
            os::app::update_in_background(env!("CARGO_PKG_VERSION"));
        }
    }
    window.on_open_pdf(move || open_window(launcher::Kind::Pdf, false));
    window.global::<HomePage>().on_step_clicked(|i| {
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
                    script::Step::Scroll(share) => w.global::<HomePage>().set_scroll_share(share),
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

    // With the tray, closing the window keeps the app running (as Electron); Quit in the tray ends it.
    if TRAY.with(|t| t.borrow().is_some()) {
        if !started.hidden {
            window.show()?;
        }
        slint::run_event_loop_until_quit()?;
    } else {
        window.run()?;
    }
    os::app::install_on_quit();
    drop(started.primary);
    if let Ok(layer) = &layer {
        layer.stop();
    }
    launcher::close_all();
    let summary = script::FRAMES.lock().expect("frames").summary();
    if script::frame_log() || scripted {
        eprintln!("{summary}");
    }
    Ok(())
}
