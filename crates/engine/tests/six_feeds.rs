//! SIX's feeds through the Source seam, on the recorded pages (`test/fixtures/six`), in memory: what each
//! feed stores (`test/engine/six-session.test.ts`, `six-records-feeds.test.ts`, `check-in.test.ts`), the
//! course table changing apart from the rest of the status page (ADR 0012), a different Student, a new
//! term, and the differential harness's entry point.

use edunex_core::models::datasets as ds;
use edunex_core::models::{ClassSession, SixCheckIn, SixCheckInState, SixStudent};
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::errors::{Detail, ErrorKind};
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::six::Six;
use edunex_engine::sources::six::check_in::{next_check_in, shows_check_in};
use edunex_engine::sources::six::differential::run_six_feeds;
use edunex_engine::sources::source::{Datasets, MemoryContext, Source, SourceContext};
use serde_json::{Value, json};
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

type Edit = Box<dyn Fn(&str, String) -> String + Send + Sync>;

/// SIX in memory, serving the recorded pages by path (with `edit` changing them the way SIX would).
struct Recorded {
    edit: Mutex<Edit>,
    paths: Mutex<Vec<String>>,
}

impl Recorded {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            edit: Mutex::new(Box::new(|_, html| html)),
            paths: Mutex::default(),
        })
    }

    fn edit(&self, edit: impl Fn(&str, String) -> String + Send + Sync + 'static) {
        *self.edit.lock().unwrap() = Box::new(edit);
    }

    fn paths(&self) -> Vec<String> {
        std::mem::take(&mut *self.paths.lock().unwrap())
    }
}

impl Transport for Recorded {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let path = request
            .url
            .strip_prefix("https://six.itb.ac.id")
            .unwrap_or("")
            .to_string();
        self.paths.lock().unwrap().push(path.clone());
        let bare = path.split('?').next().unwrap_or("");
        let month = path.split("bulan=").nth(1).unwrap_or("");
        let file = match bare {
            "/home" => Some("home.html"),
            p if p.ends_with("/statusmhs") => Some("statusmhs.html"),
            p if p.ends_with("/keuangan") => Some("keuangan.html"),
            p if p.ends_with("/kurikulum/kurikulum/list") => Some("kurikulum-kurikulum-list.html"),
            p if p.ends_with("/kurikulum/kurikulum/1047/struktur") => {
                Some("kurikulum-kurikulum-1047-struktur.html")
            }
            p if p.ends_with("/kurikulum/silabus/47837/view") => {
                Some("kurikulum-silabus-47837-view.html")
            }
            p if p.contains("/program-integrasi/riwayat/") => {
                Some("statusmhs-program-integrasi-riwayat-2021000001.html")
            }
            p if p.contains("/transkrip/historis/") => {
                Some("statusmhs-transkrip-historis-2021000001.html")
            }
            p if p.contains("/transkrip/kurikulum/") => {
                Some("statusmhs-transkrip-kurikulum-2021000001.html")
            }
            p if p.contains("/registrasi/rencanastudi/") => {
                Some("registrasi-rencanastudi-2021000001.html")
            }
            // Only October's timetable was recorded.
            p if p.contains("/kelas/jadwal/") && month == "202610" => {
                Some("kelas-jadwal-mahasiswa-2021000001.html")
            }
            _ => None,
        };
        let Some(file) = file else {
            return Ok(Response {
                status: 404,
                headers: BTreeMap::new(),
                body: String::new(),
                url: request.url.clone(),
            });
        };
        let body = (self.edit.lock().unwrap())(bare, fixture(file));
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body,
            url: request.url.clone(),
        })
    }
}

/// 2026-10-08 09:00 WIB: a Thursday, during PL3002's class.
const NOW: Millis = 1_791_424_800_000;

struct World {
    six: Arc<Recorded>,
    clock: Arc<JumpClock>,
    context: Arc<MemoryContext>,
}

