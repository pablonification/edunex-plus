//! Rules about ITB's public pages held as properties: SIX's catalog read at human pace under any interleaving
//! (catalog pages at least 3.5 s apart, whatever SIX's own pages and a second catalog run do in the same
//! line), and one property per behavioural fix in the ITB, catalog, calendar and schedule history
//! (`git log origin/main origin/mobile | grep fix(itb|catalog|calendar|ics|schedule|jadwal)`):
//!
//! | fix | property |
//! | --- | --- |
//! | 46dbe23b fix(catalog): read a new program SIX hasn't filled in yet | `a_new_program_six_hasnt_filled_in_is_read_never_a_changed_page` |
//! | 3172564d fix(schedule): Jadwal without SIX opens on the class whole | `jadwal_never_opens_inside_a_block` |
//! | 7107603f fix(schedule): … Jadwal without SIX never cut off (merge) | `jadwal_without_six_opens_twenty_minutes_above_a_meeting_never_cut` |
//! | ae562364 fix(schedule): Jadwal opens on the now line and the class on now | `jadwal_today_opens_by_the_apps_clock_with_the_now_line_and_the_class_on_now_in_view` |
//!
//! e230cffa fix(calendar) (a deadline row says only its dates, what a date means is in its sheet) moved words
//! between two places on a phone screen; it has no rule outside that screen to hold until the phone's
//! screens are ported.

use edunex_core::models::CatalogProgramState;
use edunex_core::schedule::{Block, minute_of_day, open_at};
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::ErrorKind;
use edunex_engine::http::pace::Place;
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::itb::Itb;
use edunex_engine::sources::itb::catalog_pages::read_program_page;
use edunex_engine::sources::source::{MemoryContext, Source, SourceContext, unnoted};
use proptest::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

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

fn fixture(path: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures")
            .join(path),
    )
    .unwrap()
}

// ------------------------------------------------------------------------------------- the catalog's pace

/// SIX's public catalog with answers that take their time and sometimes fail; notes when each page started.
struct SlowCatalog {
    clock: Arc<JumpClock>,
    list: String,
    pages: BTreeMap<String, String>,
    latencies: Vec<Millis>,
    statuses: Vec<u16>,
    started: Mutex<Vec<Millis>>,
}

impl Transport for SlowCatalog {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let path = url::Url::parse(&request.url).unwrap().path().to_string();
        let n = {
            let mut started = self.started.lock().unwrap();
            if path.starts_with("/pub/kur2024") {
                started.push(self.clock.now());
            }
            started.len()
        };
        self.clock.sleep(self.latencies[n % self.latencies.len()]);
        let status = if path == "/pub/kur2024" {
            200
        } else {
            self.statuses[n % self.statuses.len()]
        };
        let body = match (status, path.as_str()) {
            (200, "/pub/kur2024") => self.list.clone(),
            (200, _) => self.pages.get(&path).cloned().unwrap_or_default(),
            _ => String::new(),
        };
        let status = if status == 200 && body.is_empty() {
            404
        } else {
            status
        };
        Ok(Response {
            status,
            headers: BTreeMap::new(),
            body,
            url: request.url.clone(),
        })
    }
}

