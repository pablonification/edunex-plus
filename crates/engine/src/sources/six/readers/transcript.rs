//! SIX's transcript by semester (`/statusmhs/transkrip/historis/{sid}`, `readers/transcript.ts`): every
//! course per term with its grade, SIX's IP per term, and SKS totals. Works out how each row counts (retakes,
//! rows off the transcript, T and missing grades) and checks SIX's IP and IPK against the rows. A course whose
//! code it can't read is left out; a grade, SKS or mark it can't read is left blank and the row noted: SIX's
//! IP and IPK then show unchecked, never next to a figure worked out without it.

use super::common::*;
use crate::html::{Node, parse};
use crate::sources::skipped::Skipped;
use edunex_core::grades::{check_index, cumulative_index, is_letter_grade, term_index};
use edunex_core::models::{Standing, Transcript, TranscriptCourse, TranscriptTerm};

const HEADER: [&str; 7] = [
    "",
    "Kode",
    "Mata Kuliah",
    "SKS",
    "Nilai",
    "Semester Kurikulum",
    "Masuk Transkrip",
];
const COLUMNS: [Column; 6] = [
    COURSE_COLUMNS[0],
    COURSE_COLUMNS[1],
    COURSE_COLUMNS[2],
    column("grade", &["Nilai", "Grade"]),
    column("semester", &["Semester Kurikulum", "Curriculum Semester"]),
    column(
        "mark",
        &["Masuk Transkrip", "In Transcript", "On Transcript"],
    ),
];
/// How SIX labels a term's IP ("NR 3.69"), in either language; on English pages any one word.
const IP_LABELS: [&str; 4] = ["NR", "GPA", "IP", "IPS"];

/// SIX's IPK and the SKS it says it covers, from the curriculum-position page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SixIpk {
    pub value: Option<f64>,
    pub sks: Option<f64>,
}

struct Row {
    course: TranscriptCourse,
    /// SIX writes its grade, or its mark, in a way the app can't read yet: how it counts isn't known.
    unread_grade: bool,
    unread_mark: bool,
}

struct Footer {
    sks: Option<f64>,
    ip: Option<f64>,
    ip_blank: bool,
}

struct RawTerm {
    term: String,
    rows: Vec<Row>,
    footer: Option<Footer>,
}