fn signed_in(saved: &[(&str, Value)], resumed: bool) -> World {
    let six = Recorded::new();
    let clock = Arc::new(JumpClock(Mutex::new(NOW)));
    let context = MemoryContext::new(six.clone(), clock.clone());
    for (name, value) in saved {
        context.put(name, value.clone());
    }
    let shared: Arc<dyn SourceContext> = context.clone();
    Six.start(
        shared,
        &json!({ "cookie": "khongguan=pretend-six-session" }),
        resumed,
    )
    .unwrap();
    World {
        six,
        clock,
        context,
    }
}

fn student() -> SixStudent {
    SixStudent {
        nim: "18223901".into(),
        name: "Dimas Pratama".into(),
        student_id: "2021000001".into(),
        term: "2026-1".into(),
        program: Some("Sistem dan Teknologi Informasi".into()),
        program_code: Some("182".into()),
    }
}

#[test]
fn the_source_registers_its_feeds_and_the_status_page_is_its_liveness() {
    let w = signed_in(&[], false);
    let names: Vec<String> = w.context.feeds().into_iter().map(|f| f.name).collect();
    assert_eq!(
        names,
        [
            "six.status",
            "six.schedule",
            "six.transcript",
            "six.curriculum",
            "six.krs",
            "six.bills",
            "six.checkIn"
        ]
    );
    assert_eq!(Six.liveness(), Some("six.status"));
    assert!(Six.session_ok(&json!({ "cookie": "khongguan=x" })));
    assert!(!Six.session_ok(&json!({ "cookie": "" })));
    let status = w.context.feed_named("six.status").unwrap();
    assert_eq!(status.part, Some(&["six.courses"][..]));
    let schedule = w.context.feed_named("six.schedule").unwrap();
    assert_eq!(
        schedule.shows,
        Some(&["six.schedule", "six.scheduleMonths", "six.scheduleUnread"][..])
    );
    let transcript = w.context.feed_named("six.transcript").unwrap();
    assert_eq!(
        (transcript.every, transcript.refresh_after),
        (24 * 3_600_000, Some(3_600_000))
    );
}

#[test]
fn first_sign_in_loads_the_student_and_this_terms_courses_with_exact_attendance() {
    let w = signed_in(&[], false);
    w.context.run("six.status").unwrap();
    assert_eq!(
        w.six.paths(),
        ["/home", "/app/mahasiswa:18223901/statusmhs"]
    );
    assert_eq!(w.context.get::<ds::SixStudent>(), Some(student()));
    let courses = serde_json::to_value(w.context.get::<ds::SixCourses>().unwrap()).unwrap();
    assert_eq!(
        courses,
        json!([
            { "code": "DK4073", "name": "Komunikasi Pemasaran", "classNo": "01", "sks": 3.0, "attendance": { "attended": 4.0, "held": 6.0 } },
            { "code": "II4091", "name": "Proposal Tugas Akhir", "classNo": "01", "sks": 2.0, "attendance": { "attended": 3.0, "held": 3.0 } },
            { "code": "KU5014", "name": "Teknik Penyelesaian Masalah Terstruktur", "classNo": "01", "sks": 3.0, "attendance": { "attended": 2.0, "held": 6.0 } },
            { "code": "PL3002", "name": "Ekonomi dan Inovasi dalam Perencanaan", "classNo": "01", "sks": 3.0, "attendance": { "attended": 6.0, "held": 7.0 } },
            { "code": "PL3032", "name": "Ekonomi Infrastruktur dan Transportasi", "classNo": "01", "sks": 3.0, "attendance": { "attended": 4.0, "held": 7.0 } },
        ])
    );
    // The count's history starts here.
    let log = w.context.get::<ds::SixCountLog>().unwrap();
    assert_eq!(log.len(), 5);
    assert_eq!(log["DK4073"].len(), 1);
    // Opened again with the Student known: their status page first, not SIX's home page.
    let again = signed_in(
        &[("six.student", serde_json::to_value(student()).unwrap())],
        true,
    );
    again.context.run("six.status").unwrap();
    assert_eq!(again.six.paths(), ["/app/mahasiswa:18223901/statusmhs"]);
}

