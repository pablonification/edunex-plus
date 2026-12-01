//! The bug ledger's rules about SIX's record pages (fees, study plan, grades, curriculum), held as properties
//! over generated pages or the recorded ones changed the ways SIX was seen to write them (`docs/rust/bugs.toml`):
//!
//! - 18d315d4 (#210), 208fce86 (#259): an SPI or IPI row on the fees page is no term's bill.
//! - 81c85c3b (#299): a bill's amount is its own cell's text, not the breakdown table SIX puts under it.
//! - b2c8d231 (#378): a plan with no course picked yet is an empty plan; codes like MB210Y read.
//! - e2bb3021 (#370): a code with an X for any of its last three digits reads as a course code.
//! - 35f8fddb (#297): a grades page before anything is graded reads with blank figures.
//! - 5cd45042 (#336), a4611fb3 (#353): a program with no curriculum in force, none listed, or only scheme panels
//!   the app doesn't read is "none yet", never SIX changing.

use edunex_core::models::{Bill, KrsState};
use edunex_engine::clock::{Clock, Millis};
use edunex_engine::html::parse;
use edunex_engine::http::transport::{NetworkError, Request, Response, Transport};
use edunex_engine::sources::six::Six;
use edunex_engine::sources::six::readers::bills::read_bills;
use edunex_engine::sources::six::readers::common::{course_code, is_course_code, open_page};
use edunex_engine::sources::six::readers::curriculum::{read_curriculum_list, read_schemes};
use edunex_engine::sources::six::readers::krs::read_krs;
use edunex_engine::sources::six::readers::progress::read_progress;
use edunex_engine::sources::skipped::Skipped;
use edunex_engine::sources::source::{MemoryContext, Source, SourceContext};
use proptest::prelude::*;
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

// ------------------------------------------------------------------------------------------- the fees page

/// "10.500.000".
fn rupiah(amount: u64) -> String {
    let digits = amount.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

#[derive(Debug, Clone)]
struct BillRow {
    year: u16,
    semester: u8,
    amount: u64,
    paid: u64,
    /// How SIX worked the amount out, in a small table under it (#299).
    breakdown: Option<(u8, u8)>,
}

#[derive(Debug, Clone)]
struct OneOff {
    /// Which year it sits under, and after how many of that year's bills.
    year_at: usize,
    after: usize,
    name: &'static str,
    amount: u64,
}

fn bill_rows() -> impl Strategy<Value = Vec<BillRow>> {
    prop::collection::btree_set((2019u16..2027, 1u8..=3), 1..7).prop_flat_map(|terms| {
        let n = terms.len();
        (
            Just(terms.into_iter().collect::<Vec<_>>()),
            prop::collection::vec(
                (
                    0u64..20_000,
                    0u64..20_000,
                    prop::option::of((1u8..=100, 1u8..=24)),
                ),
                n,
            ),
        )
            .prop_map(|(terms, money)| {
                terms
                    .into_iter()
                    .zip(money)
                    .map(|((year, semester), (amount, paid, breakdown))| BillRow {
                        year,
                        semester,
                        amount: amount * 1000,
                        paid: paid.min(amount) * 1000,
                        breakdown,
                    })
                    .collect()
            })
    })
}

fn one_offs(names: &'static [&'static str]) -> impl Strategy<Value = Vec<OneOff>> {
    prop::collection::vec(
        (
            0usize..8,
            0usize..4,
            prop::sample::select(names),
            1u64..60_000,
        )
            .prop_map(|(year_at, after, name, amount)| OneOff {
                year_at,
                after,
                name,
                amount: amount * 1000,
            }),
        0..4,
    )
}

fn bill_tr(label: &str, amount: &str, paid: &str, due: &str) -> String {
    format!(
        "<tr><td><strong>\n                {label}            </strong></td><td class=\"text-right\">\n                            {amount}\n            \n                                </td><td class=\"text-right\">\n                            {paid}\n                    </td><td class=\"text-left\">\n                    {due}\n                </td><td class=\"text-center\"><a href=\"#\" class=\"btn_kode\"><strong><i class=\"fa fa-info-circle\"></i></strong></a></td></tr>"
    )
}