/// `six_ipk`: None when the curriculum-position page writes it in a way the app can't read yet.
pub fn read_transcript(
    html: &str,
    six_ipk: Option<SixIpk>,
    skipped: &Skipped,
) -> Result<Transcript> {
    let doc = parse(html);
    let page = open_page(&doc, "transcript", skipped);
    let tables = doc
        .root()
        .find("table")
        .filter(|t| !t.find("tr.info").is_empty());
    if tables.len() != 1 {
        bail!(page, "no table of semesters");
    }
    let mut terms: Vec<RawTerm> = Vec::new();
    let mut list = page.skipped.list();
    let mut header: Option<Columns> = None;
    let mut sks_taken: Option<Option<f64>> = None;
    for row in rows_of(tables.first().expect("one")) {
        let cells = cells_of(row);
        if row.has_class("info") {
            if cells.len() != 1 {
                bail!(page, "a semester heading has several cells");
            }
            let term = term_from_heading(&page, &text_of(cells[0]), "semester heading")?;
            terms.push(RawTerm {
                term,
                rows: Vec::new(),
                footer: None,
            });
        } else if row.has_class("warning") {
            let (Some(current), Some(header)) = (terms.last_mut(), header.as_ref()) else {
                bail!(page, "a total row is out of place");
            };
            if width_of(&cells) != header.width {
                bail!(page, "a total row is out of place");
            }
            // The SKS under the SKS column, the IP in the cell after it.
            let sks_cell = header.cell(&cells, "sks");
            let ip_cell = sks_cell.and_then(|c| {
                let at = cells.iter().position(|x| *x == c)?;
                cells.get(at + 1).copied()
            });
            let mut detail = details(&page);
            if current.footer.is_some() {
                sks_taken = Some(detail.of("taken", sks_cell, |cell| {
                    int(&page, &text_of(cell), "SKS taken")
                })?);
            } else {
                let sks = detail.of("sks", sks_cell, |cell| {
                    int(&page, &text_of(cell), "semester SKS")
                })?;
                let ip = detail.of_opt("ip", ip_cell, |cell| term_ip(&page, &text_of(cell)))?;
                current.footer = Some(Footer {
                    sks,
                    ip,
                    ip_blank: detail.blank("ip"),
                });
            }
            detail.note(|| row_text(&cells));
        } else if cells.iter().all(|cell| cell.tag() == "th") {
            header = Some(columns(
                &page,
                &labels_of(&cells),
                &COLUMNS,
                &HEADER,
                "the course header",
            )?);
        } else {
            let Some(current) = terms.last_mut().filter(|t| t.footer.is_none()) else {
                bail!(page, "a course row is outside a semester");
            };
            let Some(under) = header.as_ref() else {
                bail!(page, "a course row comes before its header");
            };
            if let Some(course) =
                list.item_with(|| row_text(&cells), || read_row(&page, under, &cells))?
            {
                current.rows.push(course);
            }
        }
    }
    list.done()?;
    let Some(sks_taken) = sks_taken.filter(|_| terms.iter().all(|t| t.footer.is_some())) else {
        bail!(page, "a total row is missing");
    };
    let mut seen: Vec<&str> = Vec::new();
    for term in &terms {
        if seen.contains(&term.term.as_str()) {
            bail!(page, "a semester appears twice");
        }
        seen.push(&term.term);
    }
    // Oldest first, whatever SIX's order: which attempt of a course is the newest depends on it.
    terms.sort_by(|a, b| a.term.cmp(&b.term));
    Ok(assemble(terms, sks_taken, six_ipk))
}

fn term_ip(page: &Page<'_>, text: &str) -> Result<Option<f64>> {
    let words: Vec<&str> = text.split(' ').collect();
    let readable = words.len() == 2
        && !words[0].is_empty()
        && !words[1].is_empty()
        && (page.lang != Lang::Id || IP_LABELS.contains(&words[0]));
    if !readable {
        bail!(page, "semester IP \"{text}\" isn't readable");
    }
    index_value(page, words[1], "semester IP")
}

fn read_row(page: &Page<'_>, header: &Columns, cells: &[Node<'_>]) -> Result<Row> {
    if width_of(cells) != header.width {
        bail!(page, "a course row has {} cells", cells.len());
    }
    let code_cell = header.need(cells, "code")?;
    let code = course_code(page, code_cell, "course code")?;
    let name = text_of(header.need(cells, "name")?);
    let mut detail = details(page);
    let curriculum_year = detail.of_opt("curriculum", Some(code_cell), |cell| {
        curriculum_mark(page, cell, "course code")
    })?;
    let sks = detail.of("sks", header.cell(cells, "sks"), |cell| {
        int(page, &text_of(cell), "SKS")
    })?;
    let grade = detail.of_opt("grade", header.cell(cells, "grade"), |cell| {
        let grade = text_of(cell);
        let letters =
            (1..=2).contains(&grade.len()) && grade.bytes().all(|b| b.is_ascii_uppercase());
        if !grade.is_empty() && !letters {
            bail!(page, "grade \"{grade}\" isn't a grade");
        }
        Ok((!grade.is_empty()).then_some(grade))
    })?;
    let curriculum_semester =
        detail.of_opt("semester", header.cell(cells, "semester"), |cell| {
            int_or_null(page, &text_of(cell), "curriculum semester")
        })?;
    let on_transcript = detail.of("mark", header.cell(cells, "mark"), |cell| {
        if !cell.find(".fa-check").is_empty() {
            return Ok(true);
        }
        if !cell.find(".fa-times").is_empty() {
            return Ok(false);
        }
        bail!(page, "a transcript mark is neither ✓ nor ✗")
    })?;
    detail.note(|| row_text(cells));
    Ok(Row {
        course: TranscriptCourse {
            code,
            curriculum_year,
            name,
            sks,
            grade,
            curriculum_semester,
            on_transcript,
            standing: Standing::Unknown,
            attempt: 0.0,
        },
        unread_grade: detail.blank("grade"),
        unread_mark: detail.blank("mark"),
    })
}