#[test]
fn the_count_history_keeps_changes_only() {
    let w = signed_in(&[], false);
    w.context.run("six.status").unwrap();
    w.clock.sleep_until(NOW + 3_600_000);
    w.context.run("six.status").unwrap();
    assert_eq!(
        w.context.get::<ds::SixCountLog>().unwrap()["PL3002"].len(),
        1
    );
    w.six.edit(|_, html| {
        html.replace(
            "Hadir 6 dari 7 pertemuan\">85.71%",
            "Hadir 7 dari 8 pertemuan\">87.50%",
        )
    });
    w.clock.sleep_until(NOW + 7_200_000);
    w.context.run("six.status").unwrap();
    let log = w.context.get::<ds::SixCountLog>().unwrap();
    assert_eq!(log["PL3002"].len(), 2);
    assert_eq!(
        (
            log["PL3002"][1].attended,
            log["PL3002"][1].held,
            log["PL3002"][1].at
        ),
        (7.0, 8.0, (NOW + 7_200_000) as f64)
    );
    assert_eq!(log["DK4073"].len(), 1);
}

#[test]
fn a_course_table_that_cant_be_read_keeps_the_student_and_the_last_courses() {
    let w = signed_in(&[], false);
    w.context.run("six.status").unwrap();
    let before = w.context.get::<ds::SixCourses>().unwrap();
    // Every course code written another way: the list itself changed.
    w.six.edit(|_, html| {
        ["DK4073", "II4091", "KU5014", "PL3002", "PL3032"]
            .iter()
            .fold(html, |html, code| {
                html.replace(
                    &format!("<td>{code}</td>"),
                    &format!("<td>{}-{}</td>", &code[..2], &code[2..]),
                )
            })
    });
    let error = w.context.run("six.status").unwrap_err();
    assert_eq!(error.kind, ErrorKind::VendorChanged);
    assert_eq!(error.detail, Detail::PartChanged);
    assert_eq!(error.message, "SIX statusmhs: course 1 has no course code");
    assert_eq!(w.context.get::<ds::SixStudent>(), Some(student()));
    assert_eq!(w.context.get::<ds::SixCourses>(), Some(before));
}

#[test]
fn a_different_student_never_sees_the_previous_ones_data() {
    let other = SixStudent {
        nim: "18200001".into(),
        ..student()
    };
    let w = signed_in(
        &[
            ("six.student", serde_json::to_value(&other).unwrap()),
            ("six.bills", json!([])),
            ("six.krs", json!({ "term": "2025-2" })),
        ],
        false,
    );
    w.context.run("six.status").unwrap();
    let names: Vec<String> = w.context.datasets().into_keys().collect();
    assert!(
        !names.contains(&"six.bills".to_string()) && !names.contains(&"six.krs".to_string()),
        "{names:?}"
    );
    assert_eq!(w.context.get::<ds::SixStudent>().unwrap().nim, "18223901");
    // The timetable's address names the Student and term: it's read again at once.
    assert_eq!(w.context.take_asked(&["six.schedule"]), ["six.schedule"]);
}

#[test]
fn a_new_term_reads_the_new_terms_timetable_at_once_and_drops_last_terms_courses_if_unreadable() {
    let last = SixStudent {
        term: "2025-2".into(),
        ..student()
    };
    let w = signed_in(
        &[
            ("six.student", serde_json::to_value(&last).unwrap()),
            ("six.courses", json!([])),
        ],
        true,
    );
    w.six
        .edit(|_, html| html.replace("<th>Kode</th>", "<th>Kode</th><th>Baru</th>"));
    let error = w.context.run("six.status").unwrap_err();
    assert_eq!(error.detail, Detail::PartChanged);
    assert_eq!(w.context.get_value("six.courses"), None);
    assert_eq!(w.context.get::<ds::SixStudent>().unwrap().term, "2026-1");
    assert_eq!(w.context.take_asked(&["six.schedule"]), ["six.schedule"]);
}

