//! SIX's graduation progress (`/statusmhs/transkrip/kurikulum/{sid}`, "Transkrip Posisi Kurikulum",
//! `readers/progress.ts`): the Student's courses placed in their curriculum by stage and recommended
//! semester, SIX's IP and passed SKS per stage, the IPK, and SKS by kind of course. A course whose code or
//! status it can't read, or an SKS-by-kind row whose kind it can't, is left out; an SKS, grade or term it
//! can't read is left blank and the row noted.

use super::common::*;
use super::transcript::SixIpk;
use crate::html::{Node, clean, parse};
use crate::sources::skipped::Skipped;
use edunex_core::grades::{check_index, is_letter_grade, term_index};
use edunex_core::models::{
    CourseKind, Progress, ProgressCourse, ProgressCourseStatus, ProgressSksByKindItem,
    ProgressStage, ProgressStageSemestersItem,
};
use regex::Regex;
use std::sync::LazyLock;

const HEADER: [&str; 7] = [
    "",
    "Kode",
    "Mata Kuliah",
    "Sifat",
    "SKS",
    "Nilai",
    "Semester Pengambilan",
];
// Without the grade column a course can't be told graded from in progress, and without the kind the planner
// can't tell a required course from an elective: no blank fits either, so a page without them is refused.
const COLUMNS: [Column; 6] = [
    COURSE_COLUMNS[0],
    COURSE_COLUMNS[1],
    COURSE_COLUMNS[2],
    required("kind", &["Sifat", "Type"]),
    required("grade", &["Nilai", "Grade"]),
    column(
        "term",
        &["Semester Pengambilan", "Term Taken", "Semester Taken"],
    ),
];
const KINDS_HEADER: [&str; 2] = ["Jenis Mata Kuliah", "SKS"];
const KINDS_COLUMNS: [Column; 2] = [
    required("label", &["Jenis Mata Kuliah", "Course Type"]),
    column("sks", &["SKS", "Credits", "Credit"]),
];

/// "Sifat": W wajib, PD pilihan dalam prodi, PL pilihan luar prodi.
fn kind_of_code(code: &str) -> CourseKind {
    match code {
        "W" => CourseKind::Required,
        "PD" => CourseKind::ProgramElective,
        "PL" => CourseKind::OutsideElective,
        _ => CourseKind::Other,
    }
}

fn kind_of_label(label: &str) -> Option<CourseKind> {
    match label {
        "wajib" => Some(CourseKind::Required),
        "pilihan dalam prodi" => Some(CourseKind::ProgramElective),
        "pilihan luar prodi" => Some(CourseKind::OutsideElective),
        _ => None,
    }
}

static ENTRY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([0-9]{4})[^0-9]+([123])$").unwrap());
static SKS_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Lulus [0-9]+ SKS / Nilai T [0-9]+ SKS$").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9]+").unwrap());
static SEMESTER_HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Kurikulum Semester [0-9]+$").unwrap());
static TRAILING_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)$").unwrap());
static STAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(.*?)\s*\((.*)\)$").unwrap());
static STAGE_IP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^IP \S+$").unwrap());
static STAGE_SKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^SKS Lulus [0-9]+$").unwrap());
static TERM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{4}-[123]$").unwrap());