/// A bill row's cell SIX wrote in a way the app can't read: which bill (by its place), which cell (0 its term,
/// 1 the amount, 2 the payment, 3 the deadline), and what it says.
type Odd = Option<(usize, u8, String)>;

/// The fees page with `bills`, the one-off fees in `extra` among them, and each bill's breakdown when `breakdowns`.
fn fees_page(bills: &[BillRow], extra: &[OneOff], breakdowns: bool) -> String {
    fees_page_with(bills, extra, breakdowns, &None, HEADER_ID)
}

const HEADER_ID: &str = "<th class='text-left'>Semester</th><th class='text-right'>Tagihan (Rp)</th><th class='text-right'>Pembayaran (Rp)</th><th class='text-left'>Batas Pembayaran</th><th class='text-center'>Petunjuk</th>";
/// The header as a Student's page wrote it in English labels (#225).
const HEADER_EN: &str = "<th class='text-left'>Term</th><th class='text-right'>Invoice (Rp)</th><th class='text-right'>Payment (Rp)</th><th class='text-left'>Payment Due Date</th><th class='text-center'>Petunjuk</th>";

fn fees_page_with(
    bills: &[BillRow],
    extra: &[OneOff],
    breakdowns: bool,
    odd: &Odd,
    header: &str,
) -> String {
    let mut place = 0usize;
    let mut years: BTreeMap<u16, Vec<&BillRow>> = BTreeMap::new();
    for bill in bills {
        years.entry(bill.year).or_default().push(bill);
    }
    let mut rows = String::new();
    for (y, (year, bills)) in years.iter().enumerate() {
        rows.push_str(&format!(
            "<tr class=\"warning\"><th colspan=\"99\">\n                            Tahun {year} / {}\n                        </th></tr>",
            year + 1
        ));
        for at in 0..=bills.len() {
            for one in extra
                .iter()
                .filter(|o| o.year_at % years.len() == y && o.after.min(bills.len()) == at)
            {
                rows.push_str(&bill_tr(
                    one.name,
                    &rupiah(one.amount),
                    &rupiah(one.amount),
                    &format!("20 Agu {year}"),
                ));
            }
            let Some(bill) = bills.get(at) else { break };
            let label = [
                "1&nbsp;-&nbsp;Ganjil",
                "2&nbsp;-&nbsp;Genap",
                "3&nbsp;-&nbsp;Pendek",
            ][usize::from(bill.semester - 1)];
            let mut amount = rupiah(bill.amount);
            if let (true, Some((share, sks))) = (breakdowns, bill.breakdown) {
                amount.push_str(&format!(
                    "<table class=\"table table-condensed table-striped\"><tr><th>Pengali</th><td>{share}%</td></tr><tr><th>Mata Kuliah</th><td>{sks} SKS</td></tr><tr><th>Matakuliah Kategori TA Untuk BPP 50%</th><td><span class=\"text-danger\"><i class=\"fa fa-fw fa-times\"></i></span></td></tr></table>"
                ));
            }
            let mut cells = [
                label.to_string(),
                amount,
                rupiah(bill.paid),
                format!("20 Agu {year}"),
            ];
            if let Some((at, cell, junk)) = odd
                && *at == place
            {
                cells[usize::from(*cell)] = junk.clone();
            }
            place += 1;
            rows.push_str(&bill_tr(&cells[0], &cells[1], &cells[2], &cells[3]));
        }
    }
    format!(
        "<!DOCTYPE html><html><head><title>SIX</title></head><body><a href=\"/logout\">Logout</a><div class=\"panel panel-default\"><div class=\"table-responsive\"><table class=\"table table-striped\"><tr>{header}</tr><tbody>{rows}</tbody></table></div></div></body></html>"
    )
}

/// Reads a fees page: its bills, and the rows it noted it couldn't read.
fn bills_of(page: &str) -> (Vec<Bill>, usize) {
    let skipped = Skipped::new();
    let bills = read_bills(page, &skipped).unwrap_or_else(|e| panic!("{}", e.message));
    (bills, skipped.rows().len())
}

