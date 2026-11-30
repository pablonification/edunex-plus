//! Rules about SIX held as properties over the recorded pages: a page cut short is never a change in SIX
//! (#396, #403, #407), and a course whose detail can't be read is kept with that detail blank (ADR 0011).

use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::ErrorKind;
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::six::Six;
use edunex_engine::sources::six::status::read_status_page;
use edunex_engine::sources::source::{MemoryContext, Source, SourceContext};
use proptest::prelude::*;
use serde_json::json;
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

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/six")
            .join(name),
    )
    .unwrap()
}

/// The record feeds and the pages each reads.
const FEEDS: [(&str, &[&str]); 4] = [
    ("six.bills", &["keuangan.html"]),
    ("six.krs", &["registrasi-rencanastudi-2021000001.html"]),
    (
        "six.transcript",
        &[
            "statusmhs-transkrip-historis-2021000001.html",
            "statusmhs-transkrip-kurikulum-2021000001.html",
        ],
    ),
    (
        "six.curriculum",
        &[
            "kurikulum-kurikulum-list.html",
            "kurikulum-kurikulum-1047-struktur.html",
            "statusmhs-program-integrasi-riwayat-2021000001.html",
        ],
    ),
];

/// SIX serving the recorded pages, one of them (`cut`) cut short at a byte.
struct Recorded {
    cut: Mutex<Option<(&'static str, usize)>>,
}

impl Transport for Recorded {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let path = request
            .url
            .strip_prefix("https://six.itb.ac.id")
            .unwrap_or("");
        let file = match path {
            "/home" => "home.html",
            p if p.ends_with("/statusmhs") => "statusmhs.html",
            p if p.ends_with("/keuangan") => "keuangan.html",
            p if p.ends_with("/kurikulum/kurikulum/list") => "kurikulum-kurikulum-list.html",
            p if p.ends_with("/1047/struktur") => "kurikulum-kurikulum-1047-struktur.html",
            p if p.contains("/program-integrasi/riwayat/") => {
                "statusmhs-program-integrasi-riwayat-2021000001.html"
            }
            p if p.contains("/transkrip/historis/") => {
                "statusmhs-transkrip-historis-2021000001.html"
            }
            p if p.contains("/transkrip/kurikulum/") => {
                "statusmhs-transkrip-kurikulum-2021000001.html"
            }
            p if p.contains("/registrasi/rencanastudi/") => {
                "registrasi-rencanastudi-2021000001.html"
            }
            _ => {
                return Ok(Response {
                    status: 404,
                    headers: BTreeMap::new(),
                    body: String::new(),
                    url: request.url.clone(),
                });
            }
        };
        let mut body = fixture(file);
        if let Some((cut, at)) = *self.cut.lock().unwrap()
            && cut == file
        {
            let mut at = at.min(body.len());
            while !body.is_char_boundary(at) {
                at -= 1;
            }
            body.truncate(at);
        }
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body,
            url: request.url.clone(),
        })
    }
}

/// Where a page's `</html>` ends: cut anywhere before, it's cut short.
fn whole_until(file: &str) -> usize {
    let page = fixture(file);
    page.to_ascii_lowercase()
        .rfind("</html")
        .expect("a whole page")
        + 1
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A record page that arrived cut short, anywhere, is no answer: the feed is offline, and what it showed
    /// before stays as it was. Never "SIX changed something".
    #[test]
    fn a_page_cut_short_never_yields_a_change(feed in 0usize..FEEDS.len(), page in 0usize..3, at in 0.0f64..1.0) {
        let (name, pages) = FEEDS[feed];
        let file = pages[page % pages.len()];
        let six = Arc::new(Recorded { cut: Mutex::new(None) });
        let context = MemoryContext::new(six.clone(), Arc::new(JumpClock(Mutex::new(1_791_424_800_000))));
        let shared: Arc<dyn SourceContext> = context.clone();
        Six.start(shared, &json!({ "cookie": "khongguan=pretend-six-session" }), false).unwrap();
        context.run(name).unwrap();
        let before = context.datasets();
        let cut = (at * whole_until(file) as f64) as usize;
        *six.cut.lock().unwrap() = Some((file, cut));
        let error = context.run(name).unwrap_err();
        prop_assert_eq!(error.kind, ErrorKind::Offline, "{} cut at {}: {}", file, cut, error.message);
        prop_assert!(error.unreachable);
        prop_assert!(error.message.ends_with("came cut short") || error.message.ends_with("came empty"), "{}", error.message);
        prop_assert_eq!(context.datasets(), before);
    }

    /// A course with a detail (its class, SKS or attendance) written in a way the app can't read is kept, with
    /// that detail blank and its row noted; every other course reads as it was.
    #[test]
    fn a_course_whose_detail_cant_be_read_is_kept(row in 0usize..5, detail in 0usize..3, junk in "[a-zA-Z?*#]{1,8}") {
        let page = fixture("statusmhs.html");
        let good = read_status_page(&page, "18223901").unwrap().courses.unwrap();
        // The row's cells: code, name, class, SKS, attendance, grade.
        let start = page.find(&format!("<th scope=\"row\" class='text-right'>{}</th>", row + 1)).unwrap();
        let end = start + page[start..].find("</tr>").unwrap();
        let mut cells: Vec<String> = page[start..end].split("</td>").map(String::from).collect();
        let cell = &mut cells[2 + detail];
        let open = cell.find("<td").unwrap();
        let content = open + cell[open..].find('>').unwrap() + 1;
        cell.replace_range(content.., &junk);
        let changed = format!("{}{}{}", &page[..start], cells.join("</td>"), &page[end..]);

        let read = read_status_page(&changed, "18223901").unwrap();
        let courses = read.courses.unwrap();
        prop_assert_eq!(courses.len(), 5);
        for (i, (course, was)) in courses.iter().zip(&good).enumerate() {
            if i != row {
                prop_assert_eq!(course, was);
                continue;
            }
            prop_assert_eq!(&course.code, &was.code);
            prop_assert_eq!(&course.name, &was.name);
            prop_assert_eq!(course.class_no.is_none(), detail == 0 || was.class_no.is_none());
            prop_assert_eq!(course.sks.is_none(), detail == 1);
            prop_assert_eq!(course.attendance.is_none(), detail == 2);
        }
        prop_assert_eq!(read.skipped.len(), 1);
        prop_assert_eq!(read.skipped[0].blank, Some(true));
    }
}