/// The progress, and SIX's IPK with the SKS it covers (to check the transcript's); None when unreadable.
pub fn read_progress(html: &str, skipped: &Skipped) -> Result<(Progress, Option<SixIpk>)> {
    let doc = parse(html);
    let page = open_page(&doc, "curriculum position", skipped);
    let tables = doc.root().find("table").to_vec();
    let maps: Vec<Node<'_>> = tables
        .iter()
        .copied()
        .filter(|t| !t.find("tr.info").is_empty())
        .collect();
    if tables.len() < 3 || maps.len() != 1 {
        bail!(page, "its tables moved");
    }
    let (data, kinds) = (tables[0], tables[1]);

    // The Student's figures: each one SIX writes another way, or doesn't show, is blank, and noted.
    struct Figure<'d, T> {
        cell: Option<Node<'d>>,
        value: Option<T>,
        blank: bool,
    }
    fn figure<'d, T>(
        page: &Page<'d>,
        data: Node<'d>,
        labels: &[&str],
        position: usize,
        parse: impl FnOnce(Node<'d>) -> Result<Option<T>>,
    ) -> Result<Figure<'d, T>> {
        let Some(cell) = field(page, data, labels, position) else {
            note_blank(
                page,
                labels[0],
                &format!("the student data has no {} row", labels[0]),
            );
            return Ok(Figure {
                cell: None,
                value: None,
                blank: true,
            });
        };
        let mut detail = details(page);
        let value = detail.of_opt("figure", Some(cell), parse)?;
        detail.note(|| row_text(&cell.parent().map(cells_of).unwrap_or_default()));
        Ok(Figure {
            cell: Some(cell),
            value,
            blank: detail.blank("figure"),
        })
    }
    let entry = figure(
        &page,
        data,
        &["Tahun Masuk", "Year of Entry", "Entry Year"],
        5,
        |cell| entry_term(&page, &text_of(cell)),
    )?;
    let ipk = figure(
        &page,
        data,
        &["Indeks Prestasi Kumulatif", "GPA", "Cumulative GPA"],
        7,
        |cell| index_value(&page, &text_of(cell), "IPK"),
    )?;
    let sks = figure(&page, data, &["SKS", "Credits"], 8, |cell| {
        passed_and_incomplete(&page, &text_of(cell)).map(Some)
    })?;
    // SIX says what its IPK covers in a tooltip: "dari 125 SKS".
    let ipk_sks = ipk
        .cell
        .and_then(|cell| cell.find("[title]").attr("title"))
        .and_then(|title| NUMBER.find(title))
        .and_then(|m| m.as_str().parse::<f64>().ok());

    let progress = Progress {
        entry_term: entry.value,
        ipk: ipk.value,
        sks_passed: sks.value.map(|v| v.0),
        sks_incomplete: sks.value.map(|v| v.1),
        sks_by_kind: read_kinds(&page, kinds)?,
        stages: read_stages(&page, maps[0])?,
    };
    let six_ipk = (!ipk.blank).then_some(SixIpk {
        value: ipk.value,
        sks: ipk_sks,
    });
    Ok((progress, six_ipk))
}

/// "2023 semester 1" → "2023-1".
fn entry_term(page: &Page<'_>, text: &str) -> Result<Option<String>> {
    if text.is_empty() {
        return Ok(None);
    }
    match ENTRY.captures(text) {
        Some(m) => Ok(Some(format!("{}-{}", &m[1], &m[2]))),
        None => bail!(page, "entry term \"{text}\" isn't a term"),
    }
}

/// "Lulus 125 SKS / Nilai T 0 SKS": SKS passed and SKS graded T.
fn passed_and_incomplete(page: &Page<'_>, text: &str) -> Result<(f64, f64)> {
    let numbers: Vec<f64> = NUMBER
        .find_iter(text)
        .map(|m| m.as_str().parse().unwrap_or(f64::NAN))
        .collect();
    if numbers.len() != 2 || (page.lang == Lang::Id && !SKS_LINE.is_match(text)) {
        bail!(page, "SKS \"{text}\" isn't readable");
    }
    Ok((numbers[0], numbers[1]))
}

fn read_kinds(page: &Page<'_>, table: Node<'_>) -> Result<Vec<ProgressSksByKindItem>> {
    let mut rows: Vec<Vec<Node<'_>>> = rows_of(table).into_iter().map(cells_of).collect();
    let header = if rows.is_empty() {
        None
    } else {
        Some(rows.remove(0))
    };
    let kind = columns(
        page,
        &header.as_deref().map(labels_of).unwrap_or_default(),
        &KINDS_COLUMNS,
        &KINDS_HEADER,
        "the SKS by kind header",
    )?;
    page.skipped.each(
        rows,
        |cells| row_text(cells),
        |cells| {
            if width_of(cells) != kind.width {
                bail!(page, "an SKS by kind row has the wrong cells");
            }
            let label = kind.cell(cells, "label").map(text_of).unwrap_or_default();
            let mut detail = details(page);
            let sks = detail.of("sks", kind.cell(cells, "sks"), |cell| {
                int(page, &text_of(cell), "SKS by kind")
            })?;
            detail.note(|| row_text(cells));
            let known = if page.lang == Lang::Id {
                kind_of_label(&label.to_lowercase())
            } else {
                None
            };
            Ok(ProgressSksByKindItem {
                kind: known.unwrap_or(CourseKind::Other),
                label,
                sks,
            })
        },
    )
}