/// Every term's bill, as billed, and nothing else.
fn holds_every_term(bills: &[Bill], rows: &[BillRow]) -> Result<(), TestCaseError> {
    let mut want: Vec<(String, Option<f64>, Option<f64>)> = rows
        .iter()
        .map(|r| {
            (
                format!("{}-{}", r.year, r.semester),
                Some(r.amount as f64),
                Some(r.paid as f64),
            )
        })
        .collect();
    want.sort_by(|a, b| a.0.cmp(&b.0));
    let got: Vec<(String, Option<f64>, Option<f64>)> = bills
        .iter()
        .map(|b| (b.term.clone(), b.amount, b.paid))
        .collect();
    prop_assert_eq!(got, want);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// 18d315d4: an SPI row (the development fee paid once on entry), wherever it sits, is no term's bill: the
    /// terms read as they would without it, nothing noted, never "SIX changed".
    #[test]
    fn fix_18d315d4_an_spi_row_on_the_fees_page_is_no_terms_bill(bills in bill_rows(), spi in one_offs(&["SPI"])) {
        let (read, noted) = bills_of(&fees_page(&bills, &spi, false));
        prop_assert_eq!(noted, 0);
        holds_every_term(&read, &bills)?;
        prop_assert_eq!(read, bills_of(&fees_page(&bills, &[], false)).0);
    }

    /// 208fce86: the same for an IPI row, the one-off fee some intakes pay instead of SPI.
    #[test]
    fn fix_208fce86_an_ipi_row_on_the_fees_page_is_no_terms_bill(bills in bill_rows(), ipi in one_offs(&["IPI", "SPI"])) {
        let (read, noted) = bills_of(&fees_page(&bills, &ipi, false));
        prop_assert_eq!(noted, 0);
        holds_every_term(&read, &bills)?;
        prop_assert_eq!(read, bills_of(&fees_page(&bills, &[], false)).0);
    }

    /// 81c85c3b: a bill whose cell also shows how it was worked out (multiplier, SKS, …) reads its amount alone,
    /// the same bill as without the breakdown, nothing noted.
    #[test]
    fn fix_81c85c3b_a_bill_reads_its_own_amount_not_the_breakdown_under_it(bills in bill_rows()) {
        let (read, noted) = bills_of(&fees_page(&bills, &[], true));
        prop_assert_eq!(noted, 0);
        holds_every_term(&read, &bills)?;
        prop_assert_eq!(read, bills_of(&fees_page(&bills, &[], false)).0);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// 7b50ec47: a bill's amount, payment or deadline written in a way the app can't read, and a header in the
    /// English labels a Student's page used, leave that one detail blank and the bill kept (its status not
    /// known when the amount or payment is blank), the row noted once; every other bill reads as it was.
    #[test]
    fn fix_7b50ec47_a_cell_written_another_way_blanks_that_detail_and_keeps_the_row(
        bills in bill_rows(), at in any::<prop::sample::Index>(), cell in 1u8..4, junk in "(lunas|Rp ?\\?|[a-z]{2,8}|[0-9]{1,2}%)", english in any::<bool>(),
    ) {
        let at = at.index(bills.len());
        let odd: Odd = Some((at, cell, junk.clone()));
        let header = if english { HEADER_EN } else { HEADER_ID };
        let skipped = Skipped::new();
        let read = read_bills(&fees_page_with(&bills, &[], false, &odd, header), &skipped).map_err(|e| e.message);
        prop_assert!(read.is_ok(), "{:?}", read.err());
        let read = read.unwrap();
        let (whole, _) = bills_of(&fees_page(&bills, &[], false));
        prop_assert_eq!(read.len(), whole.len());
        // The odd bill, by its term (bills are read oldest first; the page lists them by year).
        let mut order: Vec<&BillRow> = bills.iter().collect();
        order.sort_by_key(|b| b.year);
        let term = format!("{}-{}", order[at].year, order[at].semester);
        for (bill, was) in read.iter().zip(&whole) {
            if bill.term != term {
                prop_assert_eq!(bill, was);
                continue;
            }
            prop_assert_eq!(bill.amount.is_none(), cell == 1 || was.amount.is_none());
            prop_assert_eq!(bill.paid.is_none(), cell == 2 || was.paid.is_none());
            prop_assert_eq!(bill.due_date.is_none(), cell == 3);
            if cell != 3 {
                prop_assert_eq!(bill.status, edunex_core::models::BillStatus::Unknown);
            }
        }
        let rows = skipped.rows();
        prop_assert_eq!(rows.len(), 1, "{:?}", rows);
        prop_assert_eq!(rows[0].blank, Some(true));
    }

    /// 064a4b70: one bill row the app doesn't recognise (its term written another way) is left out and named
    /// with what it shows; the rest of the page still reads, every other bill as it was.
    #[test]
    fn fix_064a4b70_one_unrecognised_row_is_skipped_and_named_and_the_rest_shows(
        bills in bill_rows(), at in any::<prop::sample::Index>(), junk in "(Semester ganjil|Gasal|[A-Z][a-z]{2,8}|\\?)",
    ) {
        prop_assume!(bills.len() >= 2);
        let at = at.index(bills.len());
        let skipped = Skipped::new();
        let read = read_bills(&fees_page_with(&bills, &[], false, &Some((at, 0, junk.clone())), HEADER_ID), &skipped).map_err(|e| e.message);
        prop_assert!(read.is_ok(), "{:?}", read.err());
        let read = read.unwrap();
        let mut order: Vec<&BillRow> = bills.iter().collect();
        order.sort_by_key(|b| b.year);
        let term = format!("{}-{}", order[at].year, order[at].semester);
        let (whole, _) = bills_of(&fees_page(&bills, &[], false));
        let others: Vec<&Bill> = whole.iter().filter(|b| b.term != term).collect();
        prop_assert_eq!(read.iter().collect::<Vec<_>>(), others);
        let rows = skipped.rows();
        prop_assert_eq!(rows.len(), 1, "{:?}", rows);
        prop_assert_eq!(rows[0].blank, None);
        prop_assert!(rows[0].row.contains(junk.trim()), "{:?}", rows[0]);
    }
}

// ------------------------------------------------------------------------------------------------ codes

/// Two letters, the year digit, then three of digit or X/Y/Z, at least one a letter when `placeholder`.
fn code(placeholder: &'static str) -> impl Strategy<Value = String> {
    (
        "[A-Z]{2}",
        0u8..10,
        prop::collection::vec(
            prop_oneof![
                3 => (0u8..10).prop_map(|d| char::from(b'0' + d)),
                1 => prop::sample::select(placeholder.chars().collect::<Vec<_>>()),
            ],
            3,
        ),
    )
        .prop_map(|(letters, year, rest)| {
            format!("{letters}{year}{}", rest.into_iter().collect::<String>())
        })
}

/// What SIX writes in a cell around a code: its curriculum suffix in a muted span.
fn code_cell(code: &str) -> String {
    format!("<table><tr><td> {code} <span class=\"text-muted\">-24</span></td></tr></table>")
}

fn reads_as_code(code: &str) -> bool {
    let html = code_cell(code);
    let doc = parse(&html);
    let skipped = Skipped::new();
    let page = open_page(&doc, "curriculum structure", &skipped);
    let cell = doc.root().find("td").first().unwrap();
    course_code(&page, cell, "course code").is_ok_and(|read| read == code)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// e2bb3021: a code with an X for any of its last three digits ("AE40X0", "WI201X", "KL4XX0") reads as the
    /// course code it is; a code with any other letter there, or an X for the year digit, doesn't.
    #[test]
    fn fix_e2bb3021_a_code_with_an_x_for_any_digit_after_the_year_reads_as_a_course(code in code("X"), other in "[A-WZ]", at in 3usize..6) {
        prop_assert!(is_course_code(&code), "{}", code);
        prop_assert!(reads_as_code(&code), "{}", code);
        let mut bad: Vec<char> = code.chars().collect();
        bad[2] = 'X';
        let bad: String = bad.into_iter().collect();
        prop_assert!(!is_course_code(&bad), "{}", bad);
        let mut odd: Vec<char> = code.chars().collect();
        if other != "Y" && other != "Z" {
            odd[at] = other.chars().next().unwrap();
            let odd: String = odd.into_iter().collect();
            prop_assert!(!is_course_code(&odd), "{}", odd);
        }
    }
}

// ------------------------------------------------------------------------------------------- the study plan

const NOTE_PANEL: &str = "<div class=\"panel-body\"><div class=\"alert alert-warning\">\n                Belum ada mata kuliah yang diambil\n            </div></div>";

/// The recorded plan, its course table holding `courses` (none: the note SIX shows in its place, #371).
fn plan_page(courses: &[(String, u8)], spaces: &str) -> String {
    let page = fixture("registrasi-rencanastudi-2021000001.html");
    let start = page.find("<div class=\"table-responsive\"><table class=\"table table-striped\"><thead><tr><th>Kode</th>").expect("the course table");
    let end = start + page[start..].find("</table></div>").unwrap() + "</table></div>".len();
    let middle = if courses.is_empty() {
        NOTE_PANEL.replace("\n                Belum", &format!("{spaces}Belum"))
    } else {
        let rows: String = courses
            .iter()
            .map(|(code, sks)| format!("<tr ><td> {code} </td><td> Mata Kuliah {code} </td><td class=\"text-center\"> 01 </td><td class=\"text-center\"> {sks} </td><td class=\"text-center\"><i class=\"fa fa-check fa-fw text-success\" aria-hidden=\"true\" title=\"Disetujui\"></i></td></tr>"))
            .collect();
        let total: u32 = courses.iter().map(|(_, s)| u32::from(*s)).sum();
        format!(
            "<div class=\"table-responsive\"><table class=\"table table-striped\"><thead><tr><th>Kode</th><th>Mata Kuliah</th><th class=\"text-center\">Kelas</th><th class=\"text-center\">SKS </th><th class=\"text-center\">Disetujui</th></tr></thead><tbody>{rows}<tr><td colspan=\"3\"></td><th class=\"text-center\">{total} </th><th></th></tr></tbody></table></div>"
        )
    };
    format!("{}{middle}{}", &page[..start], &page[end..])
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// b2c8d231: a plan whatever courses it holds reads them all, and one with no course picked yet (SIX's note
    /// where the table goes) is the same plan with no courses and 0 SKS, nothing noted, never "SIX changed"; a
    /// code SIX writes with X, Y or Z for a digit ("MB210Y") reads as a course code.
    #[test]
    fn fix_b2c8d231_a_plan_with_no_course_picked_yet_is_empty_and_codes_like_mb210y_read(
        courses in prop::collection::vec(("[A-Z]{2}[1-5][0-9]{3}", 1u8..5), 0..6), spaces in "[ \n\t]{0,20}", slot in code("XYZ"),
    ) {
        let skipped = Skipped::new();
        let plan = read_krs(&plan_page(&courses, &spaces), &skipped).unwrap_or_else(|e| panic!("{}", e.message));
        prop_assert!(skipped.rows().is_empty());
        let read: Vec<(String, Option<f64>)> = plan.courses.iter().map(|c| (c.code.clone(), c.sks)).collect();
        let want: Vec<(String, Option<f64>)> = courses.iter().map(|(c, s)| (c.clone(), Some(f64::from(*s)))).collect();
        prop_assert_eq!(read, want);
        prop_assert_eq!(plan.sks, Some(courses.iter().map(|(_, s)| f64::from(*s)).sum()));
        let whole = read_krs(&fixture("registrasi-rencanastudi-2021000001.html"), &Skipped::new()).unwrap();
        prop_assert_eq!(&plan.term, &whole.term);
        prop_assert_eq!(plan.state, whole.state);
        prop_assert_ne!(plan.state, KrsState::NotSent);
        prop_assert!(reads_as_code(&slot), "{}", slot);
    }
}

// --------------------------------------------------------------------------------------------- the grades page

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// 35f8fddb: before anything is graded SIX writes a stage's name without its figures and leaves the IPK
    /// empty. Any of those, alone or together, reads: that stage's figures and the IPK blank, nothing noted, the
    /// rest as it was.
    #[test]
    fn fix_35f8fddb_a_grades_page_before_anything_is_graded_reads_with_blank_figures(
        first in any::<bool>(), second in any::<bool>(), ipk in any::<bool>(), spaces in "[ \n]{0,6}",
    ) {
        let whole = fixture("statusmhs-transkrip-kurikulum-2021000001.html");
        let mut page = whole.clone();
        if first {
            page = page.replacen(" (IP 3.81 / SKS Lulus 18)", &spaces, 1);
        }
        if second {
            page = page.replacen(" (IP 3.18 / SKS Lulus 107)", &spaces, 1);
        }
        if ipk {
            page = page.replacen("<span title=\"dari 125 SKS\">3.26</span>", &format!("<span title=\"dari 0 SKS\">{spaces}</span>"), 1);
        }
        let skipped = Skipped::new();
        let (progress, _) = read_progress(&page, &skipped).unwrap_or_else(|e| panic!("{}", e.message));
        prop_assert!(skipped.rows().is_empty());
        let (was, _) = read_progress(&whole, &Skipped::new()).unwrap();
        prop_assert_eq!(progress.stages.len(), was.stages.len());
        for (i, (stage, was)) in progress.stages.iter().zip(&was.stages).enumerate() {
            let blank = [first, second][i.min(1)];
            prop_assert_eq!(&stage.name, &was.name);
            prop_assert_eq!(stage.ip.six.is_none(), blank);
            prop_assert_eq!(stage.sks_passed.is_none(), blank);
            prop_assert_eq!(&stage.semesters, &was.semesters);
        }
        prop_assert_eq!(progress.ipk.is_none(), ipk);
    }
}

