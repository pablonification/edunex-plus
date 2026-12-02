//! "Laporkan masalah" (src/app/shell/report-dialog.tsx, ADR 0007): what goes to the app's maintainer, said
//! plainly before anything does, from the report the engine built and scrubbed (`crates/engine/src/report`);
//! an optional note; the ways to send it (straight to the relay when the app has one, then LINE and GitHub).
//! The words for each problem are `src/core/report.ts`'s.

use super::world::Words;
use edunex_core::models::{ProblemReport, ReportProblem, ReportProblemKind};
use edunex_core::strings::Var;

/// The maintainer on LINE (`MAINTAINER_LINE` in src/core/links.ts).
pub const MAINTAINER_LINE: &str = "arqilasp12";

/// Each feed's page, named as the screens that show its data name it.
fn page_key(feed: &str) -> Option<&'static str> {
    Some(match feed {
        "six.status" => "report.page.status",
        "six.schedule" | "six.checkIn" => "report.page.schedule",
        "six.transcript" => "report.page.grades",
        "six.curriculum" => "report.page.curriculum",
        "six.krs" => "report.page.krs",
        "six.bills" => "report.page.ukt",
        "edunex.account" => "report.page.account",
        "edunex.courses" => "report.page.courses",
        "edunex.tasks" => "report.page.tasks",
        "edunex.materials" => "report.page.materials",
        "edunex.notifications" => "report.page.notifications",
        _ => return None,
    })
}

pub fn page_name(feed: &str, w: &Words) -> Option<String> {
    page_key(feed).map(|k| w.t(k))
}

/// "/app/mahasiswa:18223901+2026-1/keuangan?bulan=202610" → "/keuangan".
pub fn page_label(path: &str) -> String {
    let mut rest = path;
    if let Some(after) = rest.strip_prefix("/app/mahasiswa:") {
        rest = after.find('/').map_or("", |i| &after[i..]);
    }
    let rest = rest.split('?').next().unwrap_or("");
    if rest.is_empty() {
        "/".into()
    } else {
        rest.into()
    }
}

