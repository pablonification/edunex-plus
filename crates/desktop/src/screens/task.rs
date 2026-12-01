//! Task: a placeholder until its screen child builds it (Electron's is in src/app/screens/).

use crate::vm::{self, Lang};
use crate::{AppWindow, TaskPage};
use slint::ComponentHandle;

pub fn show(window: &AppWindow, data: &vm::Data, _lang: Lang) {
    let _ = data;
    let title = window.global::<crate::Route>().get_key().to_string();
    window.global::<TaskPage>().set_title(title.into());
}
