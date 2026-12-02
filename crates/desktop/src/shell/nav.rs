//! The shell's navigation words (src/app/shell/shell.tsx): the top bar's back link (shown on a Task, an exam or a
//! course page, named for where it goes), which sidebar place or course is highlighted, and the routes alerts
//! and search results open.

use super::world::Words;
use edunex_core::models::Route;

/// A place in history as the `Route` global holds it: screen, key, tab.
pub type Place = (String, String, String);

/// Detail screens show the back link (`detail` in TopBar).
pub fn shows_back(screen: &str) -> bool {
    matches!(screen, "task" | "exam" | "course")
}

/// What the back link says: where it goes (`useBackLabel`).
pub fn back_label(previous: Option<&Place>, w: &Words) -> String {
    let Some((screen, key, _)) = previous else {
        return w.t("action.back");
    };
    match screen.as_str() {
        "course" => key.clone(),
        "task" => w.t("nav.task"),
        "exam" => w.t("nav.exam"),
        other => w.t(&format!("nav.{other}")),
    }
}

/// The back link: its words and its name for a screen reader ("Kembali ke Tugas & Ujian"); None where it
/// isn't shown.
pub fn back_link(screen: &str, previous: Option<&Place>, w: &Words) -> Option<(String, String)> {
    if !shows_back(screen) || previous.is_none() {
        return None;
    }
    let label = back_label(previous, w);
    let said = w.ts("action.backTo", "place", &label);
    Some((label, said))
}

/// The sidebar place highlighted for a route (the place it sits under), or -1 (a course).
pub fn highlighted(screen: &str) -> i32 {
    crate::route::sidebar_place(screen).map_or(-1, |p| p as i32)
}

/// A route (from an alert, a phone link) as the window's `Route` global takes it. A course's module goes in the
/// tab as "modules:<id>" (the course page reads it).
pub fn place_of(route: &Route) -> Place {
    let p = |s: &str, k: String, t: String| (s.to_string(), k, t);
    match route {
        Route::Home {} => p("home", String::new(), String::new()),
        Route::Tasks { show } => p(
            "tasks",
            if show.is_some() {
                "done".into()
            } else {
                String::new()
            },
            String::new(),
        ),
        Route::Task { task_id } => p("task", format!("{}", *task_id as i64), String::new()),
        Route::Exam { exam_id } => p("exam", exam_id.clone(), String::new()),
        Route::Course { code, tab, module } => p(
            "course",
            code.clone(),
            match (tab, module) {
                (_, Some(module)) => format!("modules:{}", *module as i64),
                (Some(tab), None) => tab.clone(),
                (None, None) => String::new(),
            },
        ),
        Route::Schedule {} => p("schedule", String::new(), String::new()),
        Route::Presence {} => p("presence", String::new(), String::new()),
        Route::Grades {} => p("grades", String::new(), String::new()),
        Route::Plan { tab } => p("plan", String::new(), tab.clone().unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang;
    use proptest::prelude::*;

    fn place(screen: &str, key: &str) -> Place {
        (screen.into(), key.into(), String::new())
    }

    #[test]
    fn a_task_reached_from_tugas_and_ujian_offers_the_way_back_there() {
        let w = Words::new(Lang::Id, 0.0);
        let back = back_link("task", Some(&place("tasks", "")), &w).expect("a back link");
        assert_eq!(
            back,
            ("Tugas & Ujian".into(), "Kembali ke Tugas & Ujian".into())
        );
        let exam = back_link("exam", Some(&place("home", "")), &w).unwrap();
        assert_eq!(exam.0, w.t("nav.home"));
        assert_eq!(
            back_link("course", Some(&place("course", "PL3002")), &w)
                .unwrap()
                .0,
            "PL3002"
        );
        assert_eq!(
            back_link("exam", Some(&place("task", "1")), &w).unwrap().0,
            w.t("nav.task")
        );
    }

    #[test]
    fn the_places_themselves_and_a_first_page_have_no_back_link() {
        let w = Words::new(Lang::En, 0.0);
        assert!(back_link("tasks", Some(&place("home", "")), &w).is_none());
        assert!(back_link("task", None, &w).is_none());
    }

    #[test]
    fn routes_from_alerts_open_where_they_say() {
        assert_eq!(
            place_of(&Route::Task { task_id: 117003.0 }),
            place("task", "117003")
        );
        assert_eq!(
            place_of(&Route::Course {
                code: "II4091".into(),
                tab: Some("modules".into()),
                module: Some(-97602.0)
            }),
            ("course".into(), "II4091".into(), "modules:-97602".into())
        );
        assert_eq!(place_of(&Route::Tasks { show: None }), place("tasks", ""));
    }

    const SCREENS: [&str; 9] = [
        "home", "tasks", "task", "exam", "course", "schedule", "presence", "grades", "plan",
    ];

    // fix(shell): right after a route change the sidebar kept drawing Beranda's highlight (a glide still on its
    // way, or a course page leaving it where it was). The place highlighted is always the one the route sits
    // under, at once, after any run of moves; a course highlights no place.
    proptest! {
        #[test]
        fn fix_shell_highlight_follows_the_route_at_once(moves in proptest::collection::vec(0usize..9, 1..30)) {
            for m in moves {
                let screen = SCREENS[m];
                let lit = highlighted(screen);
                let expected = match screen {
                    "home" => 0, "tasks" | "task" | "exam" => 1, "schedule" => 2, "presence" => 3,
                    "grades" => 4, "plan" => 5, _ => -1,
                };
                prop_assert_eq!(lit, expected, "{}", screen);
            }
        }
    }
}
