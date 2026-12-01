//! The UI bake-off's GPUI slice: Edunex Plus's shell and Beranda on the demo's snapshot (docs/adr/0019).
//! Run: `cargo run -p bakeoff-gpui` (Ctrl+Shift+T light/dark, Ctrl+Shift+L id/en, Ctrl+Shift+S sign-in,
//! Ctrl+Shift+P the PDF). Measurement hooks: see `script.rs`.

mod launcher;
mod script;
mod vm;

use std::borrow::Cow;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui_kit::prelude::*;
use gpui_kit::*;
use vm::{Icon, Lang, Pip, Screen, Tone};

// ---------------------------------------------------------------- tokens

/// src/app/styles.css's tokens, for one theme (docs/design-system.md, Color).
#[derive(Clone, Copy)]
struct Tokens {
    dark: bool,
    canvas: Hsla,
    sidebar: Hsla,
    surface: Hsla,
    raised: Hsla,
    edge: Hsla,
    line: Hsla,
    hover: Hsla,
    selected: Hsla,
    sunken: Hsla,
    fg: Hsla,
    muted: Hsla,
    faint: Hsla,
    accent: Hsla,
    accent_hover: Hsla,
    accent_fg: Hsla,
    on_accent: Hsla,
    focus: Hsla,
    warning_bg: Hsla,
    warning_fg: Hsla,
    danger_fg: Hsla,
    success_fg: Hsla,
    info_bg: Hsla,
    info_fg: Hsla,
    neutral_bg: Hsla,
    neutral_fg: Hsla,
    live: Hsla,
    meter_track: Hsla,
    meter_warning: Hsla,
    pip_ring: Hsla,
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}

impl Tokens {
    fn new(dark: bool) -> Tokens {
        let pick = |light: u32, dark_value: u32| hex(if dark { dark_value } else { light });
        Tokens {
            dark,
            canvas: pick(0xffffff, 0x161618),
            sidebar: pick(0xf5f5f7, 0x1b1b1e),
            surface: pick(0xffffff, 0x1c1c1f),
            raised: pick(0xffffff, 0x1f1f23),
            edge: pick(0xe4e4e9, 0x2a2a2f),
            line: pick(0xededf0, 0x26262b),
            hover: pick(0xf1f1f4, 0x222226),
            // rgb(0 0 0 / 0.055) and rgb(255 255 255 / 0.07).
            selected: if dark {
                rgba(0xffffff12).into()
            } else {
                rgba(0x0000000e).into()
            },
            sunken: pick(0xf7f7f9, 0x19191c),
            fg: pick(0x1d1d1f, 0xececef),
            muted: pick(0x5b5b61, 0xa8a8b0),
            faint: pick(0x68686e, 0x97979d),
            accent: hex(0x2f6feb),
            accent_hover: pick(0x2763d8, 0x2a66df),
            accent_fg: pick(0x2862d6, 0x7aa2ff),
            on_accent: hex(0xffffff),
            focus: pick(0x2f6feb, 0x6f9bff),
            warning_bg: pick(0xfdf2d6, 0x382d10),
            warning_fg: pick(0x855000, 0xf2c862),
            danger_fg: pick(0xb42318, 0xff9c8f),
            success_fg: pick(0x166240, 0x80e0a9),
            info_bg: pick(0xe6eefe, 0x1b2742),
            info_fg: pick(0x2a58b8, 0x9ab8ff),
            neutral_bg: pick(0xf0f0f2, 0x27272b),
            neutral_fg: pick(0x4f4f56, 0xbdbdc5),
            live: pick(0x22a35a, 0x2fbf6c),
            meter_track: pick(0xececef, 0x2c2c30),
            meter_warning: pick(0xb26b00, 0xf2c862),
            pip_ring: pick(0x7a7a80, 0x77777d),
        }
    }

    fn tone(&self, tone: Tone) -> Hsla {
        match tone {
            Tone::Plain => self.fg,
            Tone::Muted => self.muted,
            Tone::Warning => self.warning_fg,
            Tone::Danger => self.danger_fg,
            Tone::Success => self.success_fg,
        }
    }

    /// A course's identity color in this theme (`--course-<id>`).
    fn course(&self, id: &str) -> Hsla {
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
        hex(if self.dark { dark } else { light })
    }
}

// Type sizes (size / line) from docs/design-system.md.
const MICRO: f32 = 11.;
const CAPTION: f32 = 12.;
const SMALL: f32 = 13.;
const BODY: f32 = 14.;
const LEAD: f32 = 15.;
const TITLE: f32 = 16.;
const HEADING: f32 = 20.;
const DISPLAY: f32 = 28.;

const fn line(size: f32) -> f32 {
    match size as u32 {
        11 => 14.,
        12 => 16.,
        13 => 18.,
        14 => 20.,
        15 => 22.,
        16 => 22.,
        20 => 26.,
        _ => 34.,
    }
}

/// The design system's semibold (600). CSS falls back to the font's Bold when it has no 600 (DejaVu Sans here,
/// like most Linux system fonts), and so does Slint; GPUI falls back to Regular, so the slice asks for Bold.
const SEMIBOLD: FontWeight = FontWeight::BOLD;

/// The desktop's own sans-serif, as Electron and Slint draw text. GPUI's ".SystemUIFont" is IBM Plex Sans on
/// Linux (Zed's bundled font), which isn't installed here: it falls back to a face without bold.
fn system_font() -> SharedString {
    std::process::Command::new("fc-match")
        .args(["-f", "%{family[0]}", "sans-serif"])
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .filter(|family| !family.is_empty())
        .unwrap_or_else(|| "sans-serif".into())
        .into()
}

