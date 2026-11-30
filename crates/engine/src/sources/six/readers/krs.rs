//! The term's study plan (`/registrasi/rencanastudi/{sid}`, `readers/krs.ts`): when it was sent, approved by
//! the academic advisor and made official, its change round (URS), the UKT payment, and its courses with the
//! advisor's approval per course. The advisor chat on the same page is never read. A course whose code it
//! can't read is left out; a class, SKS, approval or time it can't read is left blank and its row noted.

use super::common::*;
use crate::html::{Node, parse};
use crate::sources::skipped::Skipped;
use edunex_core::models::{
    KrsCourse, KrsPlan, KrsPlanUkt, KrsState, KrsSteps, KrsStepsUndatedItem,
};

const COURSE_HEADER: [&str; 5] = ["Kode", "Mata Kuliah", "Kelas", "SKS", "Disetujui"];
const PLAN_COLUMNS: [Column; 5] = [
    COURSE_COLUMNS[0],
    COURSE_COLUMNS[1],
    COURSE_COLUMNS[2],
    column("classNo", &["Kelas", "Class"]),
    column("approved", &["Disetujui", "Approved"]),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Sent,
    Approved,
    Ukt,
    Legalized,
}

/// The status rows of each round, as recorded; on English pages they're taken in this order.
const PLAN_STEPS: [(&str, Step); 4] = [
    ("Pengiriman Rencana Studi", Step::Sent),
    ("Persetujuan Dosen Wali", Step::Approved),
    ("Pembayaran UKT", Step::Ukt),
    ("Pengesahan KSM", Step::Legalized),
];
const CHANGE_STEPS: [(&str, Step); 3] = [
    ("Pengiriman Rencana Studi", Step::Sent),
    ("Persetujuan Dosen Wali", Step::Approved),
    ("Pengesahan KSM Pengganti", Step::Legalized),
];
const CHANGE_HEADING: &str = "Penggantian Rencana Studi (URS)";
const NO_COURSES: &str = "Belum ada mata kuliah yang diambil";

/// A step SIX shows as done: at its time, or at one the app can't read yet (`stepDone`).
fn step_done(steps: &KrsSteps, step: Step) -> bool {
    let (at, undated) = match step {
        Step::Sent => (steps.sent_at, KrsStepsUndatedItem::SentAt),
        Step::Approved => (steps.approved_at, KrsStepsUndatedItem::ApprovedAt),
        Step::Legalized => (steps.legalized_at, KrsStepsUndatedItem::LegalizedAt),
        Step::Ukt => return false,
    };
    at.is_some() || steps.undated.as_ref().is_some_and(|u| u.contains(&undated))
}

pub fn read_krs(html: &str, skipped: &Skipped) -> Result<KrsPlan> {
    let doc = parse(html);
    let page = open_page(&doc, "KRS", skipped);
    let heading = doc.root().find(".page-header h1 small").first();
    let Some(heading) = heading else {
        bail!(page, "it names no term");
    };
    let tables = doc.root().find("table").to_vec();
    // Student data, the registration status, then the courses.
    let (data, status, courses) = (
        tables.first().copied(),
        tables.get(1).copied(),
        tables.get(2).copied(),
    );
    let (Some(data), Some(status)) = (data, status) else {
        bail!(page, "its tables moved");
    };
    if courses.is_none() && !no_courses_yet(&page) {
        bail!(page, "its tables moved");
    }
    let advisor = field(
        &page,
        data,
        &["Dosen Wali", "Academic Advisor", "Advisor"],
        6,
    );
    let max_sks = field(
        &page,
        data,
        &["Maksimal Beban", "Maximum Load", "Max Load"],
        10,
    );
    let mut detail = details(&page);
    let max = detail.of("maxSks", max_sks, |cell| {
        let text = text_of(cell);
        let lead: String = text.chars().take_while(char::is_ascii_digit).collect();
        int(
            &page,
            if lead.is_empty() { &text } else { &lead },
            "maximum SKS",
        )
    })?;
    detail.note(|| {
        max_sks
            .and_then(|c| c.parent())
            .map(|r| row_text(&cells_of(r)))
            .unwrap_or_default()
    });

    let (plan, change, ukt) = read_status(&page, status)?;
    let (list, sks) = match courses {
        Some(courses) => read_courses(&page, courses)?,
        None => (Vec::new(), Some(0.0)),
    };
    let latest = match &change {
        Some(change) if step_done(change, Step::Sent) => change,
        _ => &plan,
    };
    let state = if step_done(latest, Step::Legalized) {
        KrsState::Official
    } else if step_done(latest, Step::Approved) {
        KrsState::Approved
    } else if step_done(latest, Step::Sent) {
        KrsState::Sent
    } else {
        KrsState::NotSent
    };
    Ok(KrsPlan {
        term: term_from_heading(&page, &text_of(heading), "plan heading")?,
        advisor: advisor.map(text_of).filter(|t| !t.is_empty()),
        max_sks: max,
        state,
        plan,
        change,
        ukt,
        courses: list,
        sks,
    })
}

