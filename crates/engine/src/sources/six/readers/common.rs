//! What the SIX record readers share (`readers/records-common.ts`): opening a page, the rows and cells of one
//! table, its columns by their labels, SIX's numbers, days and WIB times, term codes, and the checks that turn
//! a layout the app doesn't know into "SIX changed something".
//!
//! What says which row it is (a course's code and name, a bill's term) and what holds the rows stay strict:
//! a row whose code can't be read is left out and kept in the page's `skipped`, so the rest still reads. Any
//! other cell the app can't read is left blank and the row noted (ADR 0011): a surprise costs a cell.
//!
//! Columns are found by their labels, in Indonesian or English on any page, so a column the app doesn't know
//! is passed over and SIX's order doesn't matter. On SIX's English variant, whose labels were never
//! recorded, a label the app doesn't know is taken from where the recorded page has it.

use crate::clock::Millis;
use crate::errors::{EngineError, ErrorKind};
use crate::html::{Document, Node, clean};
use crate::sources::six::dates::utc;
use crate::sources::skipped::Skipped;
use regex::Regex;
use std::collections::BTreeSet;
use std::sync::LazyLock;

pub type Result<T> = std::result::Result<T, EngineError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Id,
    En,
}

/// A page being read: its tree, its language (from SIX's language switch), its name for messages, and
/// where the rows it leaves out go.
#[derive(Clone, Copy)]
pub struct Page<'d> {
    pub doc: &'d Document,
    pub lang: Lang,
    pub name: &'static str,
    pub skipped: &'d Skipped,
}

static ENGLISH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^/pub/locale/en(?-u:\b)").unwrap());

pub fn open_page<'d>(doc: &'d Document, name: &'static str, skipped: &'d Skipped) -> Page<'d> {
    let active = doc
        .root()
        .find(r#"li.active > a[href^="/pub/locale/"]"#)
        .attr("href")
        .unwrap_or("");
    Page {
        doc,
        lang: if ENGLISH.is_match(active) {
            Lang::En
        } else {
            Lang::Id
        },
        name,
        skipped,
    }
}

impl Page<'_> {
    /// What didn't fit, with the page it's on: "SIX finance page: …".
    pub fn on_page(&self, what: &str) -> String {
        on_page(self.name, what)
    }

    /// SIX answered a page the app doesn't know how to read.
    pub fn changed(&self, what: impl AsRef<str>) -> EngineError {
        changed(self.name, what.as_ref())
    }
}

pub fn on_page(page: &str, what: &str) -> String {
    format!("SIX {page} page: {what}")
}

pub fn changed(page: &str, what: &str) -> EngineError {
    EngineError::new(ErrorKind::VendorChanged, on_page(page, what))
}

/// Returns early with "SIX changed something".
macro_rules! bail {
    ($page:expr, $($what:tt)+) => {
        return Err($page.changed(format!($($what)+)))
    };
}
pub(crate) use bail;

pub fn text_of(node: Node<'_>) -> String {
    node.clean_text()
}

/// The rows of this table itself, not of tables nested in its cells, with or without thead and tbody.
pub fn rows_of<'d>(table: Node<'d>) -> Vec<Node<'d>> {
    table
        .find("tr")
        .filter(|tr| tr.closest("table") == Some(table))
        .to_vec()
}

/// A row as the Student would find it on SIX: its cells' text, the empty ones left out.
pub fn row_text(cells: &[Node<'_>]) -> String {
    cells
        .iter()
        .map(|cell| text_of(*cell))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn cells_of<'d>(row: Node<'d>) -> Vec<Node<'d>> {
    row.children()
        .into_iter()
        .filter(|cell| matches!(cell.tag(), "th" | "td"))
        .collect()
}

fn fold(label: &str) -> String {
    clean(label).to_lowercase()
}

