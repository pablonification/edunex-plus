//! Where the window is (src/core/route.ts): Rust owns the `Route` global, so the sidebar, keys, links and Back
//! agree. A move remembers where it came from, for Back.

use crate::vm::{SCREENS, Screen};
use crate::{AppWindow, Route};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::rc::Rc;

pub const ROUTES: [&str; 9] = [
    "home", "tasks", "task", "exam", "course", "schedule", "presence", "grades", "plan",
];

/// The sidebar place a route sits under (a task under Tugas & Ujian), or none (a course).
pub fn sidebar_place(screen: &str) -> Option<usize> {
    let place = match screen {
        "home" => Screen::Home,
        "tasks" | "task" | "exam" => Screen::Tasks,
        "schedule" => Screen::Schedule,
        "presence" => Screen::Presence,
        "grades" => Screen::Grades,
        "plan" => Screen::Plan,
        _ => return None,
    };
    SCREENS.iter().position(|s| *s == place)
}

/// The route of a sidebar place.
pub fn of_place(place: usize) -> Option<&'static str> {
    Some(match SCREENS.get(place)? {
        Screen::Home => "home",
        Screen::Tasks => "tasks",
        Screen::Schedule => "schedule",
        Screen::Presence => "presence",
        Screen::Grades => "grades",
        Screen::Plan => "plan",
    })
}

type Place = (String, String, String);

/// Wires `Route.go` and `Route.back`; `changed` runs after every move (to refresh what the new screen shows).
pub fn wire(window: &AppWindow, changed: impl Fn(&AppWindow) + 'static) {
    let history: Rc<RefCell<Vec<Place>>> = Rc::default();
    let changed = Rc::new(changed);
    let route = window.global::<Route>();
    {
        let weak = window.as_weak();
        let history = history.clone();
        let changed = changed.clone();
        route.on_go(move |screen, key, tab| {
            let Some(w) = weak.upgrade() else { return };
            if !ROUTES.contains(&screen.as_str()) {
                return;
            }
            let r = w.global::<Route>();
            let here = (
                r.get_screen().to_string(),
                r.get_key().to_string(),
                r.get_tab().to_string(),
            );
            let there = (screen.to_string(), key.to_string(), tab.to_string());
            if here == there {
                return;
            }
            history.borrow_mut().push(here);
            set(&w, &there);
            changed(&w);
        });
    }
    {
        let weak = window.as_weak();
        route.on_back(move || {
            let Some(w) = weak.upgrade() else { return };
            let Some(there) = history.borrow_mut().pop() else {
                return;
            };
            set(&w, &there);
            changed(&w);
        });
    }
}

fn set(window: &AppWindow, (screen, key, tab): &Place) {
    let r = window.global::<Route>();
    r.set_screen(screen.into());
    r.set_key(key.into());
    r.set_tab(tab.into());
    if let Some(place) = sidebar_place(screen) {
        window.set_selected(place as i32);
    } else {
        window.set_selected(-1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sidebar_place_has_a_route_that_maps_back_to_it() {
        for place in 0..SCREENS.len() {
            let route = of_place(place).expect("a route");
            assert_eq!(sidebar_place(route), Some(place));
        }
        assert_eq!(sidebar_place("task"), sidebar_place("tasks"));
        assert_eq!(sidebar_place("course"), None);
    }
}
