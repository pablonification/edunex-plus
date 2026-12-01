//! The bug ledger's rows for Beranda, the course page and Rencana studi (docs/rust/bugs.toml, area "desktop"), each a
//! property of the view models: `fix_<sha>_<rule>`.

use super::view::{self, Pip, facts_label};
use crate::screens::course::view::{self as course, Course};
use crate::screens::plan::view as plan;
use crate::screens::presence::labels::Tone;
use crate::vm::{self, Lang};
use edunex_core::dates::Zone;
use edunex_desktop::data::{Snapshot, js_numbers};
use proptest::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn data(edit: impl FnOnce(&mut Value)) -> vm::Data {
    let mut demo: Value = serde_json::from_str(vm::SNAPSHOT).expect("the demo is JSON");
    edit(&mut demo);
    let snapshot = Snapshot {
        datasets: demo["datasets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| {
                Some((
                    d["name"].as_str()?.to_string(),
                    Arc::new(js_numbers(d["value"].clone())),
                ))
            })
            .collect(),
        statuses: demo["statuses"].as_array().cloned().unwrap_or_default(),
        settings: demo["settings"].clone(),
        now: demo["now"].as_i64().unwrap_or_default(),
        derived: None,
    };
    vm::Data::with_zone(snapshot, Zone::wib())
}

fn dataset<'a>(demo: &'a mut Value, name: &str) -> &'a mut Value {
    let all = demo["datasets"].as_array_mut().expect("datasets");
    let found = all
        .iter_mut()
        .find(|d| d["name"] == name)
        .expect("the dataset");
    &mut found["value"]
}

fn lang(en: bool) -> Lang {
    if en { Lang::En } else { Lang::Id }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

    /// 47ff153d0b: each course shows its attendance so far (SIX's percent, attended of held); only the absences past
    /// the course's limit are red, the allowance used up to it amber.
    #[test]
    fn fix_47ff153d0b_only_what_is_past_the_limit_is_red(held in 1u32..16, missed in 0u32..16, target in 50u32..=100, en: bool) {
        let attended = held.saturating_sub(missed);
        let data = data(|demo| {
            for course in dataset(demo, "six.courses").as_array_mut().expect("courses") {
                if course["code"] == "DK4073" {
                    course["attendance"] = json!({ "attended": attended, "held": held });
                }
            }
            demo["settings"]["attendanceTarget"] = json!(target);
        });
        let b = view::beranda(&data, lang(en));
        let row = b.courses.iter().find(|c| c.code == "DK4073").expect("the course");
        if let Some(budget) = &row.budget {
            let over = budget.pips.iter().filter(|p| **p == Pip::Over).count();
            // Red only for what's past the limit: the word is red exactly when some pips are.
            prop_assert_eq!(budget.tone == Tone::Danger, over > 0);
            // The limit comes first, then what's over it: never a used one after an over one.
            if let Some(first_over) = budget.pips.iter().position(|p| *p == Pip::Over) {
                prop_assert!(budget.pips[first_over..].iter().all(|p| *p == Pip::Over));
            }
            // Amber (full) only once the allowance is used up, and never with one left.
            prop_assert_eq!(budget.full, !budget.pips.contains(&Pip::Left) && budget.pips.contains(&Pip::Used));
        }
        // The course page says the attendance so far, attended of held.
        if let Course::Page(page) = course::course(&data, lang(en), "DK4073", "", None)
            && let Some(budget) = &page.budget
        {
            let so_far = format!("{attended}");
            prop_assert!(budget.why.contains(&so_far) && budget.why.contains(&format!("{held}")), "{}", budget.why);
        }
    }

    /// c5cca536b8: back on a course page, the module the Student came from is the one shown (its id kept), never the
    /// course's newest one.
    #[test]
    fn fix_c5cca536b8_the_module_you_came_from_is_shown(course_index in 0usize..5, pick in 0usize..8) {
        let data = vm::Data::load();
        let code = data.term_courses()[course_index].code.clone();
        let Course::Page(first) = course::course(&data, Lang::Id, &code, "modules", None) else { return Ok(()) };
        let open: Vec<&course::Entry> = first.modules.entries.iter().filter(|e| e.unopened.is_none()).collect();
        prop_assume!(!open.is_empty());
        let wanted = open[pick % open.len()];
        let Course::Page(back) = course::course(&data, Lang::Id, &code, "modules", Some(&wanted.id)) else { unreachable!() };
        prop_assert_eq!(&back.modules.entries[back.modules.picked].id, &wanted.id);
    }

    /// 7e703ad136: a line of facts joined with " · " never starts or ends with the separator, nor doubles it,
    /// whichever facts are empty.
    #[test]
    fn fix_7e703ad136_a_line_of_facts_has_no_stray_dot(parts in proptest::collection::vec("( |  |[a-z]{1,6}| [a-z]{1,4} )?", 0..7)) {
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        let line = facts_label(&refs);
        prop_assert!(!line.starts_with('·') && !line.starts_with(" ·"), "{line:?}");
        prop_assert!(!line.ends_with('·') && !line.ends_with("· "), "{line:?}");
        prop_assert!(!line.contains("·  ·") && !line.contains("· ·"), "{line:?}");
    }

    /// 89e45cf20d: a screen that needs SIX offers a SIX sign-in button while SIX is signed out, never an empty screen.
    #[test]
    fn fix_89e45cf20d_without_six_the_way_in_is_offered(tab in 0usize..5, en: bool) {
        let data = data(|demo| {
            let all = demo["datasets"].as_array().cloned().unwrap_or_default();
            demo["datasets"] = Value::Array(all.into_iter().filter(|d| !d["name"].as_str().unwrap_or("").starts_with("six.")).collect());
            for status in demo["statuses"].as_array_mut().into_iter().flatten() {
                if status["source"] == "six" {
                    status["state"] = json!("signed-out");
                }
            }
        });
        let p = plan::plan(&data, lang(en), plan::TABS[tab]);
        match plan::TABS[tab] {
            "krs" | "bills" => {
                let (title, body, action) = p.need_six.clone().expect("the way in");
                prop_assert!(!title.is_empty() && !body.is_empty() && !action.is_empty());
            }
            "deadlines" => prop_assert!(!p.deadlines.is_empty() || p.deadlines_empty.is_some()),
            _ => {}
        }
        let b = view::beranda(&data, lang(en));
        let (_, action) = b.no_six.clone().expect("Hari ini says where classes come from");
        prop_assert!(action.is_some_and(|a| !a.is_empty()));
    }
}