/// --duration-quick with --ease-out: cubic-bezier(0.16, 1, 0.3, 1).
const QUICK: Duration = Duration::from_millis(150);

fn ease_out(t: f32) -> f32 {
    cubic_bezier(0.16, 1.0, 0.3, 1.0, t)
}

/// CSS's cubic-bezier timing function: solve x(s) = t for s, then return y(s).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let curve = |a: f32, b: f32, s: f32| {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if curve(x1, x2, mid) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    curve(y1, y2, (lo + hi) / 2.0)
}

// ---------------------------------------------------------------- assets

struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let bytes: Option<&'static [u8]> = match path {
            "images/edunex-plus.png" => Some(include_bytes!("../images/edunex-plus.png")),
            "images/edunex.png" => Some(include_bytes!("../images/edunex.png")),
            "images/six.png" => Some(include_bytes!("../images/six.png")),
            "icons/home.svg" => Some(include_bytes!("../icons/home.svg")),
            "icons/home-fill.svg" => Some(include_bytes!("../icons/home-fill.svg")),
            "icons/list-checks.svg" => Some(include_bytes!("../icons/list-checks.svg")),
            "icons/calendar.svg" => Some(include_bytes!("../icons/calendar.svg")),
            "icons/hand.svg" => Some(include_bytes!("../icons/hand.svg")),
            "icons/hand-16.svg" => Some(include_bytes!("../icons/hand-16.svg")),
            "icons/graduation-cap.svg" => Some(include_bytes!("../icons/graduation-cap.svg")),
            "icons/book-open.svg" => Some(include_bytes!("../icons/book-open.svg")),
            "icons/palette.svg" => Some(include_bytes!("../icons/palette.svg")),
            "icons/settings.svg" => Some(include_bytes!("../icons/settings.svg")),
            "icons/search.svg" => Some(include_bytes!("../icons/search.svg")),
            "icons/bell.svg" => Some(include_bytes!("../icons/bell.svg")),
            "icons/map-pin.svg" => Some(include_bytes!("../icons/map-pin.svg")),
            "icons/calendar-clock.svg" => Some(include_bytes!("../icons/calendar-clock.svg")),
            "icons/alarm.svg" => Some(include_bytes!("../icons/alarm.svg")),
            "icons/video.svg" => Some(include_bytes!("../icons/video.svg")),
            "icons/file-text.svg" => Some(include_bytes!("../icons/file-text.svg")),
            "icons/arrow-up-right.svg" => Some(include_bytes!("../icons/arrow-up-right.svg")),
            "icons/alert-triangle.svg" => Some(include_bytes!("../icons/alert-triangle.svg")),
            "icons/target.svg" => Some(include_bytes!("../icons/target.svg")),
            "icons/overlap.svg" => Some(include_bytes!("../icons/overlap.svg")),
            _ => None,
        };
        match bytes {
            Some(bytes) => Ok(Some(Cow::Borrowed(bytes))),
            // gpui-component's own icons.
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

fn icon_path(icon: Icon) -> SharedString {
    format!("icons/{}.svg", icon.file()).into()
}

fn icon(path: impl Into<SharedString>, size: f32, color: Hsla) -> Svg {
    svg()
        .path(path.into())
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

// ---------------------------------------------------------------- the window

struct Bakeoff {
    font: SharedString,
    data: Rc<vm::Data>,
    lang: Lang,
    tokens: Tokens,
    shell: vm::Shell,
    beranda: vm::Beranda,
    selected: usize,
    /// Where the sidebar's highlight glides from, and how many glides so far (each one a new animation).
    glide_from: usize,
    glides: usize,
    scroll: ScrollHandle,
    status_open: bool,
    focus: FocusHandle,
    /// A scripted run waits while a webview window is open.
    webview_open: Arc<AtomicBool>,
}

impl Bakeoff {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let data = Rc::new(vm::Data::load());
        let (dark, english, scroll) = script::start();
        let lang = if english { Lang::En } else { Lang::Id };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // Where it starts (script.rs): scrolled, and Tab pressed n times through GPUI's own key dispatch.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            if scroll > 0.0 {
                let _ = this.update(cx, |view, cx| view.scroll_to(scroll, cx));
            }
            for _ in 0..script::tabs() {
                let _ = cx.update(|window, cx| {
                    window.dispatch_keystroke(Keystroke::parse("tab").expect("a keystroke"), cx);
                });
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
        })
        .detach();
        Bakeoff {
            font: system_font(),
            shell: data.shell(lang),
            beranda: data.beranda(lang),
            data,
            lang,
            tokens: Tokens::new(dark),
            selected: 0,
            glide_from: 0,
            glides: 0,
            scroll: ScrollHandle::new(),
            status_open: false,
            focus,
            webview_open: Arc::new(AtomicBool::new(false)),
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= vm::SCREENS.len() || index == self.selected {
            return;
        }
        self.glide_from = self.selected;
        self.selected = index;
        self.glides += 1;
        // A new screen starts at its top.
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.tokens = Tokens::new(!self.tokens.dark);
        cx.notify();
    }

    fn toggle_language(&mut self, cx: &mut Context<Self>) {
        self.lang = if self.lang == Lang::Id {
            Lang::En
        } else {
            Lang::Id
        };
        self.shell = self.data.shell(self.lang);
        self.beranda = self.data.beranda(self.lang);
        cx.notify();
    }

    fn scroll_to(&mut self, share: f32, cx: &mut Context<Self>) {
        let max = self.scroll.max_offset().y;
        self.scroll.set_offset(point(px(0.), -max * share));
        cx.notify();
    }

    fn open_window(&self, kind: launcher::Kind, scripted: bool) {
        let close_after = scripted.then_some(script::WEBVIEW_OPEN);
        let open = self.webview_open.clone();
        open.store(true, Ordering::SeqCst);
        let opened = Instant::now();
        let flag = open.clone();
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
                flag.store(false, Ordering::SeqCst);
            }
        });
        if let Err(error) = result {
            eprintln!("webview {kind:?}: couldn't start ({error})");
            open.store(false, Ordering::SeqCst);
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let m = keys.modifiers;
        if m.control && !m.shift && !m.alt {
            if let Ok(n) = keys.key.parse::<usize>()
                && (1..=6).contains(&n)
            {
                self.select(n - 1, cx);
                cx.stop_propagation();
            }
        } else if m.control && m.shift {
            match keys.key.as_str() {
                "t" | "T" => self.toggle_theme(cx),
                "l" | "L" => self.toggle_language(cx),
                "s" | "S" => self.open_window(launcher::Kind::SignIn, false),
                "p" | "P" => self.open_window(launcher::Kind::Pdf, false),
                _ => return,
            }
            cx.stop_propagation();
        } else if keys.key == "escape" && self.status_open {
            self.status_open = false;
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    /// Plays `script::steps()`, then quits.
    fn run_script(window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let started = Instant::now();
            for (wait, step) in script::steps() {
                cx.background_executor().timer(wait).await;
                // A webview window open: wait until its processes are gone.
                loop {
                    let open = this
                        .update(cx, |view, _| view.webview_open.load(Ordering::SeqCst))
                        .unwrap_or(false);
                    if !open {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                }
                let done = this
                    .update(cx, |view, cx| match step {
                        script::Step::Select(screen) => {
                            let i = vm::SCREENS.iter().position(|s| *s == screen).unwrap_or(0);
                            view.select(i, cx);
                            false
                        }
                        script::Step::Scroll(share) => {
                            view.scroll_to(share, cx);
                            false
                        }
                        script::Step::Theme => {
                            view.toggle_theme(cx);
                            false
                        }
                        script::Step::Language => {
                            view.toggle_language(cx);
                            false
                        }
                        script::Step::Pdf => {
                            view.open_window(launcher::Kind::Pdf, true);
                            false
                        }
                        script::Step::SignIn => {
                            view.open_window(launcher::Kind::SignIn, true);
                            false
                        }
                        script::Step::Exit => true,
                    })
                    .unwrap_or(true);
                if done {
                    eprintln!("script done in {:.1}s", started.elapsed().as_secs_f64());
                    let _ = cx.update(|_, cx| cx.quit());
                    return;
                }
            }
        })
        .detach();
    }
}