/// What went wrong, in a sentence (`problemHeading`).
pub fn problem_heading(problem: &ReportProblem, w: &Words) -> String {
    let page = page_name(&problem.feed, w);
    if problem.kind == ReportProblemKind::Skipped {
        return w.tv(
            "report.skipped",
            &[
                ("count", Var::Num(problem.rows.len() as f64)),
                ("page", Var::Str(page.unwrap_or_else(|| "SIX".into()))),
            ],
        );
    }
    let six = problem.feed.starts_with("six.");
    match (six, page) {
        (true, Some(page)) => w.ts("report.changed.six", "page", &page),
        (true, None) => w.t("report.changed.sixAny"),
        (false, Some(page)) => w.ts("report.changed.edunex", "page", &page),
        (false, None) => w.t("report.changed.edunexAny"),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProblemView {
    pub heading: String,
    /// The rows left out (a skipped problem).
    pub rows: Vec<String>,
    pub page_goes: bool,
    /// The technical part: the engine's own lines, then each page's address and markup.
    pub technical: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReportView {
    pub title: String,
    pub lead: String,
    pub sent_title: String,
    pub problems: Vec<ProblemView>,
    pub nothing_kept: Option<String>,
    pub log_goes: Option<String>,
    pub app: String,
    pub student: Option<String>,
    pub details: String,
    pub log: String,
    pub note_label: String,
    pub note_placeholder: String,
    pub how: String,
    /// "Kirim langsung" (only with the relay), LINE, GitHub: name and who reads it there.
    pub ways: Vec<(String, String)>,
    pub relay: bool,
}

pub fn view(report: &ProblemReport, os: &str, relay: bool, auto: bool, w: &Words) -> ReportView {
    let problems = report
        .problems
        .iter()
        .map(|p| {
            let mut technical: Vec<(String, String)> = Vec::new();
            let lines: Vec<String> = if p.kind == ReportProblemKind::Changed {
                vec![p.check.clone()]
            } else {
                p.rows.iter().map(|r| r.why.clone()).collect()
            };
            for line in lines {
                technical.push((String::new(), line));
            }
            if let Some(r) = p.reproduces {
                let id = serde_json::to_value(r)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default();
                technical.push((String::new(), w.t(&format!("report.reproduces.{id}"))));
            }
            for page in &p.pages {
                technical.push((page_label(&page.path), page.body.clone()));
            }
            ProblemView {
                heading: problem_heading(p, w),
                rows: if p.kind == ReportProblemKind::Skipped {
                    p.rows.iter().map(|r| r.row.clone()).collect()
                } else {
                    Vec::new()
                },
                page_goes: !p.pages.is_empty(),
                technical,
            }
        })
        .collect();
    let log = report.log.clone().unwrap_or_default();
    let student = report.student.as_ref().map(|s| {
        let parts: Vec<String> = [
            s.program.clone(),
            s.entry_year.map(|y| format!("{}", y as i64)),
            s.semester.map(|n| format!("{}", n as i64)),
        ]
        .into_iter()
        .flatten()
        .collect();
        parts.join(" · ")
    });
    let mut ways = Vec::new();
    if relay {
        ways.push((w.t("report.relay"), w.t("report.relayHint")));
    }
    ways.push((
        w.t("report.line"),
        w.ts("report.lineHint", "id", MAINTAINER_LINE),
    ));
    ways.push((w.t("report.github"), w.t("report.githubHint")));
    ReportView {
        title: w.t("report.title"),
        lead: w.t(if relay && auto {
            "report.leadAuto"
        } else {
            "report.lead"
        }),
        sent_title: w.t("report.sent"),
        nothing_kept: report
            .problems
            .is_empty()
            .then(|| w.t("report.nothingKept")),
        log_goes: (!log.is_empty()).then(|| w.t("report.logGoes")),
        app: w.tv(
            "report.app",
            &[
                ("version", Var::Str(report.version.clone())),
                ("os", Var::Str(os.into())),
            ],
        ),
        student: student.filter(|s| !s.is_empty()),
        details: w.t("report.details"),
        log: log
            .iter()
            .map(|e| {
                let level = serde_json::to_value(e.level)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_default();
                format!("{}  {level}  {}  {}", w.f.time(e.at), e.area, e.message)
            })
            .collect::<Vec<_>>()
            .join("\n"),
        note_label: w.t("report.note"),
        note_placeholder: w.t("report.notePlaceholder"),
        how: w.t("report.how"),
        problems,
        ways,
        relay,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang;
    use edunex_core::models::{ReportPage, ReportPageSystem, SkippedRow};

    fn problem(feed: &str, kind: ReportProblemKind) -> ReportProblem {
        ReportProblem {
            feed: feed.into(),
            datasets: vec![],
            kind,
            check: "the table has no 'Kode' column".into(),
            rows: vec![],
            at: 0.0,
            pages: vec![ReportPage {
                system: ReportPageSystem::Six,
                path: "/app/mahasiswa:18223901+2026-1/keuangan?bulan=202610".into(),
                status: 200.0,
                body: "<table></table>".into(),
            }],
            reproduces: None,
            cells: None,
            impact: None,
            item: None,
        }
    }

    #[test]
    fn a_page_address_loses_the_students_part_and_its_query() {
        assert_eq!(
            page_label("/app/mahasiswa:18223901+2026-1/keuangan?bulan=202610"),
            "/keuangan"
        );
        assert_eq!(page_label("/app/mahasiswa:x"), "/");
        assert_eq!(page_label("/home"), "/home");
    }

    #[test]
    fn each_problem_is_a_sentence_naming_its_page() {
        let w = Words::new(Lang::Id, 0.0);
        let changed = problem("six.bills", ReportProblemKind::Changed);
        assert_eq!(
            problem_heading(&changed, &w),
            w.ts("report.changed.six", "page", &w.t("report.page.ukt"))
        );
        assert_eq!(
            problem_heading(&problem("edunex.x", ReportProblemKind::Changed), &w),
            w.t("report.changed.edunexAny")
        );
        let mut skipped = problem("six.krs", ReportProblemKind::Skipped);
        skipped.rows = vec![SkippedRow {
            row: "IF2110 | 01".into(),
            why: "no sks".into(),
            blank: None,
        }];
        let view = view(
            &ProblemReport {
                format: 1,
                version: "1.0.0".into(),
                at: 0.0,
                sources: vec![],
                problems: vec![changed, skipped],
                log: None,
                student: None,
            },
            "linux (x86_64)",
            false,
            false,
            &w,
        );
        assert_eq!(view.problems[1].rows, ["IF2110 | 01"]);
        assert!(view.problems[0].page_goes);
        assert_eq!(view.problems[0].technical.last().unwrap().0, "/keuangan");
        assert_eq!(view.ways.len(), 2, "LINE and GitHub without a relay");
        assert!(view.app.contains("1.0.0") && view.app.contains("linux"));
    }
}