#[test]
fn the_timetable_stores_this_month_before_asking_for_the_next() {
    let w = signed_in(&[], false);
    w.context.run("six.status").unwrap();
    w.six.paths();
    // November wasn't recorded: SIX answers 404 for it, after October was stored.
    let error = w.context.run("six.schedule").unwrap_err();
    assert_eq!(error.kind, ErrorKind::Failed);
    let paths = w.six.paths();
    assert_eq!(paths.len(), 2);
    assert!(
        paths[0].ends_with("?bulan=202610") && paths[1].ends_with("?bulan=202611"),
        "{paths:?}"
    );
    let schedule = w.context.get::<ds::SixSchedule>().unwrap();
    assert_eq!(schedule.len(), 22);
    let pl3002 = schedule.iter().find(|s| s.id == "2194342").unwrap();
    assert_eq!(
        serde_json::to_value(pl3002).unwrap(),
        json!({ "id": "2194342", "courseCode": "PL3002", "courseName": "Ekonomi dan Inovasi dalam Perencanaan",
                "start": 1_791_421_200_000.0, "end": 1_791_428_400_000.0, "activity": "Kuliah", "room": "R.SG PWK LT.6" })
    );
    assert_eq!(
        w.context.get::<ds::SixScheduleMonths>().unwrap(),
        ["2026-10"]
    );
    assert_eq!(w.context.get::<ds::SixScheduleUnread>().unwrap(), []);
}

#[test]
fn signing_in_reads_each_record_from_a_page_each() {
    let w = signed_in(&[], false);
    w.context.run("six.status").unwrap();
    w.six.paths();
    for feed in ["six.transcript", "six.curriculum", "six.krs", "six.bills"] {
        w.context.run(feed).unwrap();
    }
    assert_eq!(
        w.six.paths(),
        [
            "/app/mahasiswa:18223901/statusmhs/transkrip/historis/2021000001",
            "/app/mahasiswa:18223901/statusmhs/transkrip/kurikulum/2021000001",
            "/app/mahasiswa:18223901/kurikulum/kurikulum/list",
            "/app/mahasiswa:18223901/kurikulum/kurikulum/1047/struktur",
            "/app/mahasiswa:18223901/statusmhs/program-integrasi/riwayat/2021000001",
            "/app/mahasiswa:18223901+2026-1/registrasi/rencanastudi/2021000001",
            "/app/mahasiswa:18223901/keuangan",
        ]
    );
    let transcript = w.context.get::<ds::SixTranscript>().unwrap();
    assert_eq!(transcript.terms.len(), 7);
    assert_eq!(
        (
            transcript.ipk.six,
            transcript.ipk.computed,
            transcript.ipk.agrees
        ),
        (Some(3.26), Some(3.26), true)
    );
    let progress = w.context.get::<ds::SixProgress>().unwrap();
    assert_eq!(
        (
            progress.ipk,
            progress.sks_passed,
            progress.entry_term.as_deref()
        ),
        (Some(3.26), Some(125.0), Some("2023-1"))
    );
    let curriculum = w.context.get::<ds::SixCurriculum>().unwrap().unwrap();
    assert_eq!(
        curriculum.name,
        "Kurikulum 2024 - Sarjana Sistem dan Teknologi Informasi"
    );
    assert_eq!(
        (
            curriculum.year,
            curriculum.graduation_sks,
            curriculum.semesters
        ),
        (2024.0, Some(144.0), Some(8.0))
    );
    assert_eq!(
        (
            curriculum.program.code.as_deref(),
            curriculum.program.faculty.as_deref()
        ),
        (Some("182"), Some("STEI"))
    );
    assert_eq!(curriculum.required.len(), 45);
    assert_eq!(curriculum.registrations.len(), 1);
    assert_eq!(curriculum.registrations[0].name, "Sistem Informasi Cerdas");
    assert_eq!(
        curriculum.registrations[0].status.as_deref(),
        Some("On Progress")
    );
    let krs = w.context.get::<ds::SixKrs>().unwrap();
    assert_eq!((krs.term.as_str(), krs.sks), ("2026-1", Some(14.0)));
    assert_eq!(serde_json::to_value(krs.state).unwrap(), "official");
    let bill = w
        .context
        .get::<ds::SixBills>()
        .unwrap()
        .into_iter()
        .find(|b| b.term == "2026-1")
        .unwrap();
    assert_eq!(
        (
            serde_json::to_value(bill.status).unwrap(),
            bill.due_date.as_deref()
        ),
        (json!("paid"), Some("2026-08-24"))
    );
    // Nothing was left out of any of them.
    assert_eq!(w.context.get_value("six.skipped"), None);
}

