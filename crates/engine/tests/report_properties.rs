//! Properties of the problem report: nothing of the Student's survives into a report wherever it's planted,
//! and each behavioural fix in the report's history holds (`fix_<sha>_<rule>`: each fails with that fix
//! taken back out).

use edunex_core::models::{
    LogEntry, LogLevel, ProblemReport, ReportAbout, SkippedRow, SourceId, SourceState, SourceStatus,
};
use edunex_engine::alerts::MemoryData;
use edunex_engine::errors::{EngineError, ErrorKind};
use edunex_engine::report::kept::{Kept, KeptKind, pages_for};
use edunex_engine::report::{ReportInput, build_report};
use edunex_engine::sources::source::KeptPage;
use proptest::prelude::*;
use serde_json::json;
use std::path::Path;

fn fixture(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test/fixtures/six")
            .join(name),
    )
    .unwrap()
}

fn build(
    kept: Vec<Kept>,
    data: &MemoryData,
    log: Vec<LogEntry>,
    statuses: Vec<SourceStatus>,
) -> ProblemReport {
    build_report(&ReportInput {
        kept: &kept,
        about: &ReportAbout {
            source: None,
            datasets: None,
        },
        data,
        statuses: &statuses,
        log: &log,
        version: "2.0.0-test",
        now: 0.0,
        seed: 7.0,
    })
}

fn kept(
    feed: &str,
    kind: KeptKind,
    check: &str,
    rows: Vec<SkippedRow>,
    pages: Vec<KeptPage>,
) -> Kept {
    Kept {
        feed: feed.into(),
        kind,
        check: check.into(),
        rows,
        datasets: Vec::new(),
        at: 0.0,
        pages,
        affects: Vec::new(),
        last_good_at: None,
    }
}

fn text_of(report: &ProblemReport) -> String {
    // Every string as it is, and as JSON writes it.
    let json = edunex_core::json::to_string(report).unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut out = json;
    fn strings(value: &serde_json::Value, out: &mut String) {
        match value {
            serde_json::Value::String(s) => {
                out.push('\n');
                out.push_str(s);
            }
            serde_json::Value::Array(items) => items.iter().for_each(|i| strings(i, out)),
            serde_json::Value::Object(map) => map.values().for_each(|v| strings(v, out)),
            _ => {}
        }
    }
    strings(&value, &mut out);
    out
}

// ---------------------------------------------------------------- a made-up Student, planted anywhere

/// A name part no page or fake person uses: capitalised, four letters or more.
fn name_part() -> impl Strategy<Value = String> {
    (
        "[BCDFGHJKLMNPRSTVWZ]",
        "[aeiou]",
        "[bcdfghjklmnprstvwz]",
        "[aeiou]",
        "[bcdfghjklmnprstvwz]{1,2}",
        "(ah|ul|an|ir)",
    )
        .prop_map(|(a, b, c, d, e, f)| format!("{a}{b}{c}{d}{e}{f}"))
}

#[derive(Debug, Clone)]
struct Student {
    parts: Vec<String>,
    nim: String,
    six_id: String,
    email: String,
    phone: String,
    token: String,
}

impl Student {
    fn name(&self) -> String {
        self.parts.join(" ")
    }
    /// Everything of theirs a report must not carry.
    fn secrets(&self) -> Vec<String> {
        let mut out = vec![
            self.name(),
            self.name().to_uppercase(),
            self.parts.join("-"),
            self.parts.join("_").to_lowercase(),
            self.nim.clone(),
            self.six_id.clone(),
            self.email.clone(),
            self.phone.clone(),
            self.token.clone(),
        ];
        out.extend(self.parts.iter().cloned());
        out
    }
}

fn student() -> impl Strategy<Value = Student> {
    (
        prop::collection::vec(name_part(), 2..4),
        // A NIM: program, entry year 15–29, three more.
        ("1[0-9]{2}", "(1[5-9]|2[0-9])", "[0-9]{3}"),
        "20[3-9][0-9]{7}",
        ("[a-z]{4,8}", "[a-z]{3,6}"),
        "08[1-9][0-9]{8}",
        (
            "[A-Za-z0-9_]{10,20}",
            "[A-Za-z0-9_]{10,20}",
            "[A-Za-z0-9_]{8,16}",
        ),
    )
        .prop_filter("not a made-up one", |(_, (p, y, r), ..)| {
            format!("{p}{y}{r}") != "18223901"
        })
        .prop_map(
            |(parts, (program, year, rest), six_id, (local, domain), phone, (a, b, c))| Student {
                parts,
                nim: format!("{program}{year}{rest}"),
                six_id,
                email: format!("{local}.{}@{domain}.co.id", "x"),
                phone,
                token: format!("eyJ{a}.eyJ{b}.{c}"),
            },
        )
}