/// Checks a header row: on Indonesian pages its labels must be the recorded ones; in English only how many.
pub fn expect_labels(
    page: &Page<'_>,
    actual: &[String],
    expected: &[&str],
    place: &str,
) -> Result<()> {
    if actual.len() != expected.len() {
        bail!(
            page,
            "{place} has {} columns, expected {}",
            actual.len(),
            expected.len()
        );
    }
    let same = actual.iter().zip(expected).all(|(a, e)| fold(a) == fold(e));
    if page.lang == Lang::Id && !same {
        bail!(page, "{place} reads \"{}\"", actual.join(" | "));
    }
    Ok(())
}

/// JavaScript's `Number(text)` for an attribute, as far as a column count needs: NaN for anything else.
fn js_number(text: &str) -> f64 {
    let t = crate::html::js_trim(text);
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(f64::NAN)
}

/// How many columns a cell covers (`colspan`, 1 when it's not a number).
pub fn span(cell: Node<'_>) -> usize {
    let n = js_number(cell.attr("colspan").unwrap_or(""));
    if n.is_nan() || n == 0.0 {
        1
    } else {
        n.max(1.0) as usize
    }
}

fn rowspan(cell: Node<'_>) -> usize {
    let n = js_number(cell.attr("rowspan").unwrap_or(""));
    if n.is_nan() || n == 0.0 {
        1
    } else {
        n.max(1.0) as usize
    }
}

/// `Number(colspan) > 1`.
pub fn spans_several(cell: Node<'_>) -> bool {
    js_number(cell.attr("colspan").unwrap_or("")) > 1.0
}

/// How many columns a row's cells cover.
pub fn width_of(cells: &[Node<'_>]) -> usize {
    cells.iter().map(|cell| span(*cell)).sum()
}

/// The column each of a row's cells starts at.
pub fn starts_of(cells: &[Node<'_>]) -> Vec<usize> {
    let mut at = 0;
    cells
        .iter()
        .map(|cell| {
            let start = at;
            at += span(*cell);
            start
        })
        .collect()
}

/// The cell that starts at a column; None when a wider cell before it covers that column.
fn cell_at<'d>(cells: &[Node<'d>], column: usize) -> Option<Node<'d>> {
    let mut at = 0;
    for cell in cells {
        if at == column {
            return Some(*cell);
        }
        at += span(*cell);
        if at > column {
            return None;
        }
    }
    None
}

/// A column a reader reads: its labels (the recorded one first), and whether the page can't be read
/// without it (it says which row it is, or holds what no blank can stand for).
#[derive(Debug, Clone, Copy)]
pub struct Column {
    pub key: &'static str,
    pub labels: &'static [&'static str],
    pub required: bool,
}

pub const fn column(key: &'static str, labels: &'static [&'static str]) -> Column {
    Column {
        key,
        labels,
        required: false,
    }
}

pub const fn required(key: &'static str, labels: &'static [&'static str]) -> Column {
    Column {
        key,
        labels,
        required: true,
    }
}

/// The columns most record tables share: a course's code and name say which row it is; its SKS is a detail.
pub const COURSE_COLUMNS: [Column; 3] = [
    required("code", &["Kode", "Code", "Course Code"]),
    required("name", &["Mata Kuliah", "Course", "Course Name"]),
    column("sks", &["SKS", "Credits", "Credit"]),
];

/// Where a header's columns are.
#[derive(Debug, Clone)]
pub struct Columns {
    pub page_name: &'static str,
    /// How many columns the header has: a row with another number isn't one the app can place.
    pub width: usize,
    found: Vec<(&'static str, usize)>,
    labels: Vec<(&'static str, &'static str)>,
}

impl Columns {
    /// A row's cell under `key`'s column; None when the header has no such column.
    pub fn cell<'d>(&self, cells: &[Node<'d>], key: &str) -> Option<Node<'d>> {
        let (_, at) = self.found.iter().find(|(k, _)| *k == key)?;
        cell_at(cells, *at)
    }

    /// A row's cell under a required column: a row without one isn't one the app can place.
    pub fn need<'d>(&self, cells: &[Node<'d>], key: &str) -> Result<Node<'d>> {
        self.cell(cells, key).ok_or_else(|| {
            let label = self
                .labels
                .iter()
                .find(|(k, _)| *k == key)
                .map_or(key, |(_, l)| l);
            changed(self.page_name, &format!("a row has no \"{label}\" cell"))
        })
    }
}

