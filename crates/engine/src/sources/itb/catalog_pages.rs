//! Reads SIX's public curriculum pages (Kurikulum 2024, `itb/catalog-pages.ts`): the list of Sarjana
//! programs (/pub/kur2024) and one program's page (/pub/kur2024/{id}) with its tabs: required courses by
//! semester, specializations, minors, multidisciplinary packages and its own course catalog. A page that
//! doesn't look the way it did when this was written is a vendor change.

use crate::errors::{EngineError, ErrorKind};
use crate::html::{self, Document, Node, Nodes, clean};
use edunex_core::js;
use edunex_core::models::{CatalogMinor, CatalogProgramRequiredItem, CatalogTrack};
use regex::Regex;
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ListedProgram {
    pub id: String,
    pub name: String,
    pub faculty: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PageCourse {
    pub code: String,
    pub name: String,
    pub sks: f64,
    /// Only the catalog tab says.
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProgramPage {
    pub required: Vec<CatalogProgramRequiredItem>,
    pub specializations: Vec<CatalogTrack>,
    pub multidisciplinary: Vec<CatalogTrack>,
    pub minors: Vec<CatalogMinor>,
    /// The catalog tab: the courses the program offers, with their category.
    pub catalog: Vec<PageCourse>,
    /// Every course seen anywhere on the page.
    pub courses: Vec<PageCourse>,
}

/// "II2210", and elective slots with X, Y or Z in place of digits: "WI201X", "AE40X0", "MB210Y", "KL4XYZ".
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Z]{2}[0-9][0-9XYZ]{3}$").unwrap());
static PROGRAM_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{3}$").unwrap());
static SEMESTER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^Semester ([0-9]+)$").unwrap());
/// JavaScript's `/^(.*?)\s*\((\d+) SKS\)$/` on cleaned text (no line breaks left in it).
static PANEL_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*?) ?\(([0-9]+) SKS\)$").unwrap());
static TRAILING_DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)$").unwrap());

fn changed(what: impl AsRef<str>) -> EngineError {
    EngineError::new(
        ErrorKind::VendorChanged,
        format!("SIX's catalog {}", what.as_ref()),
    )
}

fn sks_of(text: &str, place: &str) -> Result<f64, EngineError> {
    let text = clean(text);
    let sks = js::number(&text);
    if !sks.is_finite() || text.is_empty() {
        return Err(changed(format!(
            "{place}: \"{text}\" isn't a number of SKS"
        )));
    }
    Ok(sks)
}

fn text(node: Node<'_>) -> String {
    clean(&node.text())
}

fn header_of(table: Node<'_>) -> Vec<String> {
    table
        .find("tr")
        .filter(|tr| !tr.children_matching("th").is_empty() && !tr.has_class("warning"))
        .first()
        .map(|tr| tr.children_matching("th").into_iter().map(text).collect())
        .unwrap_or_default()
}

fn expect_header(table: Node<'_>, expected: &[&str], place: &str) -> Result<(), EngineError> {
    let header = header_of(table);
    if header.join("|") != expected.join("|") {
        return Err(changed(format!(
            "{place}: columns are \"{}\"",
            header.join(", ")
        )));
    }
    Ok(())
}

fn first(doc: &Document, selector: &str) -> Option<usize> {
    doc.root().find(selector).first().map(|n| n.id())
}

fn cell(cells: &[String], at: usize) -> String {
    cells.get(at).cloned().unwrap_or_default()
}

/// The Sarjana programs on /pub/kur2024.
pub fn read_program_list(page: &str) -> Result<Vec<ListedProgram>, EngineError> {
    let doc = html::parse(page);
    let Some(table) = first(&doc, "#sarjana table") else {
        return Err(changed("program list has no Sarjana table"));
    };
    let table = doc.node(table);
    expect_header(
        table,
        &["Fakultas", "No Prodi", "Program Studi"],
        "program list",
    )?;
    let mut programs = Vec::new();
    for tr in table.find("tr").iter() {
        let cells: Vec<String> = tr.children_matching("td").into_iter().map(text).collect();
        if cells.is_empty() {
            continue;
        }
        let (faculty, id, name) = (cell(&cells, 0), cell(&cells, 1), cell(&cells, 2));
        if cells.len() != 3 || id.is_empty() || !PROGRAM_ID.is_match(&id) || name.is_empty() {
            return Err(changed(format!(
                "program list: unexpected row \"{}\"",
                text(tr)
            )));
        }
        programs.push(ListedProgram { id, name, faculty });
    }
    if programs.is_empty() {
        return Err(changed("program list is empty"));
    }
    Ok(programs)
}