/// A button the keyboard reaches (Tab), presses (Enter, Space) and a screen reader names.
fn pressable(
    id: impl Into<ElementId>,
    said: impl Into<SharedString>,
    t: &Tokens,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let on_press = Rc::new(on_press);
    let on_key = on_press.clone();
    let focus = t.focus;
    // The focus ring: a 2px border in --focus, there all the time in no color so focus moves nothing. (A spread
    // shadow would fill a control that has no background of its own.)
    div()
        .id(id.into())
        .border_2()
        .border_color(transparent_black())
        .focusable()
        .tab_stop(true)
        .role(Role::Button)
        .aria_label(said.into())
        .cursor_pointer()
        .focus_visible(move |s| s.border_color(focus))
        .on_click(move |_, window, cx| on_press(window, cx))
        .on_key_down(move |event: &KeyDownEvent, window, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space")
                && !event.keystroke.modifiers.modified()
            {
                on_key(window, cx);
                cx.stop_propagation();
            }
        })
}

fn text_line(text: impl Into<SharedString>, size: f32, color: Hsla) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(line(size)))
        .text_color(color)
        .child(text.into())
}

fn separator(t: &Tokens) -> Div {
    text_line("·", SMALL, t.faint)
}

fn dot(color: Hsla) -> Div {
    div().size(px(8.)).flex_shrink_0().rounded(px(2.)).bg(color)
}

fn statuses(list: &[vm::Status], size: f32, t: &Tokens) -> Div {
    let mut row = div().flex().items_center().gap(px(6.));
    for (i, s) in list.iter().enumerate() {
        if i > 0 {
            row = row.child(separator(t));
        }
        let color = t.tone(s.tone);
        let mut item = div().flex().items_center().gap(px(4.));
        if let Some(i) = s.icon {
            let path = if i == Icon::Hand {
                "icons/hand-16.svg".into()
            } else {
                icon_path(i)
            };
            item = item.child(icon(path, 14., color));
        }
        let mut words = text_line(s.text.clone(), size, color);
        if s.explained {
            // A status with a reason behind it is underlined with dots.
            words = words.border_b_1().border_dashed().border_color(t.faint);
        }
        row = row.child(item.child(words));
    }
    row
}