/// Finds each column a reader reads in a header, by its labels (one a column). A column the app doesn't
/// know is passed over. One that says which row it is must be there, once; a detail's that isn't leaves
/// that detail blank in every row, noted once. `recorded`: the header as recorded, for English pages.
pub fn columns(
    page: &Page<'_>,
    labels: &[String],
    spec: &[Column],
    recorded: &[&str],
    place: &str,
) -> Result<Columns> {
    if labels.is_empty() {
        bail!(page, "{place} is missing");
    }
    let folded: Vec<String> = labels.iter().map(|l| fold(l)).collect();
    let matches: Vec<(Column, Vec<usize>)> = spec
        .iter()
        .map(|c| {
            let at = folded
                .iter()
                .enumerate()
                .filter(|(_, label)| c.labels.iter().any(|known| fold(known) == **label))
                .map(|(i, _)| i)
                .collect();
            (*c, at)
        })
        .collect();
    let mut found: Vec<(&'static str, usize)> = matches
        .iter()
        .filter(|(_, at)| at.len() == 1)
        .map(|(c, at)| (c.key, at[0]))
        .collect();
    // SIX's English labels were never recorded: a label the app doesn't know is taken from where the
    // recorded page has it.
    if page.lang == Lang::En && labels.len() == recorded.len() {
        let mut taken: BTreeSet<usize> = found.iter().map(|(_, at)| *at).collect();
        for (c, at) in &matches {
            let place = recorded.iter().position(|r| *r == c.labels[0]);
            let Some(place) = place else { continue };
            if !at.is_empty() || taken.contains(&place) {
                continue;
            }
            found.push((c.key, place));
            taken.insert(place);
        }
    }
    let shown: Vec<&str> = labels
        .iter()
        .map(String::as_str)
        .filter(|l| !l.is_empty())
        .collect();
    for (c, at) in &matches {
        if found.iter().any(|(k, _)| *k == c.key) {
            continue;
        }
        let what = if at.is_empty() {
            format!("{place} has no \"{}\" column", c.labels[0])
        } else {
            format!("{place} has {} \"{}\" columns", at.len(), c.labels[0])
        };
        if c.required {
            return Err(page.changed(what));
        }
        note_blank(page, &shown.join(" · "), &what);
    }
    Ok(Columns {
        page_name: page.name,
        width: labels.len(),
        found,
        labels: spec.iter().map(|c| (c.key, c.labels[0])).collect(),
    })
}

/// A header row's labels, one a column (a cell over several columns labels each).
pub fn labels_of(cells: &[Node<'_>]) -> Vec<String> {
    cells
        .iter()
        .flat_map(|cell| std::iter::repeat_n(text_of(*cell), span(*cell)))
        .collect()
}

/// The labels of a header over several rows, one a column: the label nearest the rows under it.
pub fn stacked_labels(rows: &[Node<'_>]) -> Vec<String> {
    let mut labels: Vec<String> = Vec::new();
    // How many more rows each column's cell still covers.
    let mut below: Vec<usize> = Vec::new();
    for row in rows {
        let mut at = 0;
        for cell in cells_of(*row) {
            while below.get(at).copied().unwrap_or(0) > 0 {
                at += 1;
            }
            let rows_down = rowspan(cell);
            for _ in 0..span(cell) {
                if labels.len() <= at {
                    labels.resize(at + 1, String::new());
                    below.resize(at + 1, 0);
                }
                labels[at] = text_of(cell);
                below[at] = rows_down;
                at += 1;
            }
        }
        for b in below.iter_mut() {
            *b = b.saturating_sub(1);
        }
    }
    labels
}

/// Notes a row kept with something blank in it that's said once for the page however often it's met.
pub fn note_blank(page: &Page<'_>, row: &str, what: &str) {
    let why = page.on_page(what);
    if !page.skipped.has_why(&why) {
        page.skipped.blanked(row, &why);
    }
}

/// A row's details, read one by one: one the app can't read is left blank and the row kept (ADR 0011).
pub struct Details<'p, 'd> {
    page: &'p Page<'d>,
    blank: BTreeSet<&'static str>,
    why: Vec<String>,
}

pub fn details<'p, 'd>(page: &'p Page<'d>) -> Details<'p, 'd> {
    Details {
        page,
        blank: BTreeSet::new(),
        why: Vec::new(),
    }
}

impl<'d> Details<'_, 'd> {
    /// What `read` makes of a row's cell: None when the header has no such column, or when SIX writes it in
    /// a way the app can't read yet (VendorChanged, noted with the row).
    pub fn of<T>(
        &mut self,
        name: &'static str,
        cell: Option<Node<'d>>,
        read: impl FnOnce(Node<'d>) -> Result<T>,
    ) -> Result<Option<T>> {
        let Some(cell) = cell else {
            self.blank.insert(name);
            return Ok(None);
        };
        match read(cell) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.is(ErrorKind::VendorChanged) => {
                self.blank.insert(name);
                self.why.push(error.message);
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// `of` for a reading that can't be blank on its own: a value that's itself optional (a cell that may
    /// be empty) is flattened.
    pub fn of_opt<T>(
        &mut self,
        name: &'static str,
        cell: Option<Node<'d>>,
        read: impl FnOnce(Node<'d>) -> Result<Option<T>>,
    ) -> Result<Option<T>> {
        Ok(self.of(name, cell, read)?.flatten())
    }

    pub fn blank(&self, name: &str) -> bool {
        self.blank.contains(name)
    }

    /// After the row: a row with a detail the app couldn't read is noted, with what it shows.
    pub fn note(&self, row: impl FnOnce() -> String) {
        if !self.why.is_empty() {
            self.page.skipped.blanked(&row(), &self.why.join("; "));
        }
    }
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// A whole number.
pub fn int(page: &Page<'_>, value: &str, what: &str) -> Result<f64> {
    let text = clean(value);
    if !digits(&text) {
        bail!(page, "{what} \"{text}\" isn't a number");
    }
    Ok(text.parse::<f64>().unwrap_or(f64::NAN))
}

/// A whole number or nothing (an empty cell).
pub fn int_or_null(page: &Page<'_>, value: &str, what: &str) -> Result<Option<f64>> {
    if clean(value).is_empty() {
        return Ok(None);
    }
    int(page, value, what).map(Some)
}

static RP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^Rp\.?\s*").unwrap());
static AMOUNT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{1,3}([.,][0-9]{3})*$").unwrap());

/// Rupiah as SIX writes it ("10.500.000", "Rp 5.250.000"); None for "-" or an empty cell.
pub fn rupiah(page: &Page<'_>, value: &str, what: &str) -> Result<Option<f64>> {
    let cleaned = clean(value);
    let text = RP.replace(&cleaned, "");
    if text.is_empty() || text == "-" {
        return Ok(None);
    }
    if !AMOUNT.is_match(&text) {
        bail!(page, "{what} \"{cleaned}\" isn't an amount");
    }
    Ok(Some(
        text.replace(['.', ','], "")
            .parse::<f64>()
            .unwrap_or(f64::NAN),
    ))
}

/// An IP or IPK ("3.26"); None for "-" or nothing at all (a first-year Student's IPK).
pub fn index_value(page: &Page<'_>, value: &str, what: &str) -> Result<Option<f64>> {
    let text = clean(value);
    if text == "-" || text.is_empty() {
        return Ok(None);
    }
    let b = text.as_bytes();
    let ok = b.len() == 4
        && b[0].is_ascii_digit()
        && (b[1] == b'.' || b[1] == b',')
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit();
    if !ok {
        bail!(page, "{what} \"{text}\" isn't an index");
    }
    Ok(Some(
        text.replacen(',', ".", 1)
            .parse::<f64>()
            .unwrap_or(f64::NAN),
    ))
}

/// Months by their first three letters, in Indonesian and English ("Agu", "Agustus", "Aug").
fn month_of(name: &str) -> Option<i64> {
    let key: String = name.chars().take(3).collect::<String>().to_lowercase();
    Some(match key.as_str() {
        "jan" => 1,
        "feb" => 2,
        "mar" => 3,
        "apr" => 4,
        "mei" | "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "agu" | "agt" | "aug" => 8,
        "sep" => 9,
        "okt" | "oct" => 10,
        "nov" => 11,
        "des" | "dec" => 12,
        _ => return None,
    })
}

/// DATE in records-common.ts, without its look-arounds: each way it can match at a place, longest first.
static DATE_WITH_SECONDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{1,2})\s+([A-Za-z]{3,})\.?\s+([0-9]{4}),?\s+([0-9]{1,2})[.:]([0-9]{2})[.:]([0-9]{2})").unwrap()
});
static DATE_WITH_TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]{1,2})\s+([A-Za-z]{3,})\.?\s+([0-9]{4}),?\s+([0-9]{1,2})[.:]([0-9]{2})")
        .unwrap()
});
static DATE_ALONE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{1,2})\s+([A-Za-z]{3,})\.?\s+([0-9]{4})").unwrap());

