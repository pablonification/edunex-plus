//! SIX's student status page (`/app/mahasiswa:{nim}/statusmhs`, `six/status.ts`): who the Student is, this
//! term, and the term's courses with class, SKS and the exact attendance count. Also the NIM, from SIX's home
//! page. Who the Student is and the term must read, or SIX changed the page; the course table can change
//! alone, and then the rest still reads (ADR 0012). Its columns are found by their labels. A course row it
//! doesn't understand is left out; one with a detail it can't read is kept with that detail blank.

use super::html::{changed, clean, is_course_code, links, parse};
use crate::errors::{EngineError, ErrorKind};
use crate::html::{Document, Node};
use crate::sources::skipped::Skipped;
use edunex_core::models::{SixCourse, SixCourseAttendance, SixStudent, SkippedRow, SourceAsks};
use regex::Regex;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// Who the Student is and the term, and this term's courses, or why the course table can't be read.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusPage {
    pub student: SixStudent,
    /// The course rows left out, and the ones kept with a detail blank.
    pub skipped: Vec<SkippedRow>,
    /// The courses, or the table changing (VendorChanged).
    pub courses: Result<Vec<SixCourse>, EngineError>,
}

const PAGE: &str = "statusmhs";
/// "Semester 1-2026/2027" in the course list's title: term 1 of 2026/2027 is "2026-1".
static TERM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?-u:\b)([123])\s*-\s*([0-9]{4})\s*/\s*([0-9]{4})(?-u:\b)").unwrap()
});
/// Links that carry SIX's own id for the Student.
static STUDENT_ID: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    [
        Regex::new(r"/kelas/jadwal/mahasiswa/([0-9]+)").unwrap(),
        Regex::new(r"/transkrip/(?:historis|kurikulum)/([0-9]+)").unwrap(),
        Regex::new(r"[?&]mahasiswa_id=([0-9]+)").unwrap(),
    ]
});
static BRAND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[?&]context=mahasiswa:([0-9]+)").unwrap());
static NIM_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:/app/|[?&]context=)mahasiswa:([0-9]+)").unwrap());
static LECTURER_LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:/app/|[?&]context=)dosen:").unwrap());
static PROGRAM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{3})\s*/\s*(\S.*)$").unwrap());
/// A percentage as SIX shows it: "66.67%".
static PERCENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{1,3})(?:[.,]([0-9]+))?\s*%$").unwrap());
static NUMBERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").unwrap());

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Column {
    Code,
    Name,
    ClassNo,
    Sks,
    Attendance,
}

/// The course table's columns the app reads: their labels in SIX's Indonesian and English, any case, where
/// each was recorded (in 7 columns), and what a note calls it. The grade isn't read.
const COLUMNS: [(Column, &[&str], usize, &str); 5] = [
    (
        Column::Code,
        &["kode", "kode mk", "kode mata kuliah", "code", "course code"],
        1,
        "code",
    ),
    (
        Column::Name,
        &[
            "mata kuliah",
            "nama mata kuliah",
            "nama mk",
            "course",
            "course name",
            "course title",
            "subject",
        ],
        2,
        "name",
    ),
    (
        Column::ClassNo,
        &["kelas", "no kelas", "class", "section"],
        3,
        "class",
    ),
    (
        Column::Sks,
        &["sks", "credits", "credit", "credit units"],
        4,
        "SKS",
    ),
    (
        Column::Attendance,
        &["kehadiran", "presensi", "attendance", "presence"],
        5,
        "attendance",
    ),
];
const RECORDED_COLUMNS: usize = 7;
const DETAILS: [Column; 3] = [Column::ClassNo, Column::Sks, Column::Attendance];

fn called(column: Column) -> &'static str {
    COLUMNS.iter().find(|c| c.0 == column).map_or("", |c| c.3)
}