fn place(n: u8) -> Place {
    [
        Place::First,
        Place::Normal,
        Place::Behind,
        Place::Background,
    ][usize::from(n % 4)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// However SIX's own pages (their own 2 s pace, any place in the line, any answer time) and a second run of
    /// the catalog interleave with it, no two catalog requests start less than 3.5 s apart.
    #[test]
    fn no_two_catalog_requests_start_less_than_three_and_a_half_seconds_apart(
        latencies in prop::collection::vec(0i64..6_000, 1..8),
        statuses in prop::collection::vec(prop_oneof![6 => Just(200u16), 2 => Just(404u16), 1 => Just(500u16), 1 => Just(429u16)], 1..6),
        six in prop::collection::vec((0u8..4, 0i64..4_000, 0u64..3), 0..12),
        twice in any::<bool>(),
        student in any::<bool>(),
    ) {
        let clock = Arc::new(JumpClock(Mutex::new(1_791_421_920_000)));
        let mut pages = BTreeMap::new();
        for id in ["154", "174", "182"] {
            pages.insert(format!("/pub/kur2024/{id}"), fixture(&format!("pub/kur2024-{id}.html")));
        }
        let catalog = Arc::new(SlowCatalog {
            clock: clock.clone(),
            list: fixture("pub/kur2024.html"),
            pages,
            latencies,
            statuses,
            started: Mutex::default(),
        });
        let context = MemoryContext::new(catalog.clone(), clock.clone());
        if student {
            context.put("six.student", serde_json::json!({ "program": "Desain Komunikasi Visual", "programCode": "174" }));
        }
        let shared: Arc<dyn SourceContext> = context.clone();
        Itb.start(shared.clone(), &Value::Null, false).unwrap();
        if twice {
            Itb.start(shared.clone(), &Value::Null, false).unwrap();
        }
        let line = shared.pace("six.itb.ac.id");
        std::thread::scope(|scope| {
            for feed in context.feeds().into_iter().filter(|f| f.name == "itb.catalog") {
                scope.spawn(move || {
                    let _ = (feed.run)(&|| true, unnoted());
                });
            }
            for (n, latency, delay) in six {
                let line = line.clone();
                let clock = clock.clone();
                scope.spawn(move || {
                    std::thread::sleep(Duration::from_millis(delay));
                    // A SIX page: its own 2 s since the last start, then the answer's time.
                    let _ = line.turn(place(n), || {
                        line.gap(2_000);
                        clock.sleep(latency);
                        Ok::<(), edunex_engine::EngineError>(())
                    });
                });
            }
        });
        let mut started = catalog.started.lock().unwrap().clone();
        started.sort();
        prop_assert!(!started.is_empty());
        for pair in started.windows(2) {
            prop_assert!(pair[1] - pair[0] >= 3_500, "catalog requests {} ms apart: {:?}", pair[1] - pair[0], started);
        }
    }
}

// ------------------------------------------------------------------------- 46dbe23b: a new program

/// A program page as SIX writes one: the required courses `semesters` at a time, two to a row of headings,
/// each course row either filled or (a program SIX hasn't filled in) empty cells; then the catalog tab.
fn program_page(
    semesters: usize,
    rows: &[Vec<Option<(String, u8)>>],
    catalog: &[(String, u8)],
    headings: bool,
) -> String {
    let mut wajib = String::from(r#"<table class="table table-striped table-bordered">"#);
    for pair in 0..semesters.div_ceil(2) {
        let sides = (semesters - pair * 2).min(2);
        if headings {
            wajib.push_str(r#"<tr class="warning">"#);
            for side in 0..sides {
                wajib.push_str(&format!(r#"<th colspan="3" style="width: 50%"><i class="fa fa-calendar-o fa-fw"></i> Semester {}</th>"#, pair * 2 + side + 1));
            }
            wajib.push_str("</tr><tr>");
            for _ in 0..sides {
                wajib.push_str(r#"<th class="text-center">Kode</th><th>Mata Kuliah</th><th class="text-center">SKS</th>"#);
            }
            wajib.push_str("</tr>");
        }
        for row in rows {
            wajib.push_str("<tr>");
            for side in 0..sides {
                match row.get(side).cloned().flatten() {
                    Some((code, sks)) => wajib.push_str(&format!(
                        "<td class=\"text-center\"><a href=\"/pub/kur2024/matakuliah/1\">\n    {code}\n</a></td><td><a>Mata Kuliah {code}</a></td><td class=\"text-center\">{sks}</td>"
                    )),
                    None => wajib.push_str(r#"<td colspan="3"></td>"#),
                }
            }
            wajib.push_str("</tr>");
        }
    }
    wajib.push_str("</table>");
    let mut katalog = String::from(
        r#"<div class="panel panel-default"><table class="table"><tr><th class="text-center">Kode</th><th>Mata Kuliah</th><th>Kategori</th><th class="text-center">SKS</th></tr>"#,
    );
    for (code, sks) in catalog {
        katalog.push_str(&format!(
            "<tr><td>{code}</td><td>Mata Kuliah {code}</td><td>Kuliah</td><td>{sks}</td></tr>"
        ));
    }
    katalog.push_str("</table></div>");
    format!(
        r#"<html><body><div class="tab-content"><div class="tab-pane active in" id="wajib">{wajib}</div><div class="tab-pane" id="spesialisasi"></div><div class="tab-pane" id="multidisiplin"></div><div class="tab-pane" id="minor"></div><div class="tab-pane" id="katalog">{katalog}</div></div></body></html>"#
    )
}

fn code() -> impl Strategy<Value = (String, u8)> {
    ("[A-Z]{2}[1-4][0-9XYZ]{3}", 1u8..7).prop_map(|(c, s)| (c, s))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    /// #211: a program SIX hasn't filled in yet (every semester's heading and columns, its rows empty or none,
    /// no course of its own) is read as a program with no courses yet, never as SIX changing its page; filled
    /// rows read as courses of their semester; only a table with no semester at all is a changed page.
    #[test]
    fn a_new_program_six_hasnt_filled_in_is_read_never_a_changed_page(
        semesters in 1usize..9,
        empty_rows in 0usize..6,
        filled in prop::collection::vec(prop::collection::vec(prop::option::of(code()), 2), 0..4),
        catalog in prop::collection::vec(code(), 0..4),
    ) {
        let empty: Vec<Vec<Option<(String, u8)>>> = vec![vec![None, None]; empty_rows];
        let page = read_program_page(&program_page(semesters, &empty, &[], true)).unwrap();
        prop_assert!(page.required.is_empty() && page.catalog.is_empty() && page.courses.is_empty());

        let page = read_program_page(&program_page(semesters, &filled, &catalog, true)).unwrap();
        let expected: Vec<(String, f64)> = (0..semesters.div_ceil(2))
            .flat_map(|pair| {
                let sides = (semesters - pair * 2).min(2);
                filled.iter().flat_map(move |row| {
                    (0..sides).filter_map(move |side| row[side].as_ref().map(|(code, _)| (code.clone(), (pair * 2 + side + 1) as f64)))
                })
            })
            .collect();
        let read: Vec<(String, f64)> = page.required.iter().map(|r| (r.code.clone(), r.semester)).collect();
        prop_assert_eq!(read, expected);
        prop_assert_eq!(page.catalog.len(), catalog.len());

        // No semester heading and no row at all: not a program page any more.
        let headless = read_program_page(&program_page(semesters, &[], &[], false));
        let headless = headless.unwrap_err();
        prop_assert_eq!(headless.kind, ErrorKind::VendorChanged);
        prop_assert_eq!(headless.message, "SIX's catalog program page lists no semesters");
    }
}

#[test]
fn the_catalog_feed_reads_a_new_program_as_ready_not_changed() {
    // The same through the feed: an unfilled program page is a program "ready" with nothing in it.
    let clock = Arc::new(JumpClock(Mutex::new(1_791_421_920_000)));
    struct One(String, String);
    impl Transport for One {
        fn request(&self, request: &Request) -> Result<Response, NetworkError> {
            let path = url::Url::parse(&request.url).unwrap().path().to_string();
            let (status, body) = match path.as_str() {
                "/pub/kur2024" => (200, self.0.clone()),
                "/pub/kur2024/174" => (200, self.1.clone()),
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
    let page = program_page(8, &vec![vec![None, None]; 3], &[], true);
    let context = MemoryContext::new(Arc::new(One(fixture("pub/kur2024.html"), page)), clock);
    Itb.start(context.clone(), &Value::Null, false).unwrap();
    context.run("itb.catalog").unwrap();
    let catalog = &context.datasets()["itb.catalog"];
    let dkv = catalog["programs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "174")
        .unwrap();
    assert_eq!(
        dkv["state"],
        serde_json::to_value(CatalogProgramState::Ready).unwrap()
    );
    assert_eq!(dkv["required"], serde_json::json!([]));
}

// ------------------------------------------------------------------------------- Jadwal's opening minute

/// 2026-10-08 00:00 WIB.
const MIDNIGHT: f64 = 1_791_392_400_000.0;
const TODAY: &str = "2026-10-08";

fn blocks() -> impl Strategy<Value = Vec<Block>> {
    prop::collection::vec((0i64..(23 * 60), 20i64..300), 0..7).prop_map(|spans| {
        spans
            .into_iter()
            .map(|(from, minutes)| {
                let start = MIDNIGHT + (from * 60_000) as f64;
                Block {
                    start,
                    end: start + (minutes * 60_000) as f64,
                }
            })
            .collect()
    })
}

fn inside(blocks: &[Block], minute: f64) -> bool {
    blocks.iter().any(|b| {
        let start = minute_of_day(b.start);
        let end = start + (b.end - b.start) / 60_000.0;
        start < minute && minute < end
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    /// 3172564d: wherever the day opens (today an hour or so above now, another day above its first class), the
    /// top never cuts a block: one it would cut is shown whole, from 20 minutes above it.
    #[test]
    fn jadwal_never_opens_inside_a_block(day in blocks(), now_minute in 0i64..1440, today in any::<bool>()) {
        let now = MIDNIGHT + (now_minute * 60_000) as f64;
        let open = open_at(&day, if today { TODAY } else { "2026-10-09" }, TODAY, now);
        prop_assert!(!inside(&day, open), "opens at {open} inside one of {day:?}");
    }

    /// 7107603f (with 3172564d merged): a day without SIX, its meetings Edunex's alone, opens 20 minutes above
    /// its first meeting, or higher still, never lower, and with that meeting whole.
    #[test]
    fn jadwal_without_six_opens_twenty_minutes_above_a_meeting_never_cut(day in blocks()) {
        prop_assume!(!day.is_empty());
        let open = open_at(&day, "2026-10-09", TODAY, MIDNIGHT);
        let first = day.iter().map(|b| minute_of_day(b.start)).fold(f64::INFINITY, f64::min);
        prop_assert!(open <= first - 20.0);
        prop_assert!(!inside(&day, open));
    }

    /// ae562364: today opens by the app's clock (the now-line's, which in the demo isn't the phone's), at or
    /// above the now-line and the class on now or next, so both are in view each time Jadwal is opened.
    #[test]
    fn jadwal_today_opens_by_the_apps_clock_with_the_now_line_and_the_class_on_now_in_view(day in blocks(), now_minute in 0i64..1440) {
        let now = MIDNIGHT + (now_minute * 60_000) as f64;
        let open = open_at(&day, TODAY, TODAY, now);
        prop_assert!(open <= now_minute as f64 - 20.0, "opens at {open}, below the now-line at {now_minute}");
        let on_now_or_next = day
            .iter()
            .map(|b| (minute_of_day(b.start), minute_of_day(b.start) + (b.end - b.start) / 60_000.0))
            .filter(|(_, end)| *end > now_minute as f64)
            .map(|(start, _)| start)
            .fold(f64::INFINITY, f64::min);
        if on_now_or_next.is_finite() {
            prop_assert!(open <= on_now_or_next - 20.0);
        }
        // The same day and moment open at the same place: nothing but the given clock decides it.
        prop_assert_eq!(open, open_at(&day, TODAY, TODAY, now));
        if day.is_empty() {
            prop_assert_eq!(open, now_minute as f64 - 20.0);
        }
    }
}
