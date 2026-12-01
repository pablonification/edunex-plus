//! The bug ledger's rules about accounts SIX or Edunex won't serve the way the app reads them
//! (`docs/rust/bugs.toml`):
//!
//! - a25d9e28 (#358): a lecturer's account, on Edunex or SIX, is asked to sign in as a Student, never reported
//!   as the site changing.
//! - b99ecf62 (#280): SIX sending a page to its personal-details form (Pengkinian Data Induk) first is its own
//!   state, the Student asked to go there; never "SIX changed", and that form is never fetched.

use edunex_core::models::SourceAsks;
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::{Detail, EngineError, ErrorKind};
use edunex_engine::http::pace::Line;
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::edunex::client::EdunexClient;
use edunex_engine::sources::edunex::feeds::fetch_me;
use edunex_engine::sources::six::client::{Known, SIX_HOST, SixClient};
use edunex_engine::sources::six::pages::SixPages;
use edunex_engine::sources::six::status::read_nim;
use proptest::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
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

/// A site answering every request by its path, noting the paths asked.
struct Site<F: Fn(&str) -> Response + Send + Sync> {
    answer: F,
    asked: Mutex<Vec<String>>,
}

impl<F: Fn(&str) -> Response + Send + Sync> Transport for Site<F> {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let url = url::Url::parse(&request.url).unwrap();
        let path = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        };
        self.asked.lock().unwrap().push(path.clone());
        let mut response = (self.answer)(&path);
        response.url = request.url.clone();
        Ok(response)
    }
}

fn ok(body: String) -> Response {
    Response {
        status: 200,
        headers: BTreeMap::new(),
        body,
        url: String::new(),
    }
}

fn asks(error: &EngineError) -> Option<SourceAsks> {
    match &error.detail {
        Detail::ActionNeeded(asks) => Some(*asks),
        _ => None,
    }
}

/// Fields an Edunex account answer may carry besides `level` and `code`.
fn account_fields() -> impl Strategy<Value = Map<String, Value>> {
    prop::collection::btree_map(
        prop::sample::select(vec!["email", "nip", "username", "photo", "faculty", "role"]),
        prop_oneof![
            Just(Value::Null),
            (1i64..10_000_000).prop_map(Value::from),
            "[A-Za-z .]{0,16}".prop_map(Value::from),
        ],
        0..6,
    )
    .prop_map(|fields| {
        fields
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect()
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// a25d9e28: Edunex's /login/me for a lecturer (level LECTURER, no student number), whatever else it carries,
    /// asks for a Student's account; SIX's home linking only /app/dosen:… pages does the same. Never "changed".
    #[test]
    fn fix_a25d9e28_a_lecturers_account_is_asked_to_sign_in_as_a_student(
        fields in account_fields(), id in 1u32..9_999_999, name in "[A-Za-z][A-Za-z .,]{0,24}", nip in "[0-9]{6,18}", context_link in any::<bool>(), pages in prop::collection::vec("(home|jadwal|kelas|nilai|perwalian)", 1..4),
    ) {
        let mut me = fields;
        // A lecturer's account has its id and name, as a Student's does, but no student number.
        me.insert("id".into(), json!(id));
        me.insert("name".into(), json!(name));
        me.insert("level".into(), json!("LECTURER"));
        let body = Value::Object(me).to_string();
        let edunex = Arc::new(Site { answer: move |_: &str| ok(body.clone()), asked: Mutex::default() });
        let client = EdunexClient::new(edunex, "t", "test", None, false);
        let error = fetch_me(&client).unwrap_err();
        prop_assert_eq!(error.kind, ErrorKind::ActionNeeded, "{}", error.message);
        prop_assert_eq!(asks(&error), Some(SourceAsks::Student));

        let links: String = pages
            .iter()
            .map(|page| if context_link {
                format!("<li><a href=\"/home?context=dosen:{nip}&amp;page={page}\">{page}</a></li>")
            } else {
                format!("<li><a href=\"/app/dosen:{nip}/{page}\">{page}</a></li>")
            })
            .collect();
        let home = format!("<!DOCTYPE html><html><body><nav><a href=\"/logout\">Logout</a><ul>{links}</ul></nav></body></html>");
        let error = read_nim(&home).unwrap_err();
        prop_assert_eq!(error.kind, ErrorKind::ActionNeeded, "{}", error.message);
        prop_assert_eq!(asks(&error), Some(SourceAsks::Student));
    }
}

const ASKED: [&str; 5] = [
    "/home",
    "/app/mahasiswa:18223901/statusmhs",
    "/app/mahasiswa:18223901/keuangan",
    "/app/mahasiswa:18223901/statusmhs/transkrip/historis/2021000001",
    "/app/mahasiswa:18223901+2026-1/kelas/jadwal/mahasiswa/2021000001",
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// b99ecf62: SIX redirecting any page the app reads (after any number of its own redirects first) to its
    /// personal-details form asks the Student to fill it in on SIX (datainduk), and the form is never fetched;
    /// to its other private pages (control panel, student card, PDDikti), the same with "other". Never "SIX
    /// changed".
    #[test]
    fn fix_b99ecf62_six_asking_for_personal_details_first_is_its_own_state(
        asked in 0usize..ASKED.len(), hops in 0usize..3, private in prop::sample::select(vec!["datainduk", "DataInduk", "controlpanel", "ktm", "pddikti"]),
        tail in "(/[a-z]{1,8}){0,2}", query in prop::option::of("[a-z]{1,6}=[0-9]{1,4}"),
    ) {
        let form = format!(
            "/app/mahasiswa:18223901/{private}{tail}{}",
            query.as_ref().map(|q| format!("?{q}")).unwrap_or_default()
        );
        let site = Arc::new(Site {
            answer: move |path: &str| {
                // A few hops within SIX, then to the form; the form itself would answer with its page.
                let hop = path.strip_prefix("/hop/").and_then(|n| n.parse::<usize>().ok());
                let location = match hop {
                    _ if path.to_lowercase().contains(&private.to_lowercase()) => return ok("<html>family data</html>".into()),
                    Some(n) if n + 1 < hops => format!("/hop/{}", n + 1),
                    Some(_) => form.clone(),
                    None if hops > 0 => "/hop/0".to_string(),
                    None => form.clone(),
                };
                Response { status: 302, headers: BTreeMap::from([("location".to_string(), location)]), body: String::new(), url: String::new() }
            },
            asked: Mutex::default(),
        });
        let clock = Arc::new(JumpClock(Mutex::new(1_800_000_000_000)));
        let client = SixClient::new(site.clone(), clock.clone(), "khongguan=pretend-six-session", "EdunexPlus/test", Line::for_site(clock, SIX_HOST), Arc::new(Known::default()));
        let error = client.page(ASKED[asked], false).unwrap_err();
        prop_assert_eq!(error.kind, ErrorKind::ActionNeeded, "{}", error.message);
        let want = if private.eq_ignore_ascii_case("datainduk") { SourceAsks::Datainduk } else { SourceAsks::Other };
        prop_assert_eq!(asks(&error), Some(want));
        let asked = site.asked.lock().unwrap().clone();
        prop_assert!(asked.iter().all(|p| !p.to_lowercase().contains(&private.to_lowercase())), "{:?}", asked);
    }
}