struct DateParts {
    y: i64,
    mo: i64,
    d: i64,
    time: Option<(i64, i64, i64)>,
}

/// Every date in `text` (JavaScript's `matchAll` of DATE): the text matched and its numbers.
fn dates_in(text: &str) -> Vec<(String, regex::Captures<'_>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_ascii_digit()) || !text.is_char_boundary(at) {
            at += 1;
            continue;
        }
        let rest = &text[at..];
        let found = [&*DATE_WITH_SECONDS, &*DATE_WITH_TIME, &*DATE_ALONE]
            .iter()
            .find_map(|pattern| {
                let m = pattern.captures(rest)?;
                let end = m.get(0)?.end();
                (!rest[end..].starts_with(|c: char| c.is_ascii_digit())).then_some(m)
            });
        match found {
            Some(m) => {
                let end = m.get(0).map_or(0, |whole| whole.end());
                out.push((m[0].to_string(), m));
                at += end.max(1);
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

/// The one date a cell holds, with or without words around it, or written twice.
fn date_parts(page: &Page<'_>, value: &str, what: &str) -> Result<DateParts> {
    let text = clean(value);
    let mut found: Vec<(String, regex::Captures<'_>)> = Vec::new();
    for (whole, m) in dates_in(&text) {
        if let Some(known) = found.iter_mut().find(|(k, _)| *k == whole) {
            known.1 = m;
        } else {
            found.push((whole, m));
        }
    }
    let parts = match found.as_slice() {
        [(_, m)] => month_of(&m[2]).map(|mo| {
            let n = |i: usize| m.get(i).map(|x| x.as_str().parse::<i64>().unwrap_or(0));
            DateParts {
                y: n(3).unwrap_or(0),
                mo,
                d: n(1).unwrap_or(0),
                time: n(4).map(|h| (h, n(5).unwrap_or(0), n(6).unwrap_or(0))),
            }
        }),
        _ => None,
    };
    parts.ok_or_else(|| page.changed(format!("{what} \"{text}\" isn't a date")))
}

/// A day ("24 Agu 2026" → "2026-08-24"); None for "-" or an empty cell.
pub fn day(page: &Page<'_>, value: &str, what: &str) -> Result<Option<String>> {
    let text = clean(value);
    if text.is_empty() || text == "-" {
        return Ok(None);
    }
    let p = date_parts(page, &text, what)?;
    Ok(Some(format!("{}-{:02}-{:02}", p.y, p.mo, p.d)))
}

/// A moment in WIB ("16 Agu 2026 10.45.42") as ms; None when the cell holds no date (a step not taken yet).
pub fn stamp(page: &Page<'_>, value: &str, what: &str) -> Result<Option<f64>> {
    let text = clean(value);
    let has_year = text
        .as_bytes()
        .windows(4)
        .any(|w| w.iter().all(u8::is_ascii_digit));
    if !has_year {
        return Ok(None);
    }
    let p = date_parts(page, &text, what)?;
    let Some((h, m, s)) = p.time else {
        bail!(page, "{what} \"{text}\" has no time");
    };
    Ok(Some(utc(p.y, p.mo - 1, p.d, h - 7, m, s) as f64))
}

/// The last moment of a day in WIB (UTC+7), as ms.
pub fn end_of_day_wib(day: &str) -> f64 {
    let n: Vec<i64> = day.split('-').map(|p| p.parse().unwrap_or(0)).collect();
    (utc(n[0], n[1] - 1, n[2] + 1, -7, 0, 0) - 1) as f64
}

static YEARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]{4})\s*/\s*([0-9]{4})").unwrap());
static SEMESTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?-u:\b)([123])(?:st|nd|rd)?(?-u:\b)").unwrap());
static SHORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)pendek|short").unwrap());