impl Bakeoff {
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        let shell = &self.shell;
        let from = self.glide_from as f32 * 36.;
        let to = self.selected as f32 * 36.;
        let mut nav = div()
            .id("nav")
            .role(Role::List)
            .aria_label(shell.menu_label.clone())
            .relative()
            .h(px(vm::SCREENS.len() as f32 * 36. - 2.))
            // The selection's highlight glides to the pick (the bake-off's transition: --duration-quick, --ease-out).
            .child(
                div()
                    .absolute()
                    .left(px(12.))
                    .right(px(12.))
                    .h(px(34.))
                    .top(px(to))
                    .rounded(px(8.))
                    .bg(t.selected)
                    .with_animation(
                        ("glide", self.glides),
                        Animation::new(QUICK).with_easing(ease_out),
                        move |el, delta| el.top(px(from + (to - from) * delta)),
                    ),
            );
        for (i, item) in shell.nav.iter().enumerate() {
            let active = i == self.selected;
            let label = match &item.badge {
                Some(badge) => format!("{} {}{}", item.label, badge.text, badge.said),
                None => item.label.clone(),
            };
            let this = cx.entity().downgrade();
            let mut row = pressable(("nav", i), label, &t, move |_, cx| {
                let _ = this.update(cx, |view, cx| view.select(i, cx));
            })
            .absolute()
            .top(px(i as f32 * 36.))
            .left(px(12.))
            .right(px(12.))
            .h(px(34.))
            .px(px(10.))
            .flex()
            .items_center()
            .gap(px(10.))
            .rounded(px(8.))
            .aria_description(format!("Ctrl+{}", i + 1))
            .aria_selected(active)
            .child(icon(
                if active && item.icon == Icon::Home {
                    "icons/home-fill.svg".into()
                } else {
                    icon_path(item.icon)
                },
                17.,
                if active { t.accent_fg } else { t.muted },
            ))
            .child(
                text_line(item.label.clone(), BODY, t.fg)
                    .flex_1()
                    .truncate()
                    .font_weight(if active { SEMIBOLD } else { FontWeight::MEDIUM }),
            );
            if !active {
                row = row.hover(move |s| s.bg(t.hover));
            }
            if let Some(badge) = &item.badge {
                let (bg, fg) = if badge.warning {
                    (t.warning_bg, t.warning_fg)
                } else {
                    (t.neutral_bg, t.neutral_fg)
                };
                let mut pill = div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .h(px(18.))
                    .px(px(6.))
                    .rounded(px(9.))
                    .bg(bg);
                if badge.warning {
                    pill = pill.child(icon("icons/alert-triangle.svg", 10., fg));
                }
                row = row.child(
                    pill.child(text_line(badge.text.clone(), MICRO, fg).font_weight(SEMIBOLD)),
                );
            }
            nav = nav.child(row);
        }