/// A Student who hasn't picked a course yet (#371): the plan's course panel holds only a note.
fn no_courses_yet(page: &Page<'_>) -> bool {
    let panels = page
        .doc
        .root()
        .find(r#"form[action*="/registrasi/rencanastudi/"] .panel"#);
    let Some(panel) = panels.first() else {
        return false;
    };
    let body: Vec<Node<'_>> = panel
        .children()
        .into_iter()
        .filter(|c| c.has_class("panel-body"))
        .collect();
    let body_children: Vec<Node<'_>> = body.iter().flat_map(|b| b.children()).collect();
    let note: Vec<Node<'_>> = body_children
        .iter()
        .copied()
        .filter(|c| c.has_class("alert"))
        .collect();
    if body_children.len() != 1 || note.len() != 1 {
        return false;
    }
    // SIX's English page was never recorded: there, the note alone in its place is enough.
    page.lang != Lang::Id || text_of(note[0]) == NO_COURSES
}

type Status = (KrsSteps, Option<KrsSteps>, Option<KrsPlanUkt>);

fn read_status(page: &Page<'_>, table: Node<'_>) -> Result<Status> {
    // The plan's rows, then (after its heading row) the change round's.
    let mut rounds: Vec<Vec<Vec<Node<'_>>>> = vec![Vec::new()];
    for row in rows_of(table) {
        let cells = cells_of(row);
        if cells.len() == 1 {
            if page.lang == Lang::Id && text_of(cells[0]) != CHANGE_HEADING {
                bail!(page, "status heading \"{}\" isn't known", text_of(cells[0]));
            }
            rounds.push(Vec::new());
        } else if cells.len() == 2 && cells[0].tag() == "th" {
            rounds.last_mut().expect("a round").push(cells);
        } else {
            bail!(page, "a status row has the wrong cells");
        }
    }
    if rounds.len() > 2 {
        bail!(page, "it shows more than one change round");
    }
    let mut ukt = None;
    let mut read = Vec::new();
    for (round, rows) in rounds.iter().enumerate() {
        let known: &[(&str, Step)] = if round == 0 {
            &PLAN_STEPS
        } else {
            &CHANGE_STEPS
        };
        let mut steps = KrsSteps {
            sent_at: None,
            approved_at: None,
            legalized_at: None,
            undated: None,
        };
        let mut undated = Vec::new();
        let mut seen = Vec::new();
        if page.lang != Lang::Id && rows.len() != known.len() {
            bail!(page, "a status round has unknown rows");
        }
        for (i, cells) in rows.iter().enumerate() {
            let (head, value) = (cells[0], cells[1]);
            let label = text_of(head);
            let step = if page.lang == Lang::Id {
                known
                    .iter()
                    .find(|(name, _)| *name == label)
                    .map(|(_, s)| *s)
            } else {
                Some(known[i].1)
            };
            // A row the app doesn't use.
            let Some(step) = step else { continue };
            seen.push(step);
            let mut detail = details(page);
            if step == Step::Ukt {
                let amount = if text_of(value).bytes().any(|b| b.is_ascii_digit()) {
                    detail.of_opt("ukt", Some(value), |cell| {
                        rupiah(page, &text_of(cell), "UKT")
                    })?
                } else {
                    None
                };
                ukt = Some(KrsPlanUkt {
                    paid: head.parent().is_some_and(|tr| tr.has_class("success")),
                    amount,
                });
            } else {
                // A time it can't read: SIX shows the step done (the cell holds a date), just not when.
                let name = match step {
                    Step::Sent => "sentAt",
                    Step::Approved => "approvedAt",
                    _ => "legalizedAt",
                };
                let at =
                    detail.of_opt(name, Some(value), |cell| stamp(page, &cell.text(), &label))?;
                let (slot, item) = match step {
                    Step::Sent => (&mut steps.sent_at, KrsStepsUndatedItem::SentAt),
                    Step::Approved => (&mut steps.approved_at, KrsStepsUndatedItem::ApprovedAt),
                    _ => (&mut steps.legalized_at, KrsStepsUndatedItem::LegalizedAt),
                };
                *slot = at;
                if detail.blank(name) {
                    undated.push(item);
                }
            }
            detail.note(|| row_text(&[head, value]));
        }
        // Sent, approved and made official are what the app shows: without one of them the state would be wrong.
        if let Some((name, _)) = known
            .iter()
            .find(|(_, s)| *s != Step::Ukt && !seen.contains(s))
        {
            bail!(
                page,
                "the {} round has no {name} row",
                if round == 0 { "plan" } else { "change" }
            );
        }
        if !undated.is_empty() {
            steps.undated = Some(undated);
        }
        read.push(steps);
    }
    let mut read = read.into_iter();
    let plan = read.next().expect("the plan round");
    Ok((plan, read.next(), ukt))
}

fn read_courses(page: &Page<'_>, table: Node<'_>) -> Result<(Vec<KrsCourse>, Option<f64>)> {
    let mut rows: Vec<Vec<Node<'_>>> = rows_of(table).into_iter().map(cells_of).collect();
    let header = if rows.is_empty() {
        None
    } else {
        Some(rows.remove(0))
    };
    let course = columns(
        page,
        &header.as_deref().map(labels_of).unwrap_or_default(),
        &PLAN_COLUMNS,
        &COURSE_HEADER,
        "the course header",
    )?;
    // The total row: an empty cell over the columns before SKS, the SKS, an empty cell.
    let total = if rows
        .last()
        .and_then(|r| r.first())
        .is_some_and(|c| spans_several(*c))
    {
        rows.pop()
    } else {
        None
    };
    let list = page.skipped.each(
        rows,
        |cells| row_text(cells),
        |cells| {
            if width_of(cells) != course.width {
                bail!(page, "a course row has {} cells", cells.len());
            }
            let code = text_of(course.need(cells, "code")?);
            let b = code.as_bytes();
            if !(b.len() == 6
                && b[..2].iter().all(u8::is_ascii_uppercase)
                && b[2..].iter().all(u8::is_ascii_digit))
            {
                bail!(page, "\"{code}\" isn't a course code");
            }
            let mut detail = details(page);
            let name = text_of(course.need(cells, "name")?);
            let class_no = detail.of("classNo", course.cell(cells, "classNo"), |cell| {
                Ok(text_of(cell))
            })?;
            let sks = detail.of("sks", course.cell(cells, "sks"), |cell| {
                int(page, &text_of(cell), "SKS")
            })?;
            let approved = detail.of("approved", course.cell(cells, "approved"), |cell| {
                Ok(!cell.find(".fa-check").is_empty())
            })?;
            detail.note(|| row_text(cells));
            Ok(KrsCourse {
                code,
                name,
                class_no,
                sks,
                approved,
            })
        },
    )?;
    let Some(total) = total else {
        let shown: Vec<String> = header
            .unwrap_or_default()
            .into_iter()
            .map(text_of)
            .filter(|t| !t.is_empty())
            .collect();
        note_blank(page, &shown.join(" · "), "the SKS total is missing");
        return Ok((list, None));
    };
    let mut detail = details(page);
    let sks = detail.of("sks", course.cell(&total, "sks"), |cell| {
        int(page, &text_of(cell), "SKS total")
    })?;
    detail.note(|| row_text(&total));
    Ok((list, sks))
}