/// The recorded status page with this Student put in, and each secret planted where `spots` says.
fn status_page(s: &Student, spots: &[usize]) -> String {
    let page = fixture("statusmhs.html")
        .replace("Dimas Pratama", &s.name())
        .replace("18223901", &s.nim)
        .replace("2021000001", &s.six_id);
    let mut page = page;
    let planted = [
        format!("<p>Hubungi {} atau {}</p>", s.email, s.phone),
        format!("<script>var session = \"{}\";</script>", s.token),
        format!("<td>{}</td>", s.name().to_uppercase()),
        format!(
            "<a href=\"/files/Laporan-{}-{}.pdf\">berkas</a>",
            s.parts.join("-"),
            s.nim
        ),
        format!("<span>{}</span>", s.parts.join("_").to_lowercase()),
    ];
    for &spot in spots {
        let at = page.find("</body>").unwrap_or(page.len());
        page.insert_str(at, &planted[spot % planted.len()]);
    }
    page
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// Wherever a Student's name, NIM, SIX id, email, phone or token is planted (a SIX page, an Edunex answer's
    /// fields, the check, the rows, the log, a source's status), none of it is in the report.
    #[test]
    fn nothing_of_the_students_survives_into_a_report(s in student(), spots in prop::collection::vec(0usize..5, 1..6), known in any::<bool>()) {
        let six = KeptPage {
            url: format!("https://six.itb.ac.id/app/mahasiswa:{}/statusmhs", s.nim),
            status: 200,
            body: status_page(&s, &spots),
        };
        let me = json!({
            "id": 123456, "name": s.name(), "username": s.nim, "code": s.nim.parse::<u64>().unwrap(),
            "email": s.email, "phone_number": s.phone, "user_id": 123456,
            "address": "Jl. Tamansari No. 73", "thumbnail": format!("https://cdn-edunex.itb.ac.id/avatar/{}.jpg", s.parts.join("-").to_lowercase()),
            "files": [{ "name": format!("Tugas_{}_{}.pdf", s.nim, s.parts.join("_")), "url": format!("https://edunexstore.blob.core.windows.net/edunex/fixture-{}.pdf?sig=pretend", s.parts.join("-")) }],
            "note": format!("token {} dari {}", s.token, s.name()),
        });
        let edunex = KeptPage { url: "https://api-edunex.cognisia.id/login/me".into(), status: 200, body: me.to_string() };
        let row = SkippedRow { row: format!("{} · {} · PL3002 · {}", s.nim, s.name(), s.email), why: format!("unknown cell for {}", s.nim), blank: None };
        let mut data = MemoryData::default();
        if known {
            data.values.insert("six.student".into(), json!({ "nim": s.nim, "name": s.name(), "studentId": s.six_id, "term": "2026-1", "program": null, "programCode": null }));
            data.values.insert("edunex.account".into(), json!({ "name": s.name(), "nim": s.nim }));
        }
        let report = build(
            vec![
                kept("six.status", KeptKind::Skipped, &format!("rows for {}", s.nim), vec![row], vec![six]),
                kept("edunex.account", KeptKind::Changed, &format!("/login/me: code expected string ({})", s.nim), vec![], vec![edunex]),
            ],
            &data,
            vec![LogEntry { at: 0.0, level: LogLevel::Warn, area: "six".into(), message: format!("read /app/mahasiswa:{}/statusmhs for {} ({})", s.nim, s.name(), s.email) }],
            vec![SourceStatus { source: SourceId::Six, state: SourceState::Changed, updated_at: None, detail: Some(format!("{} {}", s.name(), s.nim)), changed_pages: None, asks: None }],
        );
        let text = text_of(&report);
        for secret in s.secrets() {
            prop_assert!(!text.contains(&secret), "{secret:?} is in the report");
        }
    }

    /// #303 (19b8dfa6): a Student who was also an applicant has that number in SIX's role menu, not shaped like
    /// a NIM; it's made up like theirs, never left in.
    #[test]
    fn fix_19b8dfa6_an_applicants_number_leaves_the_report(applicant in "2[0-9]{7}", nim_tail in "[0-9]{3}") {
        let nim = format!("13522{nim_tail}");
        let role = format!(
            "<li><a href=\"/home?context=calonmhs:{applicant}\"><span class=\"fa fa-user fa-fw\"></span> Calon Mahasiswa\n - {applicant}\n</a></li>"
        );
        let body = fixture("statusmhs.html")
            .replace("18223901", &nim)
            .replace("<ul class=\"dropdown-menu\" role=\"menu\">", &format!("<ul class=\"dropdown-menu\" role=\"menu\">{role}"));
        prop_assume!(body.contains(&format!("context=calonmhs:{applicant}")));
        let report = build(
            vec![kept("six.status", KeptKind::Skipped, "x", vec![], vec![KeptPage {
                url: format!("https://six.itb.ac.id/app/mahasiswa:{nim}/statusmhs"),
                status: 200,
                body,
            }])],
            &MemoryData::default(),
            vec![],
            vec![],
        );
        let page = &report.problems[0].pages[0].body;
        prop_assert!(!page.contains(&applicant));
        prop_assert!(page.contains("context=calonmhs:1822390"));
    }

    /// #301 (7aeb271b): a row cut at its length in the middle of a number loses the half number, which no rule
    /// scrubs: the row ends where its last whole word does, "…" kept.
    #[test]
    fn fix_7aeb271b_a_cut_row_keeps_no_half_number(words in "[a-z]{3,9}( [a-z]{3,9}){2,8}", digits in "[1-9]\\.[0-9]{1,2}") {
        let row = format!("1 - Ganjil · {words} · {digits}…");
        let report = build(
            vec![kept("six.bills", KeptKind::Skipped, "a cell", vec![SkippedRow { row: row.clone(), why: "a cell".into(), blank: None }], vec![])],
            &MemoryData::default(),
            vec![],
            vec![],
        );
        let scrubbed = &report.problems[0].rows[0].row;
        prop_assert_eq!(scrubbed, &format!("1 - Ganjil · {words} · …"));
    }

    /// #276 (8305611f): an Edunex read that goes on past an answer that didn't fit keeps that answer, not the
    /// last one it got.
    #[test]
    fn fix_8305611f_the_edunex_answer_that_failed_is_kept(courses in 2usize..6, failing in 0usize..6) {
        let failing = failing % courses;
        let good = |id: usize| json!({ "data": [], "meta": { "course": id } }).to_string();
        let pages: Vec<KeptPage> = (0..courses)
            .map(|i| KeptPage {
                url: format!("https://api-edunex.cognisia.id/course/tasks?filter%5Bcourse_id%5D%5Bis%5D={i}&page%5Blimit%5D=0"),
                status: 200,
                body: if i == failing { json!({ "data": [{ "id": 1 }] }).to_string() } else { good(i) },
            })
            .collect();
        let path = "/course/tasks";
        let error = edunex_engine::sources::edunex::client::read(path, 200, &pages[failing].body, &edunex_engine::sources::edunex::task_records::COURSE_TASKS)
            .expect_err("that answer doesn't fit");
        prop_assert!(error.kind == ErrorKind::VendorChanged);
        let kept = pages_for("edunex.tasks", &error, pages.clone());
        prop_assert_eq!(kept, vec![pages[failing].clone()]);
    }

    /// #275 (b254fbfb): the Student's name in the file links and file names an Edunex answer carries (joined
    /// with "-" or "_", in capitals or small letters, each part alone) never reaches a report.
    #[test]
    fn fix_b254fbfb_the_students_name_leaves_file_links(parts in prop::collection::vec(name_part(), 2..4), nim in "135(2[0-9])[0-9]{3}") {
        let name = parts.join(" ");
        let task = json!({ "data": { "type": "tasks", "id": "117003", "attributes": { "name": "Tugas 02",
            "answers": [{ "is_sent": true, "task_id": 117003, "files": [
                { "name": format!("1792000000123_Laporan-{}-{nim}.pdf", parts.join("-")), "url": format!("https://edunexstore.blob.core.windows.net/edunex/fixture-production/task/314159/{}.pdf", parts.join("_").to_lowercase()) },
                { "name": format!("Tugas_{nim}_{}.pdf", parts.join("_")) },
                { "name": format!("Revisi {}.pdf", parts[parts.len() - 1]) },
            ] }] } } });
        let mut data = MemoryData::default();
        data.values.insert("edunex.account".into(), json!({ "name": name, "nim": nim }));
        let report = build(
            vec![kept("edunex.tasks", KeptKind::Changed, "/course/tasks: data.attributes.answers.0.files Invalid input", vec![], vec![KeptPage {
                url: "https://api-edunex.cognisia.id/course/tasks/117003".into(),
                status: 200,
                body: task.to_string(),
            }])],
            &data,
            vec![],
            vec![],
        );
        let text = text_of(&report);
        for part in &parts {
            prop_assert!(!text.contains(part.as_str()), "{part} is in the report");
            prop_assert!(!text.contains(&part.to_lowercase()), "{part} in small letters is in the report");
        }
    }
}

#[test]
fn a_change_that_isnt_a_pages_keeps_nothing_of_another_course() {
    // An Edunex error that names no answer the app holds: the last answer from the call it names.
    let pages = vec![
        KeptPage {
            url: "https://api-edunex.cognisia.id/login/me".into(),
            status: 200,
            body: "{}".into(),
        },
        KeptPage {
            url: "https://api-edunex.cognisia.id/course/tasks?x=1".into(),
            status: 200,
            body: "{\"data\":[]}".into(),
        },
    ];
    let error = EngineError::new(ErrorKind::Failed, "/course/tasks: 3 of 5 Tasks didn't read");
    assert_eq!(
        pages_for("edunex.tasks", &error, pages.clone()),
        vec![pages[1].clone()]
    );
}