/// How each row counts, attempt numbers, and SIX's figures next to the app's.
fn assemble(terms: Vec<RawTerm>, sks_taken: Option<f64>, six_ipk: Option<SixIpk>) -> Transcript {
    // Every row, oldest first, as (term, index in term).
    let all: Vec<(usize, usize)> = terms
        .iter()
        .enumerate()
        .flat_map(|(t, term)| (0..term.rows.len()).map(move |r| (t, r)))
        .collect();
    let row = |at: (usize, usize)| &terms[at.0].rows[at.1];
    let attempts = |code: &str| -> Vec<(usize, usize)> {
        all.iter()
            .copied()
            .filter(|at| row(*at).course.code == code)
            .collect()
    };
    let letter = |r: &Row| is_letter_grade(r.course.grade.as_deref());
    let standing_of = |at: (usize, usize)| -> Standing {
        let r = row(at);
        if r.unread_grade || r.unread_mark {
            return Standing::Unknown;
        }
        if r.course.grade.is_none() {
            return Standing::Pending;
        }
        if !letter(r) {
            return Standing::NoPoints;
        }
        let same = attempts(&r.course.code);
        if r.course.on_transcript == Some(true) {
            let last = same
                .iter()
                .copied()
                .rfind(|x| row(*x).course.on_transcript == Some(true) && letter(row(*x)));
            return if last == Some(at) {
                Standing::Counted
            } else {
                Standing::Replaced
            };
        }
        let index = same.iter().position(|x| *x == at).unwrap_or(0);
        if same[index + 1..].iter().any(|x| letter(row(*x))) {
            Standing::Replaced
        } else {
            Standing::OffTranscript
        }
    };
    // A term's IP counts every letter grade, on the transcript or not: a grade or SKS the app can't read
    // leaves it unchecked. The IPK also depends on the mark.
    let sks_blank = |c: &TranscriptCourse| c.sks.is_none() && is_letter_grade(c.grade.as_deref());
    let mut built: Vec<TranscriptTerm> = Vec::new();
    for (t, term) in terms.iter().enumerate() {
        let courses: Vec<TranscriptCourse> = term
            .rows
            .iter()
            .enumerate()
            .map(|(r, raw)| {
                let same = attempts(&raw.course.code);
                TranscriptCourse {
                    standing: standing_of((t, r)),
                    attempt: (same.iter().position(|x| *x == (t, r)).unwrap_or(0) + 1) as f64,
                    ..raw.course.clone()
                }
            })
            .collect();
        let footer = term.footer.as_ref().expect("every term has its total");
        let blank = footer.ip_blank
            || term.rows.iter().any(|r| r.unread_grade)
            || courses.iter().any(sks_blank);
        let sum = term_index(courses.iter().map(|c| (c.sks, c.grade.as_deref())));
        built.push(TranscriptTerm {
            term: term.term.clone(),
            ip: check_index(footer.ip, None, sum, blank),
            courses,
            sks: footer.sks,
        });
    }
    let rows: Vec<&TranscriptCourse> = built.iter().flat_map(|t| t.courses.iter()).collect();
    let counted: Vec<&&TranscriptCourse> = rows
        .iter()
        .filter(|c| c.standing == Standing::Counted)
        .collect();
    let unchecked = six_ipk.is_none()
        || rows.iter().any(|c| c.standing == Standing::Unknown)
        || counted.iter().any(|c| sks_blank(c));
    let ipk = check_index(
        six_ipk.and_then(|i| i.value),
        six_ipk.and_then(|i| i.sks),
        cumulative_index(
            counted
                .iter()
                .map(|c| (c.code.as_str(), c.sks, c.grade.as_deref())),
        ),
        unchecked,
    );
    Transcript {
        terms: built,
        sks_taken,
        ipk,
    }
}
