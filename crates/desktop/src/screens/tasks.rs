//! Tasks: a placeholder until its screen child builds it (Electron's is in src/app/screens/).

use crate::vm::{self, Lang};
use crate::{AppWindow, TasksPage};
use slint::ComponentHandle;

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let _ = data;
    let title = data.shell(lang).nav[1].label.clone();
    window.global::<TasksPage>().set_title(title.into());
}
