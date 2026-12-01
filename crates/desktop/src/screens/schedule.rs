//! Schedule: a placeholder until its screen child builds it (Electron's is in src/app/screens/).

use crate::vm::{self, Lang};
use crate::{AppWindow, SchedulePage};
use slint::ComponentHandle;

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let _ = data;
    let title = data.shell(lang).nav[2].label.clone();
    window.global::<SchedulePage>().set_title(title.into());
}
