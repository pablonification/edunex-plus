//! One module per route (src/core/route.ts), each owning its page global in `ui/screens/<route>.slint`:
//! `show` puts the screen's words and rows on it. A screen child owns its pair of files; this list and
//! `ui/app.slint`'s are the lead's.

pub mod course;
pub mod exam;
pub mod grades;
pub mod home;
pub mod plan;
pub mod presence;
pub mod schedule;
pub mod task;
pub mod tasks;

use crate::AppWindow;
use crate::vm::{self, Lang};

/// Every screen's data, in `lang`. Cheap enough to do for all on every change; a screen that grows heavy
/// can check `Route` and skip itself.
pub fn show_all(window: &AppWindow, data: &vm::Data, lang: Lang) {
    home::show(window, data, lang);
    tasks::show(window, data, lang);
    task::show(window, data, lang);
    exam::show(window, data, lang);
    course::show(window, data, lang);
    schedule::show(window, data, lang);
    presence::show(window, data, lang);
    grades::show(window, data, lang);
    plan::show(window, data, lang);
}