struct StageDraft {
    name: String,
    ip: Option<f64>,
    sks_passed: Option<f64>,
    semesters: Vec<ProgressStageSemestersItem>,
    /// SIX's IP for the stage, or a course's grade in it, can't be read yet: its IP goes unchecked.
    unread: bool,
}

fn read_stages(page: &Page<'_>, table: Node<'_>) -> Result<Vec<ProgressStage>> {
    let mut stages: Vec<StageDraft> = Vec::new();
    let mut list = page.skipped.list();
    let mut header: Option<Columns> = None;
    let mut total = false;
    for row in rows_of(table) {
        let cells = cells_of(row);
        if total || cells.is_empty() {
            bail!(page, "a row is out of place");
        }
        if row.has_class("info") {
            // A stage heading has one cell; the overall total has two, and nothing in it is read.
            match cells.len() {
                1 => stages.push(read_stage_heading(page, cells[0])?),
                2 => total = true,
                _ => bail!(page, "a stage heading has the wrong cells"),
            }
        } else if row.has_class("warning") {
            let Some(stage) = stages.last_mut().filter(|_| cells.len() == 1) else {
                bail!(page, "a semester heading is out of place");
            };
            let text = text_of(cells[0]);
            if page.lang == Lang::Id && !SEMESTER_HEADING.is_match(&text) {
                bail!(page, "semester heading \"{text}\" isn't readable");
            }
            let number = TRAILING_NUMBER
                .captures(&text)
                .map_or(text.clone(), |m| m[1].to_string());
            stage.semesters.push(ProgressStageSemestersItem {
                semester: int(page, &number, "curriculum semester")?,
                courses: Vec::new(),
            });
        } else if cells.iter().all(|cell| cell.tag() == "th") {
            header = Some(columns(
                page,
                &labels_of(&cells),
                &COLUMNS,
                &HEADER,
                "the course header",
            )?);
        } else {
            let Some(stage) = stages.last_mut().filter(|s| !s.semesters.is_empty()) else {
                bail!(page, "a course row is outside a semester");
            };
            let Some(under) = header.as_ref() else {
                bail!(page, "a course row comes before its header");
            };
            if let Some((course, unread)) =
                list.item_with(|| row_text(&cells), || read_course(page, under, &cells))?
            {
                stage
                    .semesters
                    .last_mut()
                    .expect("checked")
                    .courses
                    .push(course);
                if unread {
                    stage.unread = true;
                }
            }
        }
    }
    list.done()?;
    if !total {
        bail!(page, "the overall total is missing");
    }
    Ok(stages
        .into_iter()
        .map(|stage| {
            let courses: Vec<&ProgressCourse> = stage
                .semesters
                .iter()
                .flat_map(|s| s.courses.iter())
                .collect();
            let blank = stage.unread
                || courses
                    .iter()
                    .any(|c| c.sks.is_none() && is_letter_grade(c.grade.as_deref()));
            let sum = term_index(courses.iter().map(|c| (c.sks, c.grade.as_deref())));
            ProgressStage {
                name: stage.name,
                ip: check_index(stage.ip, None, sum, blank),
                sks_passed: stage.sks_passed,
                semesters: stage.semesters,
            }
        })
        .collect())
}

