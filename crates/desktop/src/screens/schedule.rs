//! Jadwal (src/app/screens/schedule.tsx): a placeholder until the week and month views land.

pub mod world;

use crate::vm::{self, Lang};
use crate::{AppWindow, SchedulePage};
use slint::ComponentHandle;

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    world::start_route(window);
    let title = data.shell(lang).nav[2].label.clone();
    window.global::<SchedulePage>().set_title(title.into());
}