/// A row's cells, with a colspan cell repeated so both semester columns line up.
fn cells_of(tr: Node<'_>) -> Vec<String> {
    let mut out = Vec::new();
    for cell in tr.children_matching("td, th") {
        // `Math.max(1, Number(colspan ?? 1))`: a NaN span gives no cells at all, a fraction rounds up.
        let span: f64 = cell.attr("colspan").map_or(1.0, js::number);
        let span = if span.is_nan() {
            f64::NAN
        } else {
            span.max(1.0)
        };
        let mut i = 0.0;
        while i < span {
            out.push(if i == 0.0 { text(cell) } else { String::new() });
            i += 1.0;
        }
    }
    out
}

fn read_required(
    doc: &Document,
    courses: &mut Vec<PageCourse>,
) -> Result<Vec<CatalogProgramRequiredItem>, EngineError> {
    let Some(table) = first(doc, "#wajib table") else {
        return Err(changed("program page has no required-courses table"));
    };
    let mut required = Vec::new();
    let mut semesters: Vec<f64> = Vec::new();
    for tr in doc.node(table).find("tr").iter() {
        let cells = cells_of(tr);
        let heads: Vec<Option<String>> = cells
            .iter()
            .filter(|c| !c.is_empty())
            .map(|c| SEMESTER.captures(c).map(|m| m[1].to_string()))
            .collect();
        if !heads.is_empty() && heads.iter().all(Option::is_some) {
            semesters = heads
                .iter()
                .map(|h| js::number(h.as_deref().unwrap()))
                .collect();
            continue;
        }
        if cells.first().map(String::as_str) == Some("Kode") {
            let expected: Vec<&str> = semesters
                .iter()
                .flat_map(|_| ["Kode", "Mata Kuliah", "SKS"])
                .collect();
            if cells.join("|") != expected.join("|") {
                return Err(changed(format!(
                    "required courses: columns are \"{}\"",
                    cells.join(", ")
                )));
            }
            continue;
        }
        if semesters.is_empty() {
            return Err(changed("required courses: a course before any semester"));
        }
        for (side, semester) in semesters.iter().enumerate() {
            let (code, name, sks) = (
                cell(&cells, side * 3),
                cell(&cells, side * 3 + 1),
                cell(&cells, side * 3 + 2),
            );
            if code.is_empty() && name.is_empty() && sks.is_empty() {
                continue; // this side of the row is empty
            }
            if !CODE.is_match(&code) {
                return Err(changed(format!(
                    "required courses: \"{code}\" isn't a course code"
                )));
            }
            let sks = sks_of(&sks, &format!("required course {code}"))?;
            required.push(CatalogProgramRequiredItem {
                code: code.clone(),
                semester: *semester,
            });
            courses.push(PageCourse {
                code,
                name,
                sks,
                category: None,
            });
        }
    }
    // A new program SIX hasn't filled in yet (Teknik Industri, Kampus Cirebon) has every semester's heading
    // and columns, and empty rows: no courses yet. Only a table without a semester is a changed page.
    if semesters.is_empty() {
        return Err(changed("program page lists no semesters"));
    }
    Ok(required)
}

/// A course table inside a panel: Kode | Mata Kuliah | SKS.
fn read_course_table(
    table: Node<'_>,
    place: &str,
    courses: &mut Vec<PageCourse>,
) -> Result<Vec<String>, EngineError> {
    expect_header(table, &["Kode", "Mata Kuliah", "SKS"], place)?;
    let mut codes = Vec::new();
    for tr in table.find("tr").iter() {
        let cells: Vec<String> = tr.children_matching("td").into_iter().map(text).collect();
        if cells.is_empty() {
            continue;
        }
        let (code, name, sks) = (cell(&cells, 0), cell(&cells, 1), cell(&cells, 2));
        if !CODE.is_match(&code) {
            return Err(changed(format!("{place}: \"{code}\" isn't a course code")));
        }
        let sks = sks_of(&sks, &format!("{place} {code}"))?;
        codes.push(code.clone());
        courses.push(PageCourse {
            code,
            name,
            sks,
            category: None,
        });
    }
    Ok(codes)
}