/// "Tahap Sarjana (IP 3.18 / SKS Lulus 107)": the stage's name, then SIX's IP and passed SKS. A figure the
/// app can't read is blank, and the heading noted. Before anything in a stage is graded, SIX writes its name
/// alone ("Tahap Persiapan Bersama").
fn read_stage_heading(page: &Page<'_>, cell: Node<'_>) -> Result<StageDraft> {
    let text = text_of(cell);
    let draft = |name: String, ip, sks_passed, unread| StageDraft {
        name,
        ip,
        sks_passed,
        semesters: Vec::new(),
        unread,
    };
    if !text.is_empty() && !text.contains(['(', ')']) {
        return Ok(draft(text, None, None, false));
    }
    let Some(found) = STAGE.captures(&text).filter(|m| !m[1].is_empty()) else {
        bail!(page, "stage \"{text}\" isn't readable");
    };
    let parts: Vec<String> = found[2].split('/').map(clean).collect();
    let (ip, sks) = (parts.first().cloned(), parts.get(1).cloned());
    let mut detail = details(page);
    let ip_value = detail.of_opt("ip", Some(cell), |_| {
        let Some(ip) = ip
            .as_deref()
            .filter(|ip| page.lang != Lang::Id || STAGE_IP.is_match(ip))
        else {
            bail!(
                page,
                "stage IP \"{}\" isn't readable",
                ip.as_deref().unwrap_or("")
            );
        };
        index_value(page, ip.split(' ').next_back().unwrap_or(""), "stage IP")
    })?;
    let sks_value = detail.of("sks", Some(cell), |_| {
        let Some(sks) = sks
            .as_deref()
            .filter(|sks| page.lang != Lang::Id || STAGE_SKS.is_match(sks))
        else {
            bail!(
                page,
                "stage SKS \"{}\" isn't readable",
                sks.as_deref().unwrap_or("")
            );
        };
        int(page, sks.split(' ').next_back().unwrap_or(""), "stage SKS")
    })?;
    detail.note(|| text.clone());
    Ok(draft(
        found[1].to_string(),
        ip_value,
        sks_value,
        detail.blank("ip"),
    ))
}

fn read_course(
    page: &Page<'_>,
    header: &Columns,
    cells: &[Node<'_>],
) -> Result<(ProgressCourse, bool)> {
    if width_of(cells) != header.width {
        bail!(page, "a course row has {} cells", cells.len());
    }
    let code_cell = header.need(cells, "code")?;
    let code = course_code(page, code_cell, "course code")?;
    let name = text_of(header.need(cells, "name")?);
    let kind_code = text_of(header.need(cells, "kind")?);
    let grade_cell = header.need(cells, "grade")?;
    // Not graded, in one cell over the grade and the term: a green label for exempt (its title says why), a
    // red one for not taken. A label it doesn't know leaves the row out: no blank fits.
    let label = spans_several(grade_cell).then(|| grade_cell.find(".label"));
    if let Some(label) = &label {
        if label.len() != 1 {
            bail!(page, "course {code} has an unknown status");
        }
        if !label.has_class("label-success") && !label.has_class("label-danger") {
            bail!(
                page,
                "course {code} has an unknown status \"{}\"",
                clean(&label.text())
            );
        }
    }
    let mut detail = details(page);
    let curriculum_year = detail.of_opt("curriculum", Some(code_cell), |cell| {
        curriculum_mark(page, cell, "course code")
    })?;
    let sks = detail.of("sks", header.cell(cells, "sks"), |cell| {
        int(page, &text_of(cell), "SKS")
    })?;
    let base = |status, grade, term, note| ProgressCourse {
        code: code.clone(),
        curriculum_year,
        name: name.clone(),
        kind: kind_of_code(&kind_code),
        kind_code: kind_code.clone(),
        sks,
        status,
        grade,
        term,
        note,
    };
    let course = match label {
        Some(label) if label.has_class("label-success") => {
            let note = label
                .attr("title")
                .map(crate::html::js_trim)
                .filter(|t| !t.is_empty());
            base(
                ProgressCourseStatus::Exempt,
                None,
                None,
                note.map(String::from),
            )
        }
        Some(_) => base(ProgressCourseStatus::NotTaken, None, None, None),
        None => {
            let grade = detail.of_opt("grade", Some(grade_cell), |cell| {
                let text = text_of(cell);
                let letters =
                    (1..=2).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_uppercase());
                if !text.is_empty() && !letters {
                    bail!(page, "course {code}'s grade \"{text}\" isn't a grade");
                }
                Ok((!text.is_empty()).then_some(text))
            })?;
            let term = detail.of("term", header.cell(cells, "term"), |cell| {
                let text = text_of(cell);
                if !TERM.is_match(&text) {
                    bail!(page, "course {code}'s term \"{text}\" isn't a term");
                }
                Ok(text)
            })?;
            // Graded when SIX shows anything there, even a grade the app can't read yet.
            let status = if text_of(grade_cell).is_empty() {
                ProgressCourseStatus::InProgress
            } else {
                ProgressCourseStatus::Graded
            };
            base(status, grade, term, None)
        }
    };
    detail.note(|| row_text(cells));
    Ok((course, detail.blank("grade")))
}
