//! Helpers every screen uses to turn view models into the window's types: colors, icons, models, tones.

use crate::StatusData;
use crate::vm::{self, Icon, Tone};
use slint::{Color, Image, ModelRc, VecModel};

/// The ten course colors, light and dark (`--course-<id>` in src/app/styles.css).
pub fn course_color(id: &str) -> (Color, Color) {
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

pub fn icon(icon: Icon) -> Image {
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

pub fn filled(i: Icon) -> Image {
    match i {
        Icon::Home => {
            Image::load_from_svg_data(include_bytes!("../icons/home-fill.svg")).expect("SVG")
        }
        other => icon(other),
    }
}

pub fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

pub fn tone(t: Tone) -> i32 {
    match t {
        Tone::Plain => 0,
        Tone::Muted => 1,
        Tone::Warning => 2,
        Tone::Danger => 3,
        Tone::Success => 4,
    }
}

pub fn statuses(list: &[vm::Status]) -> ModelRc<StatusData> {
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