struct Panel {
    id: String,
    title: String,
    sks: f64,
    courses: Vec<String>,
}

/// The named panels of a tab ("Keamanan dan Privasi Siber (12 SKS)" with its courses).
fn read_panels(
    doc: &Document,
    pane: &str,
    courses: &mut Vec<PageCourse>,
) -> Result<Vec<Panel>, EngineError> {
    let mut panels = Vec::new();
    let found: Nodes<'_> = doc.root().find(&format!("#{pane} .panel"));
    for panel in found.iter() {
        let raw = panel
            .find(".panel-title")
            .first()
            .map(text)
            .unwrap_or_default();
        let Some(head) = PANEL_TITLE.captures(&raw) else {
            return Err(changed(format!("{pane}: \"{raw}\" has no SKS")));
        };
        let title = head[1].to_string();
        let sks = js::number(&head[2]);
        let id = panel
            .parent()
            .and_then(|parent| parent.attr("id"))
            .and_then(|id| TRAILING_DIGITS.captures(id).map(|m| m[1].to_string()))
            .unwrap_or_default();
        let codes = match panel.find("table").first() {
            Some(table) => read_course_table(table, &format!("{pane} \"{title}\""), courses)?,
            None => Vec::new(),
        };
        panels.push(Panel {
            id,
            title,
            sks,
            courses: codes,
        });
    }
    Ok(panels)
}

/// One program's page.
pub fn read_program_page(page: &str) -> Result<ProgramPage, EngineError> {
    let doc = html::parse(page);
    for pane in ["wajib", "spesialisasi", "minor", "katalog"] {
        if doc.root().find(&format!("#{pane}")).is_empty() {
            return Err(changed(format!("program page has no \"{pane}\" tab")));
        }
    }
    let mut courses = Vec::new();
    let required = read_required(&doc, &mut courses)?;
    let tracks =
        |pane: &str, courses: &mut Vec<PageCourse>| -> Result<Vec<CatalogTrack>, EngineError> {
            Ok(read_panels(&doc, pane, courses)?
                .into_iter()
                .map(|p| CatalogTrack {
                    name: p.title,
                    sks: p.sks,
                    courses: p.courses,
                })
                .collect())
        };
    let specializations = tracks("spesialisasi", &mut courses)?;
    let multidisciplinary = tracks("multidisiplin", &mut courses)?;
    let mut minors = Vec::new();
    for p in read_panels(&doc, "minor", &mut courses)? {
        // "Matematika - Program Minor Matematika": the offering program, then the package.
        let Some(at) = p.title.find(" - ").filter(|_| !p.id.is_empty()) else {
            return Err(changed(format!(
                "minor \"{}\" doesn't name its program",
                p.title
            )));
        };
        minors.push(CatalogMinor {
            id: p.id,
            program: p.title[..at].to_string(),
            name: p.title[at + 3..].to_string(),
            sks: p.sks,
            courses: p.courses,
        });
    }

    let Some(table) = first(&doc, "#katalog table") else {
        return Err(changed("program page has no catalog table"));
    };
    let table = doc.node(table);
    expect_header(
        table,
        &["Kode", "Mata Kuliah", "Kategori", "SKS"],
        "catalog",
    )?;
    let mut catalog = Vec::new();
    for tr in table.find("tr").iter() {
        let cells: Vec<String> = tr.children_matching("td").into_iter().map(text).collect();
        if cells.is_empty() {
            continue;
        }
        let (code, name, category, sks) = (
            cell(&cells, 0),
            cell(&cells, 1),
            cell(&cells, 2),
            cell(&cells, 3),
        );
        if !CODE.is_match(&code) {
            return Err(changed(format!("catalog: \"{code}\" isn't a course code")));
        }
        let sks = sks_of(&sks, &format!("catalog {code}"))?;
        catalog.push(PageCourse {
            code,
            name,
            category: (!category.is_empty()).then_some(category),
            sks,
        });
    }
    // No row under the columns: a new program with no courses of its own yet, as its required courses.
    let all = catalog.iter().cloned().chain(courses).collect();
    Ok(ProgramPage {
        required,
        specializations,
        multidisciplinary,
        minors,
        catalog,
        courses: all,
    })
}
