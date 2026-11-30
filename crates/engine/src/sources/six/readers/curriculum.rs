//! The curriculum pages (`readers/curriculum-list.ts`, `curriculum-structure.ts`, `schemes.ts`): the list of
//! curricula for the Student's program, a curriculum's structure (required courses by semester, the program's
//! specializations, the minors open to the Student, its course catalog), and what the Student registered for
//! (specialization, minor, multidisciplinary program, double major). A row it can't place is left out; a
//! detail it can't read is left blank and its row noted.

use super::common::*;
use crate::html::{Node, clean, parse};
use crate::sources::skipped::Skipped;
use edunex_core::models::{
    CoursePackage, CurriculumCatalogItem, CurriculumCourse, CurriculumMinorsItem,
    CurriculumRequiredItem, SchemeRegistration, SchemeRegistrationKind,
};
use regex::Regex;
use std::sync::LazyLock;
use url::Url;

// ------------------------------------------------------------------ the list of curricula

/// SIX's note where the list would be, for a program with no curriculum yet.
static NONE_YET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(belum ada kurikulum|no curricul)").unwrap());
static STRUCTURE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/kurikulum/([0-9]+)/struktur$").unwrap());
const LIST_HEADER: [&str; 10] = [
    "",
    "",
    "No Prodi",
    "Program Studi",
    "Fakultas",
    "Nama Kurikulum",
    "Tahun",
    "SKS Lulus",
    "Masa Studi (Semester)",
    "Aktif",
];
const LIST_COLUMNS: [Column; 8] = [
    column("code", &["No Prodi", "Program No"]),
    column("program", &["Program Studi", "Study Program"]),
    column("faculty", &["Fakultas", "Faculty", "Fakultas / Sekolah"]),
    // The curriculum's name and year say which curriculum a row is, and which is the newest in force.
    required("name", &["Nama Kurikulum", "Curriculum Name", "Curriculum"]),
    required("year", &["Tahun", "Year"]),
    column(
        "sks",
        &["SKS Lulus", "Graduation SKS", "Credits to Graduate"],
    ),
    column(
        "semesters",
        &[
            "Masa Studi (Semester)",
            "Study Length (Semester)",
            "Study Period (Semester)",
        ],
    ),
    column("active", &["Aktif", "Active"]),
];

#[derive(Debug, Clone, PartialEq)]
pub struct CurriculumListEntry {
    /// SIX's id, from a structure link like /kurikulum/kurikulum/1047/struktur.
    pub id: Option<String>,
    pub name: String,
    pub year: f64,
    pub code: Option<String>,
    pub program: Option<String>,
    pub faculty: Option<String>,
    pub graduation_sks: Option<f64>,
    pub semesters: Option<f64>,
    /// The curriculum in force (SIX's ✓); None when SIX marks it in a way the app can't read yet.
    pub active: Option<bool>,
    /// The structure page, without SIX's returnTo.
    pub structure_path: String,
}