/// A term code from a heading with a semester number and an academic year: "Semester 1 Tahun 2023/2024" →
/// "2023-1". A short semester may be written without its number.
pub fn term_from_heading(page: &Page<'_>, value: &str, what: &str) -> Result<String> {
    let text = clean(value);
    let years = YEARS.captures(&text);
    let without = YEARS.replace(&text, "");
    let semester = SEMESTER
        .captures(&without)
        .map(|m| m[1].to_string())
        .or_else(|| SHORT.is_match(&text).then(|| "3".to_string()));
    match (years, semester) {
        (Some(years), Some(semester))
            if years[2].parse::<i64>().ok() == years[1].parse::<i64>().ok().map(|y| y + 1) =>
        {
            Ok(format!("{}-{semester}", &years[1]))
        }
        _ => bail!(page, "{what} \"{text}\" names no term"),
    }
}

/// ITB course codes: two letters and four digits; a code not set in full yet has X, Y or Z for a digit after
/// the year one ("WI201X", "AE40X0", "KL4XYZ").
pub fn is_course_code(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 6
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2].is_ascii_digit()
        && b[3..]
            .iter()
            .all(|c| c.is_ascii_digit() || matches!(c, b'X' | b'Y' | b'Z'))
}

/// A course code as SIX shows it in a cell, "FI1101" with its curriculum suffix "-19" in a muted span.
pub fn course_code(page: &Page<'_>, cell: Node<'_>, what: &str) -> Result<String> {
    let code = clean(&cell.own_text());
    if !is_course_code(&code) {
        bail!(page, "{what} \"{}\" isn't a course code", text_of(cell));
    }
    Ok(code)
}