#[test]
fn a_record_page_whose_layout_changed_says_so_and_keeps_the_last_data() {
    let w = signed_in(&[], false);
    w.context.run("six.status").unwrap();
    w.context.run("six.bills").unwrap();
    let before = w.context.get::<ds::SixBills>().unwrap();
    w.six.edit(|path, html| {
        if path.ends_with("/keuangan") {
            html.replace("class=\"warning\"", "class=\"x\"")
        } else {
            html
        }
    });
    let error = w.context.run("six.bills").unwrap_err();
    assert_eq!(
        (error.kind, error.message.as_str()),
        (
            ErrorKind::VendorChanged,
            "SIX finance page: no table of bills"
        )
    );
    assert_eq!(w.context.get::<ds::SixBills>(), Some(before));
}

#[test]
fn a_row_left_out_is_kept_in_six_skipped_and_a_read_without_it_clears_it() {
    let w = signed_in(&[], false);
    w.six
        .edit(|_, html| html.replace("<td>KU5014</td>", "<td>KU-5014</td>"));
    w.context.run("six.status").unwrap();
    assert_eq!(w.context.get::<ds::SixCourses>().unwrap().len(), 4);
    let skipped = w.context.get_value("six.skipped").unwrap();
    assert_eq!(
        skipped["six.courses"][0]["why"],
        "SIX statusmhs: course 3 has no course code"
    );
    w.six.edit(|_, html| html);
    w.context.run("six.status").unwrap();
    assert_eq!(w.context.get::<ds::SixCourses>().unwrap().len(), 5);
    assert_eq!(w.context.get_value("six.skipped"), Some(json!({})));
}

fn class_on_now() -> ClassSession {
    ClassSession {
        id: "2194342".into(),
        course_code: "PL3002".into(),
        course_name: "Ekonomi dan Inovasi dalam Perencanaan".into(),
        start: (NOW - 3_600_000) as f64,
        end: (NOW + 3_600_000) as f64,
        activity: "Kuliah".into(),
        room: None,
        no_meeting: None,
    }
}

#[test]
fn finds_sixs_button_and_only_one_that_can_be_pressed() {
    assert!(shows_check_in(
        "<form method=\"post\"><button type=\"submit\" class=\"btn btn-primary\">\n  Tandai   Hadir\n</button></form>"
    ));
    assert!(shows_check_in(
        "<a class=\"btn btn-primary\" href=\"/hadir\">Tandai Hadir</a>"
    ));
    assert!(shows_check_in(
        "<input type=\"submit\" value=\"Tandai Hadir\">"
    ));
    assert!(!shows_check_in(
        "<button class=\"btn\" disabled>Tandai Hadir</button>"
    ));
    assert!(!shows_check_in(
        "<a class=\"btn disabled\">Tandai Hadir</a>"
    ));
    assert!(!shows_check_in(
        "<table><tr><th>Kehadiran</th><td>Hadir</td></tr></table>"
    ));
    assert!(!shows_check_in("<p>Tandai Hadir dibuka oleh dosen.</p>"));
}