pub fn read_curriculum_list(html: &str, skipped: &Skipped) -> Result<Vec<CurriculumListEntry>> {
    let doc = parse(html);
    let page = open_page(&doc, "curriculum list", skipped);
    let all = doc.root().find("table");
    let tables = all.filter(|t| !t.find(r#"a[href*="/struktur"]"#).is_empty());
    if all.is_empty()
        && doc
            .root()
            .find(".panel-footer")
            .iter()
            .any(|el| NONE_YET.is_match(&text_of(el)))
    {
        return Ok(Vec::new());
    }
    if tables.len() != 1 {
        bail!(page, "no list of curricula");
    }
    let mut rows: Vec<Vec<Node<'_>>> = rows_of(tables.first().expect("one"))
        .into_iter()
        .map(cells_of)
        .collect();
    if rows.is_empty() {
        bail!(page, "the list is empty");
    }
    let header = rows.remove(0);
    let list = columns(
        &page,
        &labels_of(&header),
        &LIST_COLUMNS,
        &LIST_HEADER,
        "the list header",
    )?;
    if rows.is_empty() {
        bail!(page, "the list is empty");
    }
    let entries = page.skipped.each(
        rows,
        |cells| row_text(cells),
        |cells| {
            if width_of(cells) != list.width {
                bail!(page, "a curriculum row has {} cells", cells.len());
            }
            let name = list.need(cells, "name")?;
            let Some(href) = name.find("a").attr("href") else {
                bail!(page, "\"{}\" has no structure link", text_of(name));
            };
            let mut path = Url::parse("https://six.itb.ac.id")
                .and_then(|base| base.join(href))
                .map_err(|_| {
                    page.changed(format!("\"{}\" has no structure link", text_of(name)))
                })?;
            let kept: Vec<(String, String)> = path
                .query_pairs()
                .filter(|(k, _)| k != "returnTo")
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            if path.query().is_some() {
                if kept.is_empty() {
                    path.set_query(None);
                } else {
                    path.query_pairs_mut().clear().extend_pairs(kept);
                }
            }
            let year = int(
                &page,
                &text_of(list.need(cells, "year")?),
                "curriculum year",
            )?;
            let mut detail = details(&page);
            let code = detail.of("code", list.cell(cells, "code"), |c| Ok(text_of(c)))?;
            let program = detail.of("program", list.cell(cells, "program"), |c| Ok(text_of(c)))?;
            let faculty = detail.of("faculty", list.cell(cells, "faculty"), |c| Ok(text_of(c)))?;
            let graduation_sks = detail.of_opt("sks", list.cell(cells, "sks"), |cell| {
                int_or_null(&page, &text_of(cell), "SKS to graduate")
            })?;
            let semesters = detail.of_opt("semesters", list.cell(cells, "semesters"), |cell| {
                int_or_null(&page, &text_of(cell), "study length")
            })?;
            let active = detail.of("active", list.cell(cells, "active"), |cell| {
                if !cell.find(".fa-check").is_empty() {
                    return Ok(true);
                }
                if !cell.find(".fa-times").is_empty() {
                    return Ok(false);
                }
                bail!(page, "an active mark is neither ✓ nor ✗")
            })?;
            let structure_path = match path.query() {
                Some(q) if !q.is_empty() => format!("{}?{q}", path.path()),
                _ => path.path().to_string(),
            };
            detail.note(|| row_text(cells));
            Ok(CurriculumListEntry {
                id: STRUCTURE_ID.captures(path.path()).map(|m| m[1].to_string()),
                name: text_of(name),
                year,
                code,
                program,
                faculty,
                graduation_sks,
                semesters,
                active,
                structure_path,
            })
        },
    );
    // Bound first: the rows borrow the page, which is gone by the time a tail expression's temporaries are.
    #[allow(clippy::let_and_return)]
    entries
}

// ------------------------------------------------------------------ a curriculum's structure

const COURSE_HEADER: [&str; 3] = ["Kode", "Mata Kuliah", "SKS"];
const CATALOG_HEADER: [&str; 4] = ["Kode", "Mata Kuliah", "Kategori", "SKS"];
const CATALOG_COLUMNS: [Column; 4] = [
    COURSE_COLUMNS[0],
    COURSE_COLUMNS[1],
    COURSE_COLUMNS[2],
    column("category", &["Kategori", "Category"]),
];
static SEMESTER_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Semester [0-9]+$").unwrap());
static TRAILING_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)$").unwrap());
static PACKAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*?)\s*\(([0-9]+)\s*\S*\)$").unwrap());

#[derive(Debug, Clone, PartialEq)]
pub struct CurriculumStructure {
    pub name: String,
    pub required: Vec<CurriculumRequiredItem>,
    pub specializations: Vec<CoursePackage>,
    pub minors: Vec<CurriculumMinorsItem>,
    pub catalog: Vec<CurriculumCatalogItem>,
}