/// The curriculum a course code's suffix names ("-19": 2019); None without one.
pub fn curriculum_mark(page: &Page<'_>, cell: Node<'_>, what: &str) -> Result<Option<f64>> {
    let suffix = clean(&cell.find("span").text());
    if suffix.is_empty() {
        return Ok(None);
    }
    let b = suffix.as_bytes();
    if !(b.len() == 3 && b[0] == b'-' && b[1].is_ascii_digit() && b[2].is_ascii_digit()) {
        bail!(
            page,
            "{what} \"{}\" has an unknown curriculum mark",
            text_of(cell)
        );
    }
    Ok(Some(2000.0 + suffix[1..].parse::<f64>().unwrap_or(0.0)))
}

static COURSE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/matakuliah/([0-9]+)(?-u:\b)").unwrap());

/// A course link's id: "/pub/matakuliah/47837" → "47837".
pub fn course_id_of(cell: Node<'_>) -> Option<String> {
    COURSE_ID
        .captures(cell.find("a").attr("href").unwrap_or(""))
        .map(|m| m[1].to_string())
}

/// A value cell of a key-value table: by its label, or on SIX's English pages by the row's recorded position.
pub fn field<'d>(
    page: &Page<'d>,
    table: Node<'d>,
    labels: &[&str],
    position: usize,
) -> Option<Node<'d>> {
    let rows: Vec<Vec<Node<'d>>> = rows_of(table).into_iter().map(cells_of).collect();
    let known: Vec<String> = labels.iter().map(|l| fold(l)).collect();
    let labelled = rows.iter().find(|cells| {
        cells
            .first()
            .is_some_and(|c| known.contains(&fold(&text_of(*c))))
    });
    let row = labelled.or_else(|| {
        if page.lang == Lang::En {
            rows.get(position)
        } else {
            None
        }
    })?;
    (row.len() == 2 && row[0].tag() == "th").then(|| row[1])
}