#[test]
fn knows_open_then_gone_once_it_went() {
    let waiting = next_check_in(None, false, 1.0);
    assert_eq!(
        waiting,
        SixCheckIn {
            state: SixCheckInState::Waiting,
            since: 1.0,
            pressed_at: None
        }
    );
    assert_eq!(next_check_in(Some(&waiting), false, 2.0), waiting);
    let open = next_check_in(Some(&waiting), true, 3.0);
    assert_eq!(
        open,
        SixCheckIn {
            state: SixCheckInState::Open,
            since: 3.0,
            pressed_at: None
        }
    );
    assert_eq!(next_check_in(Some(&open), true, 4.0), open);
    assert_eq!(
        next_check_in(Some(&open), false, 5.0),
        SixCheckIn {
            state: SixCheckInState::Gone,
            since: 5.0,
            pressed_at: None
        }
    );
}

#[test]
fn reads_a_class_popup_only_while_the_class_is_on_the_way_the_timetable_asks() {
    let mut later = class_on_now();
    later.id = "2".into();
    later.start += 86_400_000.0;
    later.end += 86_400_000.0;
    let popup = Arc::new(Popup(Recorded::new()));
    let context = MemoryContext::new(popup.clone(), Arc::new(JumpClock(Mutex::new(NOW))));
    context.put("six.student", serde_json::to_value(student()).unwrap());
    context.put(
        "six.schedule",
        serde_json::to_value(vec![class_on_now(), later]).unwrap(),
    );
    let shared: Arc<dyn SourceContext> = context.clone();
    Six.start(
        shared,
        &json!({ "cookie": "khongguan=pretend-six-session" }),
        true,
    )
    .unwrap();
    context.run("six.checkIn").unwrap();
    assert_eq!(
        popup.0.paths(),
        [
            "/app/mahasiswa:18223901+2026-1/kelas/pertemuan/2194342/mhs/2021000001?returnTo=/app/mahasiswa:18223901%2B2026-1/kelas/jadwal/mahasiswa/2021000001"
        ]
    );
    let seen = context.get::<ds::SixCheckIn>().unwrap();
    assert_eq!(seen["2194342"].state, SixCheckInState::Open);
    assert!(!seen.contains_key("2"));
}

/// Answers a class's popup with a button, and anything else as recorded.
struct Popup(Arc<Recorded>);

impl Transport for Popup {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        if request.url.contains("/kelas/pertemuan/") {
            self.0.paths.lock().unwrap().push(
                request
                    .url
                    .strip_prefix("https://six.itb.ac.id")
                    .unwrap_or("")
                    .to_string(),
            );
            let popup = request
                .headers
                .iter()
                .any(|(k, v)| k == "x-requested-with" && v == "XMLHttpRequest");
            assert!(popup, "asked for the way SIX's own timetable asks");
            return Ok(Response {
                status: 200,
                headers: BTreeMap::new(),
                body: "<button>Tandai Hadir</button>".into(),
                url: request.url.clone(),
            });
        }
        self.0.request(request)
    }
}

#[test]
fn the_differential_entry_point_publishes_normalised_json() {
    let six = Recorded::new();
    let clock = Arc::new(JumpClock(Mutex::new(NOW)));
    let runs = run_six_feeds(
        six,
        clock,
        "khongguan=pretend-six-session",
        BTreeMap::new(),
        false,
        &["six.status", "six.bills"],
        None,
    )
    .unwrap();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].outcome, "ok");
    assert_eq!(runs[1].outcome, "ok");
    let json = runs[1].to_json();
    assert!(
        json.starts_with("{\"asked\":[],\"datasets\":{\"six.bills\":[{\"amount\":"),
        "{}",
        &json[..120]
    );
    // Numbers as JavaScript writes them, keys sorted.
    assert!(json.contains("\"sks\":3") && !json.contains(".0,"));
    assert!(
        runs[0].datasets["six.student"]
            .starts_with("{\"name\":\"Dimas Pratama\",\"nim\":\"18223901\"")
    );
}

/// A popup with the button showing or not, as `shows` says.
struct Button(Mutex<bool>);