pub fn read_curriculum_structure(html: &str, skipped: &Skipped) -> Result<CurriculumStructure> {
    let doc = parse(html);
    let page = open_page(&doc, "curriculum structure", skipped);
    fn pane<'d>(page: &Page<'d>, id: &str) -> Result<Node<'d>> {
        let found = page.doc.root().find(&format!(".tab-pane#{id}"));
        match (found.len(), found.first()) {
            (1, Some(node)) => Ok(node),
            _ => bail!(page, "the {id} tab is missing"),
        }
    }
    let name = doc
        .root()
        .find(".page-header h1")
        .first()
        .map(text_of)
        .unwrap_or_default();
    if name.is_empty() {
        bail!(page, "it has no title");
    }
    let required = read_required(&page, pane(&page, "wajib")?)?;
    let panels = pane(&page, "spesialisasi")?.find(".panel").to_vec();
    let specializations =
        page.skipped
            .each(panels, |p| panel_title(*p), |p| read_package(&page, *p))?;
    let minors = read_minors(&page, pane(&page, "minor")?)?;
    let catalog = read_catalog(&page, pane(&page, "katalog")?)?;
    Ok(CurriculumStructure {
        name,
        required,
        specializations,
        minors,
        catalog,
    })
}

/// A course's code, name and SKS: a code it can't read leaves the course out; an SKS, blank and noted.
fn course(page: &Page<'_>, under: &Columns, cells: &[Node<'_>]) -> Result<CurriculumCourse> {
    let code = under.need(cells, "code")?;
    let text = text_of(code);
    if !is_course_code(&text) {
        bail!(page, "\"{text}\" isn't a course code");
    }
    let name = text_of(under.need(cells, "name")?);
    let mut detail = details(page);
    let sks = detail.of("sks", under.cell(cells, "sks"), |cell| {
        // Its message only when it's needed: a 300 KB page has hundreds of these.
        let sks = text_of(cell);
        match sks.parse::<u64>() {
            Ok(n) if !sks.starts_with('+') => Ok(n as f64),
            _ => int(page, &sks, &format!("SKS of {text}")),
        }
    })?;
    detail.note(|| row_text(cells));
    Ok(CurriculumCourse {
        course_id: course_id_of(code),
        code: text,
        name,
        sks,
    })
}