// ------------------------------------------------------------------------------------------------ curriculum

/// SIX serving the recorded pages, with some pages replaced.
struct Recorded {
    edits: BTreeMap<&'static str, String>,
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
            p if p.ends_with("/kurikulum/kurikulum/list") => "kurikulum-kurikulum-list.html",
            p if p.ends_with("/1047/struktur") => "kurikulum-kurikulum-1047-struktur.html",
            p if p.contains("/program-integrasi/riwayat/") => {
                "statusmhs-program-integrasi-riwayat-2021000001.html"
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
        let body = self
            .edits
            .get(file)
            .cloned()
            .unwrap_or_else(|| fixture(file));
        Ok(Response {
            status: 200,
            headers: BTreeMap::new(),
            body,
            url: request.url.clone(),
        })
    }
}

/// Runs the curriculum feed against SIX with `edits`: its dataset, or the error's kind and message.
fn curriculum_feed(edits: BTreeMap<&'static str, String>) -> Result<Value, String> {
    let six = Arc::new(Recorded { edits });
    let context = MemoryContext::new(six, Arc::new(JumpClock(Mutex::new(1_791_424_800_000))));
    let shared: Arc<dyn SourceContext> = context.clone();
    Six.start(
        shared,
        &json!({ "cookie": "khongguan=pretend-six-session" }),
        false,
    )
    .unwrap();
    context
        .run("six.curriculum")
        .map_err(|e| format!("{:?}: {}", e.kind, e.message))?;
    Ok(context
        .datasets()
        .get("six.curriculum")
        .cloned()
        .unwrap_or(Value::Null))
}

