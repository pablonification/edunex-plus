//! Grades: a placeholder until its screen child builds it (Electron's is in src/app/screens/).

use crate::vm::{self, Lang};
use crate::{AppWindow, GradesPage};
use slint::ComponentHandle;

pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let _ = data;
    let title = data.shell(lang).nav[4].label.clone();
    window.global::<GradesPage>().set_title(title.into());
}