/// Semesters side by side: a heading row names them, each over its columns; a row holds one course (or an
/// empty slot) per semester. Each course is read on its own.
fn read_required(page: &Page<'_>, pane: Node<'_>) -> Result<Vec<CurriculumRequiredItem>> {
    let mut out = Vec::new();
    let mut list = page.skipped.list();
    let mut semesters: Vec<(f64, usize)> = Vec::new();
    let mut groups: Vec<Columns> = Vec::new();
    for table in pane.find("table").iter() {
        for row in rows_of(table) {
            let cells = cells_of(row);
            if row.has_class("warning") {
                semesters = cells
                    .iter()
                    .map(|cell| {
                        let text = text_of(*cell);
                        if page.lang == Lang::Id && !SEMESTER_HEADING.is_match(&text) {
                            bail!(page, "semester heading \"{text}\" isn't readable");
                        }
                        let number = TRAILING_NUMBER
                            .captures(&text)
                            .map_or(text.clone(), |m| m[1].to_string());
                        Ok((int(page, &number, "semester")?, width_of(&[*cell])))
                    })
                    .collect::<Result<_>>()?;
                groups = Vec::new();
            } else if cells.iter().all(|cell| cell.tag() == "th") {
                // Each semester's own columns, found by their labels.
                let labels = labels_of(&cells);
                if labels.len() != semesters.iter().map(|s| s.1).sum::<usize>() {
                    bail!(
                        page,
                        "the required courses header doesn't fit its semesters"
                    );
                }
                let mut at = 0;
                groups = semesters
                    .iter()
                    .map(|(_, width)| {
                        let group = columns(
                            page,
                            &labels[at..at + width],
                            &COURSE_COLUMNS,
                            &COURSE_HEADER,
                            "the required courses header",
                        );
                        at += width;
                        group
                    })
                    .collect::<Result<_>>()?;
            } else {
                if groups.is_empty() {
                    bail!(page, "a row of required courses comes before its header");
                }
                let total: usize = semesters.iter().map(|s| s.1).sum();
                if width_of(&cells) != total {
                    bail!(page, "a row of required courses doesn't fit its semesters");
                }
                // Each semester's cells: those that start in its columns. Blank cells are an empty slot.
                let starts = starts_of(&cells);
                let mut from = 0;
                for (i, (semester, width)) in semesters.iter().enumerate() {
                    let slot: Vec<Node<'_>> = cells
                        .iter()
                        .enumerate()
                        .filter(|(k, _)| starts[*k] >= from && starts[*k] < from + width)
                        .map(|(_, c)| *c)
                        .collect();
                    from += width;
                    if slot.iter().all(|cell| text_of(*cell).is_empty()) {
                        continue;
                    }
                    let read = list.item_with(
                        || row_text(&slot),
                        || {
                            if width_of(&slot) != *width {
                                bail!(page, "a row of required courses doesn't fit its semesters");
                            }
                            let c = course(page, &groups[i], &slot)?;
                            Ok(CurriculumRequiredItem {
                                code: c.code,
                                name: c.name,
                                sks: c.sks,
                                course_id: c.course_id,
                                semester: *semester,
                            })
                        },
                    )?;
                    out.extend(read);
                }
            }
        }
    }
    list.done()?;
    if out.is_empty() {
        bail!(page, "no required courses");
    }
    // Rows hold two semesters side by side; list them semester by semester, in SIX's order within each.
    out.sort_by(|a, b| a.semester.total_cmp(&b.semester));
    Ok(out)
}

fn panel_title(panel: Node<'_>) -> String {
    panel
        .find(".panel-title")
        .first()
        .map(text_of)
        .unwrap_or_default()
}

/// A package panel: "Sistem Informasi Cerdas (12 SKS)", a note, and its courses.
fn read_package(page: &Page<'_>, panel: Node<'_>) -> Result<CoursePackage> {
    let title = panel_title(panel);
    let heading = PACKAGE.captures(&title);
    let tables = panel.find("table");
    let (false, 1, Some(table)) = (title.is_empty(), tables.len(), tables.first()) else {
        bail!(page, "package \"{title}\" isn't readable");
    };
    let mut rows: Vec<Vec<Node<'_>>> = rows_of(table).into_iter().map(cells_of).collect();
    let header = if rows.is_empty() {
        None
    } else {
        Some(rows.remove(0))
    };
    let under = columns(
        page,
        &header.as_deref().map(labels_of).unwrap_or_default(),
        &COURSE_COLUMNS,
        &COURSE_HEADER,
        &format!("the header of \"{title}\""),
    )?;
    let note = clean(&panel.find(".panel-body").text());
    Ok(CoursePackage {
        name: heading.as_ref().map_or(title.clone(), |h| h[1].to_string()),
        sks: heading.as_ref().and_then(|h| h[2].parse().ok()),
        note: (!note.is_empty()).then_some(note),
        courses: page.skipped.each(
            rows,
            |cells| row_text(cells),
            |cells| {
                if width_of(cells) != under.width {
                    bail!(page, "a course of \"{title}\" has {} cells", cells.len());
                }
                course(page, &under, cells)
            },
        )?,
    })
}