/// The recorded list of curricula, its rows `marks` long (the first rows repeated with other years), each ✓ or ✗.
fn curriculum_list(marks: &[bool]) -> String {
    let page = fixture("kurikulum-kurikulum-list.html");
    let start = page.find("<tbody>").unwrap() + "<tbody>".len();
    let end = page[start..].find("</tbody>").unwrap() + start;
    let first = &page[start..start + page[start..].find("</tr>").unwrap() + "</tr>".len()];
    let yes = "<span class=\"text-success\"><i class=\"fa fa-fw fa-check\"></i></span>";
    let no = "<span class=\"text-danger\"><i class=\"fa fa-fw fa-times\"></i></span>";
    assert!(first.contains(yes));
    let rows: String = marks
        .iter()
        .enumerate()
        .map(|(i, active)| {
            first
                .replace(yes, if *active { yes } else { no })
                .replace(">2024<", &format!(">{}<", 2024 - 5 * i))
                .replace("Kurikulum 2024", &format!("Kurikulum {}", 2024 - 5 * i))
        })
        .collect();
    format!("{}{rows}{}", &page[..start], &page[end..])
}

/// The scheme panels SIX shows that the app doesn't read (Outbound Mobility; the integrated programs).
const UNREAD_PANELS: [&str; 3] = [
    "<div class=\"panel panel-primary\"><div class=\"panel-heading\"><div class=\"panel-title\">Outbound Mobility</div></div><div class=\"table-responsive\"><table class=\"table table-striped\"><thead><tr><th></th><th>Kategori</th></tr></thead><tbody><tr><td colspan=\"99\" class=\"text-center text-muted\">Tidak ada data.</td></tr></tbody></table></div><div class=\"panel-footer text-right\"><a class=\"btn btn-primary\" href=\"/app/mahasiswa:18223901/mobility/outbound/add\"> Pendaftaran Outbound Mobility </a></div></div>",
    "<div class=\"panel panel-primary\"><div class=\"panel-heading\">Program Integrasi Magister Doktor (PIMD)</div><div class=\"panel-body\"><p>Anda belum terdaftar sebagai peserta Program Integrasi Magister Doktor.</p></div></div>",
    "<div class=\"panel panel-primary\"><div class=\"panel-heading\">Program Integrasi Sarjana Magister (PISM)</div><div class=\"panel-body\"><p>Anda belum terdaftar.</p></div></div>",
];