/// The Student's NIM, from the links on SIX's home page (or any page signed in as a student).
pub fn read_nim(html: &str) -> Result<String, EngineError> {
    let doc = parse(html);
    let brand = doc
        .root()
        .find("a.navbar-brand")
        .attr("href")
        .and_then(|href| BRAND.captures(href))
        .map(|c| c[1].to_string());
    let nim = brand.or_else(|| {
        links(&doc)
            .iter()
            .find_map(|href| NIM_LINK.captures(href).map(|c| c[1].to_string()))
    });
    match nim {
        Some(nim) => Ok(nim),
        // A lecturer's SIX links /app/dosen:… pages, none a student's: the app reads only a Student's.
        None if links(&doc).iter().any(|href| LECTURER_LINK.is_match(href)) => {
            Err(EngineError::action_needed(
                SourceAsks::Student,
                "SIX signed in a lecturer account, not a student's",
            ))
        }
        None => Err(changed("home", "no student pages are linked")),
    }
}

pub fn read_status_page(html: &str, nim: &str) -> Result<StatusPage, EngineError> {
    let doc = parse(html);
    let all = links(&doc);
    let own = format!("/app/mahasiswa:{nim}");
    if !all.iter().any(|href| href.starts_with(&own)) {
        return Err(changed(PAGE, "not this Student's page"));
    }
    let mut ids: Vec<String> = Vec::new();
    for href in &all {
        for pattern in STUDENT_ID.iter() {
            if let Some(found) = pattern.captures(href)
                && !ids.contains(&found[1].to_string())
            {
                ids.push(found[1].to_string());
            }
        }
    }
    if ids.len() != 1 {
        return Err(changed(
            PAGE,
            if ids.is_empty() {
                "no student id"
            } else {
                "more than one student id"
            },
        ));
    }
    let student_id = ids.remove(0);

    // The signed-in person, next to their icon in the top bar.
    let name = doc
        .root()
        .find("a.dropdown-toggle")
        .filter(|el| !el.find(".fa-user-circle-o").is_empty())
        .first()
        .map(|el| clean(&el.text()))
        .unwrap_or_default();
    if name.is_empty() {
        return Err(changed(PAGE, "no name"));
    }

    let (term, panel) = read_term(&doc)?;
    let program = read_program(&doc, nim);
    let student = SixStudent {
        nim: nim.to_string(),
        name,
        student_id,
        term,
        program: program.as_ref().map(|p| p.1.clone()),
        program_code: program.map(|p| p.0),
    };
    // The course table on its own: when it can't be read, who the Student is and the term still are.
    let skipped = Skipped::new();
    match read_course_table(panel, &skipped) {
        Ok(courses) => Ok(StatusPage {
            student,
            skipped: skipped.into_rows(),
            courses: Ok(courses),
        }),
        Err(error) if error.is(ErrorKind::VendorChanged) => Ok(StatusPage {
            student,
            skipped: Vec::new(),
            courses: Err(error),
        }),
        Err(error) => Err(error),
    }
}

/// "182 / Sistem dan Teknologi Informasi" in the Student's details table.
fn read_program(doc: &Document, nim: &str) -> Option<(String, String)> {
    let details = doc
        .root()
        .find("table")
        .filter(|table| table.find("td").iter().any(|td| clean(&td.text()) == nim))
        .first()?;
    details.find("td").iter().find_map(|td| {
        let text = clean(&td.text());
        PROGRAM
            .captures(&text)
            .map(|m| (m[1].to_string(), m[2].to_string()))
    })
}

/// This term, from the course list's title, and the panel that holds the list.
fn read_term(doc: &Document) -> Result<(String, Node<'_>), EngineError> {
    let title_of = |panel: Node<'_>| {
        panel
            .find(".panel-title")
            .first()
            .map(|t| clean(&t.text()))
            .unwrap_or_default()
    };
    let panel = doc
        .root()
        .find(".panel")
        .filter(|panel| TERM.is_match(&title_of(panel)))
        .first()
        .ok_or_else(|| changed(PAGE, "this term's course list is missing"))?;
    let title = title_of(panel);
    let found = TERM.captures(&title).expect("matched above");
    let first: u32 = found[2].parse().unwrap_or(0);
    let second: u32 = found[3].parse().unwrap_or(0);
    if second != first + 1 {
        return Err(changed(PAGE, "the term's years don't follow each other"));
    }
    Ok((format!("{}-{}", &found[2], &found[1]), panel))
}