/// Minors by faculty: a faculty heading, then its programs' minors ("Matematika - Program Minor Matematika").
fn read_minors(page: &Page<'_>, pane: Node<'_>) -> Result<Vec<CurriculumMinorsItem>> {
    let mut out = Vec::new();
    let mut list = page.skipped.list();
    let mut faculty: Option<String> = None;
    for child in pane.children() {
        if child.tag() == "h2" {
            faculty = Some(text_of(child));
        }
        for panel in child.find(".panel").iter() {
            let minor = list.item_with(
                || panel_title(panel),
                || {
                    let read = read_package(page, panel)?;
                    let split = read.name.find(" - ");
                    let (Some(faculty), Some(split)) = (faculty.clone(), split) else {
                        bail!(page, "minor \"{}\" isn't readable", read.name);
                    };
                    Ok(CurriculumMinorsItem {
                        program: read.name[..split].to_string(),
                        name: read.name[split + 3..].to_string(),
                        sks: read.sks,
                        note: read.note,
                        courses: read.courses,
                        faculty,
                    })
                },
            )?;
            out.extend(minor);
        }
    }
    list.done()?;
    Ok(out)
}

fn read_catalog(page: &Page<'_>, pane: Node<'_>) -> Result<Vec<CurriculumCatalogItem>> {
    let tables = pane.find("table");
    let (1, Some(table)) = (tables.len(), tables.first()) else {
        bail!(page, "the catalog has no table");
    };
    let mut rows: Vec<Vec<Node<'_>>> = rows_of(table).into_iter().map(cells_of).collect();
    let header = if rows.is_empty() {
        None
    } else {
        Some(rows.remove(0))
    };
    let under = columns(
        page,
        &header.as_deref().map(labels_of).unwrap_or_default(),
        &CATALOG_COLUMNS,
        &CATALOG_HEADER,
        "the catalog header",
    )?;
    page.skipped.each(
        rows,
        |cells| row_text(cells),
        |cells| {
            if width_of(cells) != under.width {
                bail!(page, "a catalog row has {} cells", cells.len());
            }
            let c = course(page, &under, cells)?;
            Ok(CurriculumCatalogItem {
                code: c.code,
                name: c.name,
                sks: c.sks,
                course_id: c.course_id,
                category: under.cell(cells, "category").map(text_of),
            })
        },
    )
}

// ------------------------------------------------------------------ what the Student registered for

const SCHEME_HEADER: [&str; 5] = [
    "",
    "Skema Program Pendidikan",
    "Dosen Wali",
    "Prodi Penyelenggara",
    "Status",
];
const SCHEME_COLUMNS: [Column; 4] = [
    required(
        "scheme",
        &["Skema Program Pendidikan", "Education Scheme", "Scheme"],
    ),
    column("advisor", &["Dosen Wali", "Academic Advisor", "Advisor"]),
    column(
        "program",
        &["Prodi Penyelenggara", "Organizing Program", "Host Program"],
    ),
    column("status", &["Status"]),
];
static TAB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[?&]tab=([a-z]+)").unwrap());
/// Panels the app doesn't read: Outbound Mobility, and the integrated programs (PISM, PIMD).
static UNREAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(outbound mobility|program integrasi|integrated)").unwrap());

fn kind_by_tab(tab: &str) -> Option<SchemeRegistrationKind> {
    Some(match tab {
        "minor" => SchemeRegistrationKind::Minor,
        "spesialisasi" => SchemeRegistrationKind::Specialization,
        "multidisiplin" => SchemeRegistrationKind::Multidisciplinary,
        "doublemajor" => SchemeRegistrationKind::DoubleMajor,
        _ => return None,
    })
}

fn kind_by_title(title: &str) -> Option<SchemeRegistrationKind> {
    Some(match title {
        "minor" => SchemeRegistrationKind::Minor,
        "spesialisasi" | "specialization" => SchemeRegistrationKind::Specialization,
        "multidisiplin" | "multidisciplinary" => SchemeRegistrationKind::Multidisciplinary,
        "double major" => SchemeRegistrationKind::DoubleMajor,
        _ => return None,
    })
}

