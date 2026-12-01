//! Plan: a placeholder until its screen child builds it (Electron's is in src/app/screens/).

use crate::vm::{self, Lang};
use crate::{AppWindow, PlanPage};
use slint::ComponentHandle;

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let _ = data;
    let title = data.shell(lang).nav[5].label.clone();
    window.global::<PlanPage>().set_title(title.into());
}