/// A header label, folded: lower case, anything but letters and digits as one space.
fn label(text: &str) -> String {
    let lower = clean(text).to_lowercase();
    let mut out = String::new();
    let mut gap = false;
    for c in lower.chars() {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

/// Where each column is, by its label. A header all in the recorded layout but with words it doesn't know
/// (SIX's English, say) reads a column where it was recorded. A column that isn't there, or twice, is missing.
fn columns_of(headings: &[String]) -> BTreeMap<Column, usize> {
    let labels: Vec<String> = headings.iter().map(|h| label(h)).collect();
    let known = |text: &str| COLUMNS.iter().any(|c| c.1.contains(&text));
    let mut at = BTreeMap::new();
    for (column, words, recorded, _) in COLUMNS {
        let found: Vec<usize> = labels
            .iter()
            .enumerate()
            .filter(|(_, text)| words.contains(&text.as_str()))
            .map(|(i, _)| i)
            .collect();
        if found.len() == 1 {
            at.insert(column, found[0]);
        } else if found.is_empty() && labels.len() == RECORDED_COLUMNS && !known(&labels[recorded])
        {
            at.insert(column, recorded);
        }
    }
    at
}

fn read_course_table(panel: Node<'_>, skipped: &Skipped) -> Result<Vec<SixCourse>, EngineError> {
    let rows: Vec<Vec<Node<'_>>> = panel
        .find("table")
        .first()
        .map(|table| table.find("tr").to_vec())
        .unwrap_or_default()
        .into_iter()
        .map(|tr| tr.children_matching("th, td"))
        .collect();
    let Some(header) = rows.first() else {
        return Err(changed(PAGE, "the course table has a different layout"));
    };
    if header.iter().any(|cell| cell.tag() == "td") {
        return Err(changed(PAGE, "the course table has a different layout"));
    }
    let headings: Vec<String> = header.iter().map(|cell| clean(&cell.text())).collect();
    let at = columns_of(&headings);
    for column in [Column::Code, Column::Name] {
        if !at.contains_key(&column) {
            return Err(changed(
                PAGE,
                &format!("the course table has no {} column", called(column)),
            ));
        }
    }
    // A detail column that isn't there leaves that detail blank for every course, noted once.
    let missing: Vec<Column> = DETAILS
        .into_iter()
        .filter(|c| !at.contains_key(c))
        .collect();
    if !missing.is_empty() {
        let shown: Vec<&str> = headings
            .iter()
            .map(String::as_str)
            .filter(|h| !h.is_empty())
            .collect();
        let why: Vec<String> = missing
            .iter()
            .map(|c| format!("SIX {PAGE}: the course table has no {} column", called(*c)))
            .collect();
        skipped.blanked(&shown.join(" · "), &why.join("; "));
    }

    let shown = |cells: &[Node<'_>]| {
        cells
            .iter()
            .map(|cell| clean(&cell.text()))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let numbered: Vec<(usize, &Vec<Node<'_>>)> = rows.iter().skip(1).enumerate().collect();
    // The code and name say which course a row is: without them it's left out. Its class, SKS and
    // attendance are details: one SIX writes another way (a second percentage for sick days, #237) is left
    // blank, and the row noted, so the course still shows here and on Edunex's side.
    skipped.each(
        numbered,
        |(_, cells)| shown(cells),
        |(index, cells)| {
            let at_row = format!("course {}", index + 1);
            if cells.len() != header.len() {
                return Err(changed(
                    PAGE,
                    &format!("{at_row} has {} cells", cells.len()),
                ));
            }
            let text = |column: usize| clean(&cells[column].text());
            let code = text(at[&Column::Code]);
            let name = text(at[&Column::Name]);
            if !is_course_code(&code) {
                return Err(changed(PAGE, &format!("{at_row} has no course code")));
            }
            if name.is_empty() || is_course_code(&name) {
                return Err(changed(PAGE, &format!("{at_row} has no name")));
            }
            let mut blanked: Vec<String> = Vec::new();
            let detail = |column: Column| at.get(&column).copied();
            let class_no = match detail(Column::ClassNo) {
                None => None,
                Some(column) => {
                    let class_no = text(column);
                    if !class_no.is_empty()
                        && !(class_no.len() <= 3 && class_no.bytes().all(|b| b.is_ascii_digit()))
                    {
                        blanked
                            .push(changed(PAGE, &format!("{at_row} has no class number")).message);
                        None
                    } else if class_no.is_empty() {
                        None
                    } else {
                        Some(class_no)
                    }
                }
            };
            let sks = match detail(Column::Sks) {
                None => None,
                Some(column) => {
                    let sks = text(column);
                    if (1..=2).contains(&sks.len()) && sks.bytes().all(|b| b.is_ascii_digit()) {
                        Some(sks.parse::<f64>().unwrap_or(0.0))
                    } else {
                        blanked.push(changed(PAGE, &format!("{at_row} has no SKS")).message);
                        None
                    }
                }
            };
            let attendance = match detail(Column::Attendance) {
                None => None,
                Some(column) => match read_attendance(cells[column], &at_row) {
                    Ok(value) => value,
                    Err(error) if error.is(ErrorKind::VendorChanged) => {
                        blanked.push(error.message);
                        None
                    }
                    Err(error) => return Err(error),
                },
            };
            if !blanked.is_empty() {
                skipped.blanked(&shown(cells), &blanked.join("; "));
            }
            Ok(SixCourse {
                code,
                name,
                class_no,
                sks,
                attendance,
            })
        },
    )
}

/// The attendance cell shows a percentage; its tooltip has the exact count ("Hadir 4 dari 6 pertemuan"),
/// read as two numbers in a row, whatever the wording, that must agree with the percentage shown. With sick
/// days SIX shows a second percentage ("82.35% / 94.12%", #237): the first is the one read.
fn read_attendance(cell: Node<'_>, at: &str) -> Result<Option<SixCourseAttendance>, EngineError> {
    let shown = clean(&cell.text());
    let counts: Vec<Vec<u64>> = cell
        .find("[title]")
        .iter()
        .map(|el| {
            NUMBERS
                .find_iter(&clean(el.attr("title").unwrap_or("")))
                .map(|m| m.as_str().parse::<u64>().unwrap_or(u64::MAX))
                .collect::<Vec<_>>()
        })
        .filter(|numbers| !numbers.is_empty())
        .collect();
    if shown.is_empty() || shown == "-" {
        if !counts.is_empty() {
            return Err(changed(
                PAGE,
                &format!("{at}: attendance count without a percentage"),
            ));
        }
        return Ok(None);
    }
    if !counts.iter().any(|numbers| numbers.len() >= 2) {
        return Err(changed(
            PAGE,
            &format!("{at}: attendance without its count"),
        ));
    }
    // No meeting held yet: whatever percentage SIX shows.
    if counts.len() == 1 && counts[0] == [0, 0] {
        return Ok(Some(SixCourseAttendance {
            attended: 0.0,
            held: 0.0,
        }));
    }
    let mut percents = Vec::new();
    for part in shown.split('/') {
        match PERCENT.captures(crate::html::js_trim(part)) {
            Some(found) => percents.push((
                found[1].to_string(),
                found.get(2).map(|m| m.as_str().to_string()),
            )),
            None => {
                return Err(changed(
                    PAGE,
                    &format!("{at}: attendance isn't a percentage"),
                ));
            }
        }
    }
    let (whole, decimals) = &percents[0];
    let value: f64 = format!("{whole}.{}", decimals.as_deref().unwrap_or("0"))
        .parse()
        .unwrap_or(f64::NAN);
    // Within the rounding of the digits SIX shows.
    let digits = decimals.as_ref().map_or(0, String::len) as i32;
    let tolerance = 0.5 * 10f64.powi(-digits) + 1e-9;
    let mut fits: Vec<(u64, u64)> = Vec::new();
    for numbers in &counts {
        for pair in numbers.windows(2) {
            let (attended, held) = (pair[0], pair[1]);
            if held > 0
                && attended <= held
                && ((attended as f64 / held as f64) * 100.0 - value).abs() <= tolerance
                && !fits.contains(&(attended, held))
            {
                fits.push((attended, held));
            }
        }
    }
    match fits.as_slice() {
        [(attended, held)] => Ok(Some(SixCourseAttendance {
            attended: *attended as f64,
            held: *held as f64,
        })),
        [] => Err(changed(
            PAGE,
            &format!("{at}: attendance count and percentage disagree"),
        )),
        _ => Err(changed(
            PAGE,
            &format!("{at}: attendance has more than one count that fits"),
        )),
    }
}
