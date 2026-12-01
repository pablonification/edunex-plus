//! The bug ledger's rules about SIX's public catalog (`docs/rust/bugs.toml`):
//!
//! - dda62109: a catalog code with X, Y or Z for a digit ("WI201X", "AE40X0", "MB210Y", "KL4XYZ") reads as a
//!   code, never as the page changing.
//! - 9d2f5f24: a catalog page flagged changed is read again once at the next launch (an update may read it
//!   now), and not again within that launch before its day is up.

use edunex_core::models::CatalogProgramState;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::itb::Itb;
use edunex_engine::sources::itb::catalog_pages::read_program_page;
use edunex_engine::sources::source::{MemoryContext, Source};
use proptest::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HOUR: Millis = 3_600_000;

#[derive(Default)]
struct JumpClock(Mutex<Millis>);

impl Clock for JumpClock {
    fn now(&self) -> Millis {
        *self.0.lock().unwrap()
    }
    fn sleep_until(&self, at: Millis) {
        let mut now = self.0.lock().unwrap();
        *now = (*now).max(at);
    }
    fn real_wait(&self, at: Millis) -> Duration {
        self.sleep_until(at);
        Duration::from_millis(1)
    }
}

impl JumpClock {
    fn advance(&self, ms: Millis) {
        *self.0.lock().unwrap() += ms;
    }
}

fn fixture(path: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures")
            .join(path),
    )
    .unwrap()
}

/// "MA1101" → a code of the same school and year with X, Y or Z for some of its last three digits.
fn placeholder() -> impl Strategy<Value = String> {
    (
        "[A-Z]{2}",
        1u8..5,
        prop::collection::vec(prop_oneof!["[0-9]", "[XYZ]"], 3),
    )
        .prop_filter_map("a letter among the last three", |(school, year, rest)| {
            rest.iter()
                .any(|c| c.chars().all(|c| c.is_ascii_uppercase()))
                .then(|| format!("{school}{year}{}", rest.concat()))
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// dda62109: required courses whose codes have X, Y or Z for a digit read as those codes, with the rest of
    /// the page as it was; never "the page changed".
    #[test]
    fn fix_dda62109_a_catalog_code_with_x_y_or_z_for_a_digit_reads_as_a_code(codes in prop::collection::vec(placeholder(), 1..4)) {
        let page = fixture("pub/kur2024-182.html");
        let was = read_program_page(&page).unwrap();
        let mut changed = page.clone();
        let mut swapped = Vec::new();
        for (at, code) in codes.iter().enumerate() {
            let Some(item) = was.required.get(at * 3) else { break };
            let old = format!("\n                            {}\n", item.code);
            prop_assume!(changed.matches(&old).count() == 1);
            changed = changed.replacen(&old, &format!("\n                            {code}\n"), 1);
            swapped.push((item.code.clone(), code.clone()));
        }
        let read = read_program_page(&changed).map_err(|e| e.message);
        prop_assert!(read.is_ok(), "{:?}", read.err());
        let read = read.unwrap();
        prop_assert_eq!(read.required.len(), was.required.len());
        for (old, new) in &swapped {
            prop_assert!(read.required.iter().any(|r| &r.code == new), "{new} not read");
            prop_assert!(!read.required.iter().any(|r| &r.code == old));
        }
    }
}

/// SIX's public catalog: the list and program 182, whose layout is changed or not; notes each request for 182.
struct Catalog {
    broken: Mutex<bool>,
    asked_182: Mutex<usize>,
}

impl Transport for Catalog {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let path = url::Url::parse(&request.url).unwrap().path().to_string();
        let (status, body) = match path.as_str() {
            "/pub/kur2024" => (200, fixture("pub/kur2024.html")),
            "/pub/kur2024/182" => {
                *self.asked_182.lock().unwrap() += 1;
                let page = fixture("pub/kur2024-182.html");
                if *self.broken.lock().unwrap() {
                    (200, page.replace("<th>Kategori</th>", "<th>Jenis</th>"))
                } else {
                    (200, page)
                }
            }
            "/pub/kur2024/154" => (200, fixture("pub/kur2024-154.html")),
            "/pub/kur2024/174" => (200, fixture("pub/kur2024-174.html")),
            _ => (404, String::new()),
        };
        Ok(Response {
            status,
            headers: BTreeMap::new(),
            body,
            url: request.url.clone(),
        })
    }
}

fn state_of_182(datasets: &BTreeMap<String, Value>) -> Option<CatalogProgramState> {
    let programs = datasets.get("itb.catalog")?["programs"].as_array()?.clone();
    let program = programs.into_iter().find(|p| p["id"] == "182")?;
    serde_json::from_value(program["state"].clone()).ok()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// 9d2f5f24: over launches, each with a few catalog runs hours apart (all well within a day, so nothing is
    /// due by its age), the program page whose layout looked changed is read once at the first run of each
    /// launch after it was flagged, and never again within the launch. Read again with its layout back, it's
    /// ready.
    #[test]
    fn fix_9d2f5f24_a_catalog_page_flagged_changed_is_read_again_once_at_the_next_launch(
        launches in prop::collection::vec((any::<bool>(), prop::collection::vec(0u64..7, 0..3)), 1..4),
    ) {
        let clock = Arc::new(JumpClock(Mutex::new(1_791_421_920_000)));
        let six = Arc::new(Catalog { broken: Mutex::new(true), asked_182: Mutex::new(0) });
        let mut saved: BTreeMap<String, Value> = BTreeMap::new();
        // The first launch reads it with its layout changed: flagged.
        let mut runs = vec![(true, vec![])];
        runs.extend(launches);
        for (n, (broken, gaps)) in runs.into_iter().enumerate() {
            *six.broken.lock().unwrap() = broken;
            let flagged = state_of_182(&saved) == Some(CatalogProgramState::Changed);
            let context = MemoryContext::new(six.clone(), clock.clone());
            for (name, value) in &saved {
                context.put(name, value.clone());
            }
            Itb.start(context.clone(), &Value::Null, false).unwrap();
            let before = *six.asked_182.lock().unwrap();
            let _ = context.run("itb.catalog");
            let first = *six.asked_182.lock().unwrap() - before;
            prop_assert_eq!(first, usize::from(n == 0 || flagged), "launch {}", n);
            // Read now, it's as its page is; not read, it stays as it was.
            let want = if first == 1 {
                Some(if broken { CatalogProgramState::Changed } else { CatalogProgramState::Ready })
            } else {
                state_of_182(&saved)
            };
            prop_assert_eq!(state_of_182(&context.datasets()), want);
            for gap in gaps {
                clock.advance(gap as Millis * HOUR);
                let before = *six.asked_182.lock().unwrap();
                let _ = context.run("itb.catalog");
                prop_assert_eq!(*six.asked_182.lock().unwrap(), before, "launch {}: read again within it", n);
            }
            saved = context.datasets();
            clock.advance(HOUR);
        }
    }
}