fn kind_name(kind: SchemeRegistrationKind) -> &'static str {
    match kind {
        SchemeRegistrationKind::Specialization => "specialization",
        SchemeRegistrationKind::Minor => "minor",
        SchemeRegistrationKind::Multidisciplinary => "multidisciplinary",
        SchemeRegistrationKind::DoubleMajor => "double-major",
    }
}

pub fn read_schemes(html: &str, skipped: &Skipped) -> Result<Vec<SchemeRegistration>> {
    let doc = parse(html);
    let page = open_page(&doc, "education scheme", skipped);
    let mut out = Vec::new();
    let mut seen = Vec::new();
    let panels = doc.root().find(".panel").to_vec();
    for panel in &panels {
        let tab = panel
            .find(".panel-footer a")
            .attr("href")
            .and_then(|href| TAB.captures(href))
            .and_then(|m| kind_by_tab(&m[1]));
        let title = panel
            .find(".panel-title")
            .first()
            .map(text_of)
            .unwrap_or_default()
            .to_lowercase();
        let Some(kind) = tab.or_else(|| kind_by_title(&title)) else {
            continue;
        };
        seen.push(kind);
        let tables = panel.find("table");
        let (1, Some(table)) = (tables.len(), tables.first()) else {
            bail!(page, "the {} panel has no table", kind_name(kind));
        };
        let rows = rows_of(table);
        // The header: the rows of headings above the first row with data in it.
        let first_data = rows
            .iter()
            .position(|row| cells_of(*row).iter().any(|c| c.tag() == "td"));
        let headings = &rows[..first_data.unwrap_or(0)];
        let scheme = columns(
            &page,
            &stacked_labels(headings),
            &SCHEME_COLUMNS,
            &SCHEME_HEADER,
            "the header",
        )?;
        // "Tidak ada data." across the table: no row.
        let registered: Vec<Vec<Node<'_>>> = rows[headings.len()..]
            .iter()
            .map(|row| cells_of(*row))
            .filter(|cells| cells.len() != 1)
            .collect();
        out.extend(page.skipped.each(
            registered,
            |cells| row_text(cells),
            |cells| {
                if width_of(cells) != scheme.width {
                    bail!(page, "a {} row has {} cells", kind_name(kind), cells.len());
                }
                let text = text_of(scheme.need(cells, "scheme")?);
                let mut parts = text.split(" · ").map(clean);
                let name = parts.next().unwrap_or_default();
                let run_by = parts.next().filter(|p| !p.is_empty());
                let mut detail = details(&page);
                let advisor = detail.of_opt("advisor", scheme.cell(cells, "advisor"), |cell| {
                    approval(&page, cell)
                })?;
                let program = detail.of_opt("program", scheme.cell(cells, "program"), |cell| {
                    approval(&page, cell)
                })?;
                let status = detail.of("status", scheme.cell(cells, "status"), |cell| {
                    Ok(text_of(cell))
                })?;
                detail.note(|| row_text(cells));
                Ok(SchemeRegistration {
                    kind,
                    name,
                    program: run_by,
                    advisor_approved_on: advisor,
                    program_approved_on: program,
                    status,
                })
            },
        )?);
    }
    // Every panel one the app knows and doesn't read: SIX offers this Student no scheme.
    let unread = |panel: &Node<'_>| {
        UNREAD.is_match(
            &panel
                .find(".panel-heading")
                .first()
                .map(text_of)
                .unwrap_or_default(),
        )
    };
    if seen.is_empty() && !(!panels.is_empty() && panels.iter().all(unread)) {
        bail!(page, "no scheme panels");
    }
    Ok(out)
}

/// "✓ 5 Feb 2026" on a green label: the day it was approved. Anything else: not (yet) approved.
fn approval(page: &Page<'_>, cell: Node<'_>) -> Result<Option<String>> {
    if cell.find(".label-success").is_empty() {
        return Ok(None);
    }
    day(page, &cell.find("small").text(), "approval day")
}