fn schemes_page(panels: &[usize]) -> String {
    let body: String = panels.iter().map(|i| UNREAD_PANELS[*i]).collect();
    format!(
        "<!DOCTYPE html><html><body><a href=\"/logout\">Logout</a><div class=\"container\">{body}</div></body></html>"
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// 5cd45042: a program whose every listed curriculum SIX marks ✗ (a first-year program's, before the Student
    /// picks a major) has no curriculum: the feed reads none, never "SIX changed". One ✓ among them is read.
    #[test]
    fn fix_5cd45042_a_program_with_every_curriculum_out_of_force_has_none(marks in prop::collection::vec(any::<bool>(), 1..5)) {
        let read = curriculum_feed(BTreeMap::from([("kurikulum-kurikulum-list.html", curriculum_list(&marks))]));
        if marks.iter().any(|m| *m) {
            let curriculum = read.unwrap();
            prop_assert!(curriculum.is_object(), "{curriculum}");
        } else {
            prop_assert_eq!(read, Ok(Value::Null));
        }
    }

    /// a4611fb3: a program SIX lists no curriculum for yet ("Belum ada kurikulum yang dibuat.") reads as none,
    /// and a scheme page holding only panels the app doesn't read, in any number and order, is no registration;
    /// never "SIX changed".
    #[test]
    fn fix_a4611fb3_no_curriculum_listed_or_only_unread_scheme_panels_reads_as_none(
        panels in prop::collection::vec(0usize..UNREAD_PANELS.len(), 1..5), spaces in "[ \n]{0,8}",
    ) {
        let none = fixture("report-tpb-no-curriculum-kurikulum-kurikulum-list.html")
            .replace(" Belum ada kurikulum yang dibuat. ", &format!("{spaces}Belum ada kurikulum yang dibuat.{spaces}"));
        prop_assert_eq!(read_curriculum_list(&none, &Skipped::new()).map_err(|e| e.message), Ok(vec![]));
        prop_assert_eq!(curriculum_feed(BTreeMap::from([("kurikulum-kurikulum-list.html", none)])), Ok(Value::Null));

        let page = schemes_page(&panels);
        prop_assert_eq!(read_schemes(&page, &Skipped::new()).map_err(|e| e.message), Ok(vec![]));
        let curriculum = curriculum_feed(BTreeMap::from([("statusmhs-program-integrasi-riwayat-2021000001.html", page)])).unwrap();
        prop_assert_eq!(&curriculum["registrations"], &json!([]));
    }
}
