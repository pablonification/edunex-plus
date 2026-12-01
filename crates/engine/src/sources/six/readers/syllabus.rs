//! A course's syllabus (`/kurikulum/silabus/{id}/view`, `readers/syllabus.ts`): name, summary, content,
//! outcomes, assessment and references in Indonesian and English, and the weekly plan. Read on demand.

use super::common::*;
use crate::html::{Data, Node, clean, parse};
use crate::sources::skipped::Skipped;
use edunex_core::models::{Syllabus, SyllabusName, SyllabusWeeksItem};
use regex::Regex;
use std::sync::LazyLock;

/// The rows of the syllabus table, in order: a label, then one cell (both languages) or two.
const ROWS: [&str; 12] = [
    "Kode Mata Kuliah",
    "Penyelenggara",
    "",
    "Nama Mata Kuliah",
    "Silabus Ringkas",
    "Silabus Lengkap",
    "Luaran (Outcomes)",
    "Mata Kuliah Terkait",
    "Kegiatan Penunjang",
    "Pustaka",
    "Panduan Penilaian",
    "Catatan Tambahan",
];
const WEEK_HEADER: [&str; 5] = [
    "Minggu",
    "Topik",
    "Subtopik",
    "Capaian Belajar",
    "Sumber Materi",
];
static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Z]{2}[0-9]{4})\s*-\s*([0-9]{4})$").unwrap());
static CODE_SKS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Z]{2}[0-9]{4})\s*/\s*([0-9]+)(?-u:\b)").unwrap());

pub fn read_syllabus(html: &str, course_id: &str) -> Result<Syllabus> {
    let doc = parse(html);
    let skipped = Skipped::new();
    let page = open_page(&doc, "syllabus", &skipped);
    let tables = doc.root().find("table").to_vec();
    let (Some(main), Some(weeks)) = (tables.first().copied(), tables.get(1).copied()) else {
        bail!(page, "its tables moved");
    };
    let rows: Vec<Vec<Node<'_>>> = rows_of(main).into_iter().map(cells_of).collect();
    let labels: Vec<String> = rows
        .iter()
        .map(|cells| cells.first().map(|c| text_of(*c)).unwrap_or_default())
        .collect();
    expect_labels(&page, &labels, &ROWS, "the syllabus rows")?;

    let heading = doc
        .root()
        .find(".page-header h1 small")
        .first()
        .map(text_of)
        .unwrap_or_default();
    let heading = HEADING.captures(&heading);
    let code_text = text(rows[0].get(1).copied()).unwrap_or_default();
    let Some(code_sks) = CODE_SKS.captures(&code_text) else {
        bail!(page, "its code and SKS aren't readable");
    };
    let one = |at: usize| text(rows[at].get(1).copied());
    let two = |at: usize| -> Result<SyllabusName> {
        if rows[at].len() != 3 {
            bail!(page, "\"{}\" isn't in two languages", ROWS[at]);
        }
        Ok(SyllabusName {
            id: text(Some(rows[at][1])),
            en: text(Some(rows[at][2])),
        })
    };
    let name = two(3)?;
    if name.id.is_none() {
        bail!(page, "the course has no name");
    }
    Ok(Syllabus {
        course_id: course_id.to_string(),
        code: code_sks[1].to_string(),
        curriculum_year: heading.and_then(|h| h[2].parse().ok()),
        sks: int(&page, &code_sks[2], "SKS")?,
        organizer: one(1),
        name,
        summary: two(4)?,
        content: two(5)?,
        outcomes: two(6)?,
        related: one(7),
        activities: two(8)?,
        references: one(9),
        assessment: two(10)?,
        notes: two(11)?,
        weeks: read_weeks(&page, weeks)?,
    })
}

/// A cell's text with its line breaks kept; None when empty. As TS: a `<br>` is a break, and `<p>`, `<li>`,
/// `<div>` and `<tr>` end with one.
fn text(cell: Option<Node<'_>>) -> Option<String> {
    let cell = cell?;
    let mut out = String::new();
    fn walk(node: Node<'_>, out: &mut String) {
        for child in node.child_nodes() {
            match child.doc().data(child.id()) {
                Data::Text(t) => out.push_str(t),
                Data::Element { name, .. } => {
                    if name == "br" {
                        out.push('\n');
                        continue;
                    }
                    walk(child, out);
                    if matches!(name.as_str(), "p" | "li" | "div" | "tr") {
                        out.push('\n');
                    }
                }
                _ => {}
            }
        }
    }
    walk(cell, &mut out);
    let lines: Vec<String> = out
        .split('\n')
        .map(clean)
        .filter(|l| !l.is_empty())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

fn read_weeks(page: &Page<'_>, table: Node<'_>) -> Result<Vec<SyllabusWeeksItem>> {
    let rows: Vec<Vec<Node<'_>>> = rows_of(table).into_iter().map(cells_of).collect();
    let Some(header) = rows.iter().position(|cells| {
        cells.len() == WEEK_HEADER.len() && cells.iter().all(|c| c.tag() == "th")
    }) else {
        bail!(page, "the weekly plan has no header");
    };
    let labels: Vec<String> = rows[header].iter().map(|c| text_of(*c)).collect();
    expect_labels(page, &labels, &WEEK_HEADER, "the weekly plan header")?;
    let mut out = Vec::new();
    for cells in &rows[header + 1..] {
        // "Belum ada": none yet.
        if cells.len() == 1 {
            continue;
        }
        if cells.len() != WEEK_HEADER.len() {
            bail!(page, "a week has {} cells", cells.len());
        }
        let t: Vec<Option<String>> = cells.iter().map(|c| text(Some(*c))).collect();
        out.push(SyllabusWeeksItem {
            week: t[0].clone().unwrap_or_default(),
            topic: t[1].clone().unwrap_or_default(),
            subtopics: t[2].clone(),
            outcomes: t[3].clone(),
            sources: t[4].clone(),
        });
    }
    Ok(out)
}