/// The WIB moment `Millis` as SIX's numbers carry it.
pub fn as_millis(ms: f64) -> Millis {
    ms as Millis
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::html::parse;

    fn page_of<'d>(doc: &'d Document, skipped: &'d Skipped) -> Page<'d> {
        open_page(doc, "test", skipped)
    }

    #[test]
    fn days_and_times_as_six_writes_them() {
        let doc = parse("");
        let skipped = Skipped::new();
        let page = page_of(&doc, &skipped);
        assert_eq!(
            day(&page, "24 Agu 2026", "d").unwrap().as_deref(),
            Some("2026-08-24")
        );
        assert_eq!(
            day(&page, "16 Agu 2026 / 16 Agu 2026", "d")
                .unwrap()
                .as_deref(),
            Some("2026-08-16")
        );
        assert!(day(&page, "1 Agu 2026 / 2 Agu 2026", "d").is_err());
        assert!(day(&page, "112 Agu 2026", "d").is_err());
        assert_eq!(day(&page, "-", "d").unwrap(), None);
        // 16 Aug 2026 10:45:42 WIB.
        assert_eq!(
            stamp(&page, "16 Agu 2026 10.45.42", "s").unwrap(),
            Some(1_786_851_942_000.0)
        );
        assert_eq!(stamp(&page, "belum", "s").unwrap(), None);
        assert!(stamp(&page, "16 Agu 2026", "s").is_err());
        assert_eq!(end_of_day_wib("2026-08-24"), 1_787_590_799_999.0);
    }

    #[test]
    fn terms_amounts_and_indexes() {
        let doc = parse("");
        let skipped = Skipped::new();
        let page = page_of(&doc, &skipped);
        assert_eq!(
            term_from_heading(&page, "Semester 1 Tahun 2023/2024", "h").unwrap(),
            "2023-1"
        );
        assert_eq!(
            term_from_heading(&page, "Semester 2 (Genap) - 2026/2027", "h").unwrap(),
            "2026-2"
        );
        assert_eq!(
            term_from_heading(&page, "Semester Pendek 2025/2026", "h").unwrap(),
            "2025-3"
        );
        assert_eq!(
            term_from_heading(&page, "2nd Semester 2025/2026", "h").unwrap(),
            "2025-2"
        );
        assert!(term_from_heading(&page, "Semester 1 2023/2025", "h").is_err());
        assert_eq!(
            rupiah(&page, "Rp 5.250.000", "r").unwrap(),
            Some(5_250_000.0)
        );
        assert_eq!(rupiah(&page, "-", "r").unwrap(), None);
        assert!(rupiah(&page, "5.25", "r").is_err());
        assert_eq!(index_value(&page, "3,26", "i").unwrap(), Some(3.26));
        assert!(index_value(&page, "3.2", "i").is_err());
        assert!(is_course_code("KL4XYZ") && is_course_code("AE40X0") && !is_course_code("KLX123"));
    }
}