impl Transport for Button {
    fn request(&self, request: &Request) -> Result<Response, NetworkError> {
        let body = if *self.0.lock().unwrap() {
            "<button>Tandai Hadir</button>"
        } else {
            "<p>Belum dibuka</p>"
        };
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body: body.into(),
            url: request.url.clone(),
        })
    }
}

fn in_class(shows: bool) -> (Arc<MemoryContext>, Arc<Button>) {
    let button = Arc::new(Button(Mutex::new(shows)));
    let context = MemoryContext::new(button.clone(), Arc::new(JumpClock(Mutex::new(NOW))));
    context.put("six.student", serde_json::to_value(student()).unwrap());
    context.put(
        "six.schedule",
        serde_json::to_value(vec![class_on_now()]).unwrap(),
    );
    let shared: Arc<dyn SourceContext> = context.clone();
    Six.start(
        shared,
        &json!({ "cookie": "khongguan=pretend-six-session" }),
        true,
    )
    .unwrap();
    (context, button)
}

fn press(
    context: &Arc<MemoryContext>,
    meeting: &str,
) -> Option<Result<Value, edunex_engine::errors::EngineError>> {
    let shared: Arc<dyn SourceContext> = context.clone();
    Six.action(
        "checkInPressed",
        shared,
        &json!({ "cookie": "khongguan=x" }),
        &json!({ "meetingId": meeting }),
    )
}

#[test]
fn pressed_in_the_six_window_between_two_looks_is_read_again_at_once_and_said_as_pressed() {
    let (context, _) = in_class(false);
    context.run("six.checkIn").unwrap();
    assert_eq!(
        context.get::<ds::SixCheckIn>().unwrap()["2194342"].state,
        SixCheckInState::Waiting
    );
    assert_eq!(press(&context, "2194342").unwrap().unwrap(), json!({}));
    assert_eq!(
        context.get::<ds::SixCheckIn>().unwrap()["2194342"].pressed_at,
        Some(NOW as f64)
    );
    // The popup and SIX's count, read again at once.
    assert_eq!(
        context.take_asked(&["six.checkIn", "six.status"]),
        ["six.status", "six.checkIn"]
    );
    context.run("six.checkIn").unwrap();
    let seen = &context.get::<ds::SixCheckIn>().unwrap()["2194342"];
    assert_eq!(
        (seen.state, seen.pressed_at),
        (SixCheckInState::Gone, Some(NOW as f64))
    );
}

#[test]
fn pressed_but_six_still_shows_the_button_is_open_without_the_press() {
    let (context, _) = in_class(true);
    press(&context, "2194342").unwrap().unwrap();
    context.run("six.checkIn").unwrap();
    let seen = &context.get::<ds::SixCheckIn>().unwrap()["2194342"];
    assert_eq!((seen.state, seen.pressed_at), (SixCheckInState::Open, None));
}

#[test]
fn a_press_on_no_meeting_or_a_class_not_on_does_nothing_and_a_bad_id_is_refused() {
    let (context, _) = in_class(false);
    press(&context, "999").unwrap().unwrap();
    assert_eq!(context.get_value("six.checkIn"), None);
    let refused = press(&context, "12a").unwrap().unwrap_err();
    assert_eq!(
        (refused.kind, refused.message.as_str()),
        (ErrorKind::Rejected, "Not a SIX meeting")
    );
    let shared: Arc<dyn SourceContext> = context.clone();
    assert!(
        Six.action("somethingElse", shared, &json!({}), &json!({}))
            .is_none()
    );
}

#[test]
fn a_class_six_shows_without_a_link_has_no_tandai_hadir_to_read() {
    let plain = ClassSession {
        no_meeting: Some(edunex_core::model_support::True),
        ..class_on_now()
    };
    assert!(!edunex_engine::sources::six::check_in::checking_in(
        &plain, NOW as f64
    ));
    assert!(edunex_engine::sources::six::check_in::checking_in(
        &class_on_now(),
        NOW as f64
    ));
}