        let mut courses = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(12.))
            .pt(px(24.))
            .flex_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .pl(px(10.))
                    .pr(px(4.))
                    .pb(px(4.))
                    .child(
                        text_line(shell.courses_label.clone(), CAPTION, t.faint)
                            .font_weight(SEMIBOLD)
                            .flex_1(),
                    )
                    .child(
                        pressable(
                            "course-colors",
                            shell.course_colors_label.clone(),
                            &t,
                            |_, _| {},
                        )
                        .size(px(24.))
                        .rounded(px(4.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("icons/palette.svg", 14., t.faint)),
                    ),
            );
        for course in &shell.courses {
            courses = courses.child(
                pressable(
                    SharedString::from(format!("course-{}", course.code)),
                    format!("{}, {}", course.code, course.name),
                    &t,
                    |_, _| {},
                )
                .h(px(34.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .hover(move |s| s.bg(t.hover))
                .child(dot(t.course(course.color)))
                .child(text_line(course.code.clone(), BODY, t.fg).font_weight(FontWeight::MEDIUM))
                .child(
                    text_line(course.name.clone(), SMALL, t.muted)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                ),
            );
        }

        div()
            .w(px(248.))
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(t.sidebar)
            .border_r_1()
            .border_color(t.line)
            .child(
                div()
                    .h(px(52.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .pl(px(20.))
                    .child(img("images/edunex-plus.png").size(px(20.)))
                    .child(text_line("Edunex Plus", BODY, t.fg).font_weight(SEMIBOLD)),
            )
            .child(nav)
            .child(courses)
            .child(
                div().border_t_1().border_color(t.line).p(px(8.)).child(
                    pressable(
                        "account",
                        format!("{}, {}", shell.account_name, shell.settings_label),
                        &t,
                        |_, _| {},
                    )
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .hover(move |s| s.bg(t.hover))
                    .child(
                        div()
                            .size(px(28.))
                            .flex_shrink_0()
                            .rounded_full()
                            .bg(t.info_bg)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                text_line(shell.account_initials.clone(), MICRO, t.info_fg)
                                    .font_weight(FontWeight::BOLD),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                text_line(shell.account_name.clone(), SMALL, t.fg)
                                    .font_weight(SEMIBOLD)
                                    .truncate(),
                            )
                            .child(text_line(shell.settings_label.clone(), CAPTION, t.faint)),
                    )
                    .child(icon("icons/settings.svg", 16., t.faint)),
                ),
            )
    }

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        let shell = &self.shell;
        let this = cx.entity().downgrade();
        let kbd = |key: &'static str| {
            div()
                .h(px(18.))
                .px(px(4.))
                .rounded(px(4.))
                .border_1()
                .border_color(t.edge)
                .bg(t.sunken)
                .flex()
                .items_center()
                .child(text_line(key, MICRO, t.muted))
        };
        div()
            .h(px(52.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(4.))
            .px(px(20.))
            .border_b_1()
            .border_color(t.line)
            .child(
                pressable("search", shell.search_label.clone(), &t, |_, _| {})
                    .w(px(208.))
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(10.))
                    .pr(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(t.edge)
                    .bg(t.surface)
                    .hover(move |s| s.bg(t.hover))
                    .child(icon("icons/search.svg", 14., t.muted))
                    .child(text_line(shell.search_label.clone(), SMALL, t.muted).flex_1())
                    .child(div().flex().gap(px(2.)).child(kbd("Ctrl")).child(kbd("K"))),
            )
            .child(
                pressable("alerts", shell.alerts_label.clone(), &t, |_, _| {})
                    .size(px(32.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover(move |s| s.bg(t.hover))
                    .child(icon("icons/bell.svg", 16., t.muted)),
            )
            .child(
                pressable(
                    "status",
                    format!("{}: {}", shell.status_title, shell.status_text),
                    &t,
                    move |_, cx| {
                        let _ = this.update(cx, |view, cx| {
                            view.status_open = !view.status_open;
                            cx.notify();
                        });
                    },
                )
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .hover(move |s| s.bg(t.hover))
                .child(div().size(px(8.)).rounded_full().bg(if shell.status_live {
                    t.live
                } else {
                    t.faint
                }))
                .child(
                    text_line(shell.status_text.clone(), SMALL, t.muted)
                        .font_weight(FontWeight::MEDIUM),
                ),
            )
    }

    /// The data status panel: each source in words, and the bake-off's own two ways into a webview window.
    fn status_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        let shell = &self.shell;
        let mut panel = div()
            .id("status-panel")
            .role(Role::Group)
            .aria_label(shell.status_title.clone())
            .w(px(340.))
            .p(px(6.))
            .rounded(px(12.))
            .border_1()
            .border_color(t.edge)
            .bg(t.raised)
            .shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.15),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }])
            .on_mouse_down_out(cx.listener(|view, _, _, cx| {
                view.status_open = false;
                cx.notify();
            }))
            .child(
                text_line(shell.status_title.clone(), CAPTION, t.faint)
                    .font_weight(SEMIBOLD)
                    .px(px(10.))
                    .pt(px(8.))
                    .pb(px(6.)),
            );
        for (i, source) in shell.sources.iter().enumerate() {
            let this = cx.entity().downgrade();
            panel = panel.child(
                div()
                    .id(("source", i))
                    .role(Role::ListItem)
                    .aria_label(format!(
                        "{}, {}. {}",
                        source.name, source.state, source.updated
                    ))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .p(px(10.))
                    .child(
                        div()
                            .relative()
                            .size(px(32.))
                            .flex_shrink_0()
                            .child(
                                img(if source.source == vm::Source::Six {
                                    "images/six.png"
                                } else {
                                    "images/edunex.png"
                                })
                                .size(px(32.))
                                .rounded(px(8.)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left(px(22.))
                                    .top(px(22.))
                                    .size(px(14.))
                                    .rounded_full()
                                    .bg(t.raised)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(div().size(px(8.)).rounded_full().bg(if source.live {
                                        t.live
                                    } else {
                                        t.faint
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.))
                                    .child(
                                        text_line(source.name.clone(), BODY, t.fg)
                                            .font_weight(FontWeight::MEDIUM),
                                    )
                                    .child(separator(&t))
                                    .child(text_line(source.state.clone(), BODY, t.muted)),
                            )
                            .child(text_line(source.updated.clone(), SMALL, t.muted)),
                    )
                    .child(button(
                        ("sign-in", i),
                        &source.sign_in,
                        None,
                        false,
                        &t,
                        move |_, cx| {
                            let _ = this.update(cx, |view, _| {
                                view.open_window(launcher::Kind::SignIn, false)
                            });
                        },
                    )),
            );
        }
        let this = cx.entity().downgrade();
        panel.child(div().h(px(1.)).bg(t.line)).child(
            div().p(px(6.)).flex().child(
                button(
                    "pdf",
                    &shell.pdf_label,
                    Some("icons/file-text.svg"),
                    false,
                    &t,
                    move |_, cx| {
                        let _ =
                            this.update(cx, |view, _| view.open_window(launcher::Kind::Pdf, false));
                    },
                )
                .flex_1(),
            ),
        )
    }

    fn beranda(&self) -> impl IntoElement {
        let t = self.tokens;
        let b = &self.beranda;
        let mut page = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(1040.))
            .mx_auto()
            .px(px(40.))
            .pt(px(32.))
            .pb(px(96.));

        // The greeting: a quiet line, not a title.
        let mut header = div().flex().items_center().gap(px(12.)).pb(px(20.)).child(
            div()
                .id("greeting")
                .role(Role::Heading)
                .aria_label(b.greeting.clone())
                .child(text_line(b.greeting.clone(), LEAD, t.fg).font_weight(SEMIBOLD)),
        );
        if let Some(exam) = &b.exam_week {
            header = header.child(
                pressable(
                    "exam-week",
                    format!("{exam}. {}", b.exam_week_said.clone().unwrap_or_default()),
                    &t,
                    |_, _| {},
                )
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded(px(4.))
                .child(icon("icons/calendar-clock.svg", 14., t.faint))
                .child(text_line(exam.clone(), SMALL, t.muted)),
            );
        }
        page = page.child(header);

        if let Some(card) = &b.now {
            page = page.child(self.now_card(card, &b.now_label));
        }

        // The day on the left; what needs you and what changed beside it.
        let mut left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(section_title(&b.today_title, None, &t));
        let mut list = div()
            .id("today")
            .role(Role::List)
            .aria_label(b.today_title.clone())
            .flex()
            .flex_col()
            .pt(px(4.));
        for (i, row) in b.today.iter().enumerate() {
            list = list.child(day_row(("today", i), row, i > 0, &t));
        }
        left = left.child(list);
        if !b.tomorrow.is_empty() {
            left = left.child(
                text_line(b.tomorrow_title.clone(), SMALL, t.muted)
                    .font_weight(SEMIBOLD)
                    .pt(px(24.)),
            );
            for (i, row) in b.tomorrow.iter().enumerate() {
                left = left.child(day_row(("tomorrow", i), row, false, &t));
            }
        }

        let mut needs = div()
            .id("needs")
            .role(Role::List)
            .aria_label(b.needs_title.clone())
            .flex()
            .flex_col()
            .pt(px(12.))
            .pb(px(40.));
        for (i, need) in b.needs.iter().enumerate() {
            needs = needs.child(
                div()
                    .id(("need", i))
                    .role(Role::ListItem)
                    .aria_label(format!(
                        "{}, {}, {}",
                        need.title,
                        need.meta.join(" · "),
                        need.when
                    ))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(text_line(need.title.clone(), BODY, t.fg).truncate())
                            .child(text_line(need.meta.join(" · "), SMALL, t.muted)),
                    )
                    .child(text_line(need.when.clone(), CAPTION, t.muted))
                    .child(
                        pressable(("snooze", i), need.snooze.clone(), &t, |_, _| {})
                            .size(px(32.))
                            .rounded(px(8.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(t.hover))
                            .child(icon("icons/alarm.svg", 16., t.muted)),
                    ),
            );
        }
        let mut changes = div()
            .id("changes")
            .role(Role::List)
            .aria_label(b.changes_title.clone())
            .flex()
            .flex_col()
            .pt(px(12.));
        if let Some(empty) = &b.changes_empty {
            changes = changes.child(text_line(empty.clone(), BODY, t.muted));
        }
        for (i, change) in b.changes.iter().enumerate() {
            changes = changes.child(
                div()
                    .id(("change", i))
                    .role(Role::ListItem)
                    .aria_label(format!(
                        "{} · {}, {}",
                        change.kind, change.code, change.when
                    ))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(10.))
                    .child(
                        div()
                            .relative()
                            .size(px(16.))
                            .child(icon("icons/file-text.svg", 16., t.faint))
                            .child(
                                div()
                                    .absolute()
                                    .left(px(10.))
                                    .top(px(10.))
                                    .size(px(8.))
                                    .rounded(px(2.))
                                    .border_2()
                                    .border_color(t.surface)
                                    .bg(t.course(change.color)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(text_line(change.kind.clone(), BODY, t.fg))
                            .child(separator(&t))
                            .child(text_line(change.code.clone(), BODY, t.fg)),
                    )
                    .child(text_line(change.when.clone(), CAPTION, t.faint)),
            );
        }
        let right = div()
            .flex()
            .flex_col()
            .w(relative(0.45))
            .flex_shrink_0()
            .child(section_title(
                &b.needs_title,
                (!b.needs.is_empty()).then(|| b.needs.len().to_string()),
                &t,
            ))
            .child(needs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(section_title(&b.changes_title, None, &t).flex_1())
                    .child(
                        pressable("changes-all", b.changes_all.clone(), &t, |_, _| {})
                            .rounded(px(4.))
                            .child(
                                text_line(b.changes_all.clone(), SMALL, t.accent_fg)
                                    .font_weight(FontWeight::MEDIUM),
                            ),
                    ),
            )
            .child(changes);
        // 1.1fr and 1fr, as the grid in home.tsx.
        page = page.child(
            div()
                .flex()
                .items_start()
                .gap(px(48.))
                .pt(px(40.))
                .child(left)
                .child(right),
        );

        // The term's courses, each with its absences left.
        let mut courses = div()
            .id("courses")
            .role(Role::List)
            .aria_label(b.courses_title.clone())
            .flex()
            .flex_col();
        for (i, course) in b.courses.iter().enumerate() {
            let mut bar = div().flex().items_center().gap(px(3.));
            let wide = if course.pips.len() > 2 { 31. } else { 47. };
            for (j, pip) in course.pips.iter().enumerate() {
                if *pip == Pip::Over && (j == 0 || course.pips[j - 1] != Pip::Over) {
                    bar = bar.child(div().w(px(2.)).h(px(14.)).bg(t.fg));
                }
                let segment = div().w(px(wide)).h(px(8.)).rounded(px(2.));
                bar = bar.child(match pip {
                    Pip::Used => segment.bg(if course.full {
                        t.meter_warning
                    } else {
                        t.muted
                    }),
                    Pip::Left => segment.border_1().border_color(t.pip_ring),
                    Pip::Over => segment.bg(t.danger_fg),
                });
            }
            let mut row = div()
                .id(("course-row", i))
                .role(Role::ListItem)
                .aria_label(format!("{} {}. {}", course.code, course.name, course.said))
                .h(px(41.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(dot(t.course(course.color)))
                .child(text_line(course.code.clone(), BODY, t.fg).font_weight(SEMIBOLD))
                .child(
                    text_line(course.name.clone(), BODY, t.fg)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
                )
                .child(bar)
                .child(
                    text_line(course.word.clone(), SMALL, t.tone(course.tone))
                        .font_weight(SEMIBOLD)
                        .w(px(120.)),
                );
            if i > 0 {
                row = row.border_t_1().border_color(t.line);
            }
            courses = courses.child(row);
        }
        page.child(
            div()
                .flex()
                .items_end()
                .pt(px(40.))
                .pb(px(12.))
                .child(
                    section_title(&b.courses_title, Some(b.courses.len().to_string()), &t).flex_1(),
                )
                .child(text_line(b.budget_label.clone(), CAPTION, t.faint).w(px(230.))),
        )
        .child(courses)
    }

    fn now_card(&self, card: &vm::NowCard, now_label: &str) -> impl IntoElement {
        let t = self.tokens;
        let mut meta = div().flex().items_center().gap(px(6.)).pt(px(2.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(dot(t.course(card.color)))
                .child(text_line(card.code.clone(), BODY, t.fg).font_weight(SEMIBOLD)),
        );
        if let Some(room) = &card.room {
            meta = meta.child(separator(&t)).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(icon("icons/map-pin.svg", 14., t.muted))
                    .child(text_line(room.clone(), BODY, t.muted)),
            );
        }
        if !card.statuses.is_empty() {
            meta = meta
                .child(separator(&t))
                .child(statuses(&card.statuses, BODY, &t));
        }
        let mut eyebrow = div().flex().items_center().gap(px(8.));
        if card.live {
            eyebrow = eyebrow.child(div().size(px(8.)).rounded_full().bg(t.live));
        }
        eyebrow = eyebrow.child(
            text_line(
                card.eyebrow.clone(),
                SMALL,
                if card.live { t.success_fg } else { t.muted },
            )
            .font_weight(SEMIBOLD),
        );

        let mut steps = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(20.))
            .py(px(12.))
            .border_t_1()
            .border_color(t.line)
            .bg(t.sunken);
        for (i, step) in card.steps.iter().enumerate() {
            let mut row = div()
                .id(("step", i))
                .role(Role::Group)
                .aria_label(format!("{}, {}", step.label, step.status))
                .flex()
                .items_center()
                .gap(px(8.))
                .min_h(px(32.))
                .child(
                    img(if step.source == vm::Source::Six {
                        "images/six.png"
                    } else {
                        "images/edunex.png"
                    })
                    .size(px(16.))
                    .rounded(px(4.)),
                )
                .child(text_line(step.label.clone(), BODY, t.fg).font_weight(SEMIBOLD))
                .child(separator(&t))
                .child(text_line(step.status.clone(), BODY, t.muted));
            if let Some(left) = step.left {
                row = row.child(
                    div()
                        .w(px(80.))
                        .h(px(6.))
                        .rounded(px(3.))
                        .bg(t.meter_track)
                        .child(
                            div()
                                .h_full()
                                .w(px(80. * left))
                                .rounded(px(3.))
                                .bg(t.accent),
                        ),
                );
            }
            row = row.child(div().flex_1()).child(
                button(
                    ("step-button", i),
                    &step.button,
                    Some("icons/arrow-up-right.svg"),
                    step.primary,
                    &t,
                    move |_, _| {
                        eprintln!("step {i}: would open Edunex or SIX (no real host in the slice)")
                    },
                )
                .aria_label(step.button_label.clone()),
            );
            steps = steps.child(row);
        }

        div()
            .id("now")
            .role(Role::Group)
            .aria_label(format!("{now_label}: {}", card.title))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(t.edge)
            .bg(t.raised)
            .overflow_hidden()
            .shadow(vec![BoxShadow {
                color: if t.dark {
                    hsla(0., 0., 0., 0.25)
                } else {
                    hsla(0., 0., 0., 0.05)
                },
                offset: point(px(0.), px(2.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .px(px(20.))
                    .py(px(16.))
                    .child(
                        div()
                            .w(px(72.))
                            .pr(px(16.))
                            .border_r_1()
                            .border_color(t.line)
                            .flex()
                            .flex_col()
                            .items_end()
                            .flex_shrink_0()
                            .child(text_line(card.start.clone(), TITLE, t.fg).font_weight(SEMIBOLD))
                            .child(text_line(card.end.clone(), SMALL, t.muted)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(eyebrow)
                            .child(
                                text_line(card.title.clone(), HEADING, t.fg)
                                    .font_weight(SEMIBOLD)
                                    .truncate(),
                            )
                            .child(meta),
                    ),
            )
            .when(!card.steps.is_empty(), |el| el.child(steps))
    }

    fn other_screen(&self) -> impl IntoElement {
        let t = self.tokens;
        let title = self
            .shell
            .nav
            .get(self.selected)
            .map(|n| n.label.clone())
            .unwrap_or_default();
        div()
            .w_full()
            .max_w(px(1040.))
            .mx_auto()
            .px(px(40.))
            .pt(px(32.))
            .child(
                div()
                    .id("screen-title")
                    .role(Role::Heading)
                    .aria_label(title.clone())
                    .child(text_line(title, DISPLAY, t.fg).font_weight(SEMIBOLD)),
            )
    }
}

fn section_title(text: &str, count: Option<String>, t: &Tokens) -> Div {
    let mut row = div()
        .flex()
        .items_end()
        .gap(px(6.))
        .child(text_line(text.to_string(), TITLE, t.fg).font_weight(SEMIBOLD));
    if let Some(count) = count {
        row = row.child(text_line(count, TITLE, t.faint).font_weight(FontWeight::MEDIUM));
    }
    row
}

fn button(
    id: impl Into<ElementId>,
    text: &str,
    icon_path: Option<&'static str>,
    primary: bool,
    t: &Tokens,
    on_press: impl Fn(&mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (bg, hover, fg) = if primary {
        (t.accent, t.accent_hover, t.on_accent)
    } else {
        (t.surface, t.hover, t.fg)
    };
    let mut el = pressable(id, text.to_string(), t, on_press)
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(8.))
        .bg(bg)
        .hover(move |s| s.bg(hover));
    if !primary {
        // Its edge is the ring's border, in --edge until focused.
        el = el.border_1().border_color(t.edge);
    }
    if let Some(path) = icon_path {
        el = el.child(icon(path, 14., fg));
    }
    el.child(
        text_line(text.to_string(), SMALL, fg)
            .font_weight(SEMIBOLD)
            .whitespace_nowrap(),
    )
}

fn day_row(
    id: impl Into<ElementId>,
    row: &vm::DayRow,
    hairline: bool,
    t: &Tokens,
) -> Stateful<Div> {
    let words: Vec<&str> = row.statuses.iter().map(|s| s.text.as_str()).collect();
    let said = vm::row_label(&[
        &format!("{}–{}", row.start, row.end),
        &row.title,
        &row.code,
        row.room.as_deref().unwrap_or(""),
        &words.join(", "),
        row.note.as_deref().unwrap_or(""),
    ]);
    let mut meta = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(dot(t.course(row.color)))
        .child(text_line(row.code.clone(), SMALL, t.muted));
    if let Some(room) = &row.room {
        meta = meta
            .child(separator(t))
            .child(text_line(room.clone(), SMALL, t.muted));
    }
    let mut what = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            text_line(row.title.clone(), BODY, t.fg)
                .font_weight(FontWeight::MEDIUM)
                .truncate(),
        )
        .child(meta);
    if !row.statuses.is_empty() {
        what = what.child(statuses(&row.statuses, SMALL, t).pt(px(2.)));
    }
    if let Some(note) = &row.note {
        what = what.child(text_line(note.clone(), SMALL, t.muted));
    }
    let mut el = div()
        .id(id.into())
        .role(Role::ListItem)
        .aria_label(said)
        .flex()
        .gap(px(16.))
        .py(px(14.))
        .child(
            div()
                .w(px(48.))
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(text_line(row.start.clone(), BODY, t.fg).font_weight(SEMIBOLD))
                .child(text_line(row.end.clone(), SMALL, t.muted)),
        )
        .child(what);
    if let Some(join) = &row.join {
        el = el
            .child(
                pressable(
                    SharedString::from(format!("join-{}", row.code)),
                    join.clone(),
                    t,
                    |_, _| {},
                )
                .size(px(32.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .child(icon("icons/video.svg", 16., t.muted)),
            )
            .child(div().w(px(40.)));
    }
    if hairline {
        el = el.border_t_1().border_color(t.line);
    }
    el
}

impl Render for Bakeoff {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The frame starts here (the view is drawn again); the probe at the end of the tree marks its paint's end.
        script::FRAMES.lock().expect("frames").begin();
        let t = self.tokens;
        window.set_window_title(if self.lang == Lang::Id {
            "Edunex Plus (GPUI)"
        } else {
            "Edunex Plus (GPUI, English)"
        });
        let content = if vm::SCREENS[self.selected] == Screen::Home {
            self.beranda().into_any_element()
        } else {
            self.other_screen().into_any_element()
        };
        let mut root = div()
            .id("app")
            .role(Role::Application)
            .aria_label("Edunex Plus")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .size_full()
            .flex()
            .bg(t.canvas)
            .text_color(t.fg)
            .font_family(self.font.clone())
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.top_bar(cx))
                    .child(
                        div()
                            .id("page")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .child(content),
                    ),
            );
        if self.status_open {
            root = root.child(
                deferred(
                    div()
                        .absolute()
                        .top(px(58.))
                        .right(px(20.))
                        .child(self.status_panel(cx)),
                )
                .with_priority(1),
            );
        }
        root.child(
            canvas(
                |_, _, _| {},
                |_, _, _, _| script::FRAMES.lock().expect("frames").end(),
            )
            .absolute()
            .size_0(),
        )
    }
}

fn main() {
    if script::frame_log() {
        // GPUI's own per-frame "frame duration" (draw + present) too, on stderr.
        // SAFETY: set before any thread starts.
        unsafe { std::env::set_var("ZED_MEASUREMENTS", "1") };
    }
    let app = gpui_kit::application().with_assets(Assets);
    app.run(move |cx| {
        gpui_kit::init(cx);
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1280.), px(800.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Edunex Plus (GPUI)".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Bakeoff::new(window, cx))
        })
        .expect("a window");
        if script::scripted() {
            let _ = cx.update_window(handle, |_, window, cx| {
                view.update(cx, |_, cx| Bakeoff::run_script(window, cx))
            });
        }
        if let Some(path) = script::screenshot_path() {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(2500))
                    .await;
                screenshot(&path, bounds);
                cx.update(|cx| cx.quit());
            })
            .detach();
        }
        cx.on_app_quit(|_| async {
            launcher::close_all();
            eprintln!("{}", script::FRAMES.lock().expect("frames").summary());
        })
        .detach();
    });
}

/// GPUI can't read back its own window, so the X server takes the picture (ffmpeg's x11grab; under Xvfb, or X11).
fn screenshot(path: &str, bounds: Bounds<Pixels>) {
    let Ok(display) = std::env::var("DISPLAY") else {
        eprintln!("screenshot: needs X11 (DISPLAY); GPUI has no way to read its own window back");
        return;
    };
    let w = f32::from(bounds.size.width) as u32;
    let h = f32::from(bounds.size.height) as u32;
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "x11grab",
            "-video_size",
            &format!("{w}x{h}"),
            "-i",
            &format!("{display}+0,0"),
            "-frames:v",
            "1",
            path,
        ])
        .status();
    eprintln!(
        "screenshot {path}: {}",
        if status.is_ok_and(|s| s.success()) {
            "written"
        } else {
            "failed (ffmpeg with x11grab needed)"
        }
    );
}
