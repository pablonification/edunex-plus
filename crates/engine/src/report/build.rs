//! "Laporkan masalah" (`report/report.ts`, ADR 0007): the report a Student can send about a page the app
//! couldn't read, built from the pages kept for it ([`super::kept`]) and scrubbed ([`super::scrub`]) before it
//! goes anywhere, even to the window that shows it. Who the Student is comes from what the app already read,
//! and from the pages themselves; everyone else a page names is found on the page.
//!
//! Grades, amounts, IP and IPK and Edunex scores are made up for each report, from `seed`: the shape stays,
//! and two reports can't be compared to work the real values back.

use super::cells::find_cells;
use super::json_shape::{check_path, item_shape};
use super::kept::{Kept, KeptKind};
use super::reread::{Outcome, PageAgain, ReadAgainInput, Reading, reproduces};
use super::scrub::{
    FAKE_EDUNEX_ID, FAKE_NAME, FAKE_NIM, FAKE_SIX_ID, FakePeople, MadeUp, RecordRules,
    Replacements, Shapes, fake_index, is_person_object, name_forms, people_in_edunex,
    people_on_six_page, scrub_edunex_fields, scrub_patterns, scrub_record_text, scrub_six_records,
    six_student_ids, stable_hash, student_name_on_six_page, student_numbers, walk,
};
use crate::alerts::data::DataSource;
use crate::sources::six::pages::SixIdentity;
use edunex_core::json::number_to_string;
use edunex_core::models::{
    LogEntry, ProblemReport, ProblemReportSourcesItem, ReportAbout, ReportImpact, ReportPage,
    ReportPageSystem, ReportProblem, ReportProblemItem, ReportProblemKind, ReportStudent,
    SixStudent, SkippedRow, SourceId, SourceStatus,
};
use regex::{Captures, Regex};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::LazyLock;

/// What a report is built from.
pub struct ReportInput<'a> {
    /// What's kept now, the latest first.
    pub kept: &'a [Kept],
    pub about: &'a ReportAbout,
    /// The datasets as stored, and when each was last stored.
    pub data: &'a (dyn DataSource + Sync),
    pub statuses: &'a [SourceStatus],
    /// The app's own log, as it is.
    pub log: &'a [LogEntry],
    pub version: &'a str,
    pub now: f64,
    /// Picks this report's made-up values.
    pub seed: f64,
}

/// Made-up grades come out as often as real ones do: mostly A and AB.
const GRADES: [&str; 10] = ["A", "A", "A", "AB", "AB", "AB", "B", "B", "BC", "C"];

fn system_of(feed: &str) -> ReportPageSystem {
    if feed.starts_with("six.") {
        ReportPageSystem::Six
    } else {
        ReportPageSystem::Edunex
    }
}

fn source_of(about: &ReportAbout) -> Option<&'static str> {
    about.source.map(|s| match serde_json::to_value(s) {
        Ok(Value::String(s)) if s == "six" => "six",
        Ok(Value::String(s)) if s == "itb" => "itb",
        _ => "edunex",
    })
}

pub fn build_report(input: &ReportInput<'_>) -> ProblemReport {
    let about = input.about;
    let chosen: Vec<&Kept> = input
        .kept
        .iter()
        .filter(|kept| {
            source_of(about).is_none_or(|s| kept.feed.starts_with(&format!("{s}.")))
                && about
                    .datasets
                    .as_ref()
                    .filter(|d| !d.is_empty())
                    .is_none_or(|d| kept.datasets.iter().any(|name| d.contains(name)))
        })
        .collect();
    let scrub = ReportScrubber::new(input, &chosen);
    let sources = input
        .statuses
        .iter()
        .filter(|s| s.source != SourceId::Itb)
        .map(|s| ProblemReportSourcesItem {
            source: s.source,
            state: s.state,
            detail: s.detail.as_ref().map(|d| scrub.text(d)),
        })
        .collect();
    let problems = chosen
        .iter()
        .map(|kept| problem(input, &scrub, kept))
        .collect();
    let log = input
        .log
        .iter()
        .map(|entry| LogEntry {
            message: scrub.log(&entry.message),
            ..entry.clone()
        })
        .collect();
    ProblemReport {
        format: 2,
        version: input.version.to_string(),
        at: input.now,
        sources,
        problems,
        log: Some(log),
        student: student_of(input),
    }
}

fn six_student(input: &ReportInput<'_>) -> Option<SixStudent> {
    input
        .data
        .value("six.student")
        .and_then(|v| serde_json::from_value(v).ok())
}

/// Who sent it, coarsely: what SIX's pages already say. Nothing before SIX's status page first read.
fn student_of(input: &ReportInput<'_>) -> Option<ReportStudent> {
    static NIM_YEAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[0-9]{3}([0-9]{2})[0-9]{3}$").unwrap());
    let student = six_student(input)?;
    let entry = input
        .data
        .value("six.progress")
        .and_then(|p| {
            p.get("entryTerm")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .filter(|e| !e.is_empty());
    let from_nim = NIM_YEAR
        .captures(&student.nim)
        .map(|c| c[1].parse::<f64>().unwrap_or(0.0));
    let entry_year = match (&entry, from_nim) {
        (Some(entry), _) => Some(
            entry
                .get(..4)
                .and_then(|y| y.parse().ok())
                .unwrap_or(f64::NAN),
        ),
        (None, Some(year)) => Some(2000.0 + year),
        (None, None) => None,
    };
    let entry_term = entry
        .clone()
        .or_else(|| entry_year.map(|y| format!("{}-1", number_to_string(y))));
    Some(ReportStudent {
        program_code: student.program_code.clone(),
        program: student.program.clone(),
        entry_year,
        term: Some(student.term.clone()).filter(|t| !t.is_empty()),
        semester: semester_of(entry_term.as_deref(), &student.term),
    })
}

/// The Student's semester in `term`, counted from `entry`; a short term counts with the even one before it.
fn semester_of(entry: Option<&str>, term: &str) -> Option<f64> {
    static TERM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([0-9]{4})-([123])$").unwrap());
    let parse = |code: &str| {
        TERM.captures(code).map(|c| {
            (
                c[1].parse::<f64>().unwrap_or(0.0),
                c[2].parse::<f64>().unwrap_or(0.0).min(2.0),
            )
        })
    };
    let (from, now) = (parse(entry?)?, parse(term)?);
    let semester = (now.0 - from.0) * 2.0 + (now.1 - from.1) + 1.0;
    (semester >= 1.0).then_some(semester)
}

fn path_of(url: &str) -> String {
    url::Url::parse(url)
        .map(|u| {
            format!(
                "{}{}",
                u.path(),
                u.query().map(|q| format!("?{q}")).unwrap_or_default()
            )
        })
        .unwrap_or_default()
}

fn edunex_pathname(path: &str) -> String {
    url::Url::parse("https://edunex.invalid")
        .and_then(|base| base.join(path))
        .map(|u| u.path().to_string())
        .unwrap_or_default()
}

/// A row cut to its length ends in half a word or number (#301): it goes, the "…" stays.
fn whole_words(row: &str) -> String {
    static CUT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\s·]*…$").unwrap());
    if row.ends_with('…') {
        CUT.replace(row, "…").into_owned()
    } else {
        row.to_string()
    }
}

fn six_identity(student: Option<&SixStudent>) -> Option<SixIdentity> {
    student.map(|s| SixIdentity {
        nim: s.nim.clone(),
        student_id: s.student_id.clone(),
        term: s.term.clone(),
    })
}

fn problem(input: &ReportInput<'_>, scrub: &ReportScrubber, kept: &Kept) -> ReportProblem {
    let check = scrub.text(&kept.check);
    let rows: Vec<SkippedRow> = kept
        .rows
        .iter()
        .map(|row| SkippedRow {
            row: scrub.text(&whole_words(&row.row)),
            why: scrub.text(&row.why),
            blank: None,
        })
        .collect();
    let pages: Vec<ReportPage> = kept
        .pages
        .iter()
        .map(|page| scrub.page(&kept.feed, page))
        .collect();
    let changed = kept.kind == KeptKind::Changed;
    let who = six_identity(six_student(input).as_ref());
    let scrubbed_who = who.as_ref().map(|w| SixIdentity {
        nim: scrub.value(&w.nim),
        student_id: scrub.value(&w.student_id),
        term: w.term.clone(),
    });
    let get = |name: &str| input.data.value(name);
    let again = reproduces(
        &ReadAgainInput {
            feed: &kept.feed,
            at: kept.at,
            get: &get,
        },
        &Reading {
            pages: kept
                .pages
                .iter()
                .map(|p| PageAgain {
                    path: path_of(&p.url),
                    status: p.status,
                    body: p.body.clone(),
                })
                .collect(),
            who,
            expected: Outcome {
                check: changed.then(|| kept.check.clone()),
                rows: kept.rows.clone(),
            },
        },
        &Reading {
            pages: pages
                .iter()
                .map(|p| PageAgain {
                    path: p.path.clone(),
                    status: p.status as u16,
                    body: p.body.clone(),
                })
                .collect(),
            who: scrubbed_who,
            expected: Outcome {
                check: changed.then(|| check.clone()),
                rows: rows.clone(),
            },
        },
    );
    let pairs: Vec<(SkippedRow, SkippedRow)> = kept
        .rows
        .iter()
        .cloned()
        .zip(rows.iter().cloned())
        .collect();
    let cells = find_cells(&pairs, &pages);
    let item = item_of(kept, &check, &pages);
    ReportProblem {
        feed: kept.feed.clone(),
        datasets: kept.datasets.clone(),
        kind: if changed {
            ReportProblemKind::Changed
        } else {
            ReportProblemKind::Skipped
        },
        check,
        rows,
        at: kept.at,
        pages,
        reproduces: Some(again),
        cells: (!cells.is_empty()).then_some(cells),
        impact: Some(impact_of(input, kept)),
        item,
    }
}

/// For an Edunex answer that didn't fit: the item its check names, as a shape.
fn item_of(kept: &Kept, check: &str, pages: &[ReportPage]) -> Option<ReportProblemItem> {
    if kept.kind != KeptKind::Changed || system_of(&kept.feed) != ReportPageSystem::Edunex {
        return None;
    }
    let path = check_path(check)?;
    let page = pages.iter().find(|one| {
        one.system == ReportPageSystem::Edunex
            && check.starts_with(&format!("{}:", edunex_pathname(&one.path)))
    })?;
    let (at, shape) = item_shape(&page.body, &path)?;
    Some(ReportProblemItem { at, shape })
}

/// What it cost the Student. A page whose layout changed keeps the data from the last read that stored it.
fn impact_of(input: &ReportInput<'_>, kept: &Kept) -> ReportImpact {
    let stored: Vec<f64> = kept
        .affects
        .iter()
        .filter_map(|name| input.data.fetched_at(name))
        .collect();
    let blank = kept.rows.iter().filter(|r| r.blank == Some(true)).count();
    let last = (kept.kind == KeptKind::Changed && !stored.is_empty())
        .then(|| stored.iter().copied().fold(f64::NEG_INFINITY, f64::max));
    ReportImpact {
        datasets: kept.affects.clone(),
        rows_left_out: (kept.rows.len() - blank) as f64,
        details_blank: blank as f64,
        last_good_at: kept.last_good_at.or(last),
    }
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

/// `String(value)` for a JSON value.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => number_to_string(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// JS's default sort: by UTF-16 code units.
fn js_sort(items: &mut [String]) {
    items.sort_by(|a, b| edunex_core::json::js_cmp(a, b));
}

fn push_unique(set: &mut Vec<String>, value: String) {
    if !value.is_empty() && !set.contains(&value) {
        set.push(value);
    }
}

/// One report's scrubbing: every page, check and row in it gets the same fake for the same real value.
struct ReportScrubber {
    known: Replacements,
    shapes: RefCell<Shapes>,
    indexes: RefCell<HashMap<String, String>>,
    seed: String,
}

impl ReportScrubber {
    fn new(input: &ReportInput<'_>, kept: &[&Kept]) -> Self {
        let mut scrubber = Self {
            known: Replacements::default(),
            shapes: RefCell::default(),
            indexes: RefCell::default(),
            seed: number_to_string(input.seed),
        };
        scrubber.learn(input, kept);
        scrubber
    }

    fn roll(&self, key: &str) -> f64 {
        f64::from(stable_hash(&format!("{}:{key}", self.seed))) / 4_294_967_296.0
    }

    fn made_up_grade(&self, key: &str) -> String {
        GRADES[(self.roll(&format!("grade:{key}")) * GRADES.len() as f64).floor() as usize]
            .to_string()
    }

    /// Who the pages are about and whom they name, each with their made-up stand-in.
    fn learn(&mut self, input: &ReportInput<'_>, kept: &[&Kept]) {
        let pages: Vec<(&str, &crate::sources::source::KeptPage)> = kept
            .iter()
            .flat_map(|k| k.pages.iter().map(move |p| (k.feed.as_str(), p)))
            .collect();
        let six: Vec<&crate::sources::source::KeptPage> = pages
            .iter()
            .filter(|(feed, _)| system_of(feed) == ReportPageSystem::Six)
            .map(|(_, p)| *p)
            .collect();
        let answers: Vec<Value> = pages
            .iter()
            .filter(|(feed, _)| system_of(feed) == ReportPageSystem::Edunex)
            .filter_map(|(_, p)| parse_json(&p.body))
            .collect();
        // The log too: a NIM in a line of it is someone's like any other.
        let words: Vec<String> = kept
            .iter()
            .flat_map(|k| {
                std::iter::once(k.check.clone())
                    .chain(k.rows.iter().flat_map(|r| [r.row.clone(), r.why.clone()]))
            })
            .chain(input.log.iter().map(|e| e.message.clone()))
            .collect();
        let words = words.join("\n");
        let student = six_student(input);
        let account = input.data.value("edunex.account");
        let account_field = |field: &str| {
            account
                .as_ref()
                .and_then(|a| a.get(field))
                .and_then(Value::as_str)
                .map(str::to_string)
        };

        let mut names: Vec<String> = Vec::new();
        for name in [
            student.as_ref().map(|s| s.name.clone()),
            account_field("name"),
        ]
        .into_iter()
        .flatten()
        .chain(six.iter().filter_map(|p| student_name_on_six_page(&p.body)))
        {
            push_unique(&mut names, name);
        }
        // In a file's name too ("Laporan-Rahmat-Sakti-Hidayatullah.pdf"), and each part of it alone.
        for name in &names {
            for (form, fake) in name_forms(name, FAKE_NAME) {
                self.known.add(&form, &fake);
            }
        }

        // The Student's own number first (theirs is in each SIX address), then anyone else's.
        let mut nims: Vec<String> = Vec::new();
        for nim in [
            student.as_ref().map(|s| s.nim.clone()),
            account_field("nim"),
        ]
        .into_iter()
        .flatten()
        .chain(pages.iter().flat_map(|(_, p)| student_numbers(&p.url)))
        {
            push_unique(&mut nims, nim);
        }
        let mut more: Vec<String> = pages
            .iter()
            .flat_map(|(_, p)| student_numbers(&p.body))
            .chain(student_numbers(&words))
            .collect();
        js_sort(&mut more);
        for nim in more {
            push_unique(&mut nims, nim);
        }
        for (i, nim) in nims.iter().enumerate() {
            self.known.add(nim, &(FAKE_NIM + i as u64).to_string());
        }

        let mut six_ids: Vec<String> = Vec::new();
        for id in student
            .as_ref()
            .map(|s| s.student_id.clone())
            .into_iter()
            .chain(
                six.iter()
                    .flat_map(|p| six_student_ids(&format!("{}\n{}", p.url, p.body))),
            )
        {
            push_unique(&mut six_ids, id);
        }
        for (i, id) in six_ids.iter().enumerate() {
            self.known.add(id, &(FAKE_SIX_ID + i as u64).to_string());
        }

        // Edunex's ids for the Student, on the records that are theirs, and in their notifications' address.
        static NOTIFICATIONS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"/notifications/([0-9]+)").unwrap());
        let mut edunex_ids: Vec<String> = Vec::new();
        let addresses: Vec<String> = pages
            .iter()
            .map(|(_, p)| p.url.clone())
            .chain(std::iter::once(words.clone()))
            .chain(
                input
                    .statuses
                    .iter()
                    .map(|s| s.detail.clone().unwrap_or_default()),
            )
            .collect();
        for caps in NOTIFICATIONS.captures_iter(&addresses.join("\n")) {
            push_unique(&mut edunex_ids, caps[1].to_string());
        }
        for answer in &answers {
            walk(answer, &mut |o| {
                if !is_person_object(o)
                    || !(nims.contains(&js_string(o.get("code")))
                        || names.contains(&js_string(o.get("name"))))
                {
                    return;
                }
                let mut ids: Vec<&Value> = ["id", "user_id", "student_id"]
                    .iter()
                    .filter_map(|k| o.get(*k))
                    .collect();
                if let Some(Value::Array(list)) = o.get("student_ids") {
                    ids.extend(list.iter());
                }
                for id in ids {
                    if let Some(n) = id.as_f64().filter(|_| id.is_number()) {
                        push_unique(&mut edunex_ids, number_to_string(n));
                    }
                }
            });
        }
        js_sort(&mut edunex_ids);
        for (i, id) in edunex_ids.iter().enumerate() {
            self.known.add(id, &(FAKE_EDUNEX_ID + i as u64).to_string());
        }

        let mut people: Vec<String> = Vec::new();
        let advisor = input
            .data
            .value("six.krs")
            .and_then(|k| k.get("advisor").and_then(Value::as_str).map(str::to_string));
        let lecturers: Vec<String> = input
            .data
            .value("edunex.outline")
            .and_then(|o| o.as_object().cloned())
            .map(|o| {
                o.values()
                    .filter_map(|outline| {
                        outline
                            .get("lecturer")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        for person in advisor
            .into_iter()
            .chain(lecturers)
            .chain(six.iter().flat_map(|p| people_on_six_page(&p.body, &p.url)))
            .chain(answers.iter().flat_map(people_in_edunex))
        {
            push_unique(&mut people, person);
        }
        people.retain(|p| !names.contains(p));
        js_sort(&mut people);
        let mut fakes = FakePeople::default();
        for person in people {
            let fake = fakes.next();
            self.known.add(&person, &fake);
            self.known.add(&person.to_uppercase(), &fake.to_uppercase());
        }
    }

    /// A check's or a row's words.
    fn text(&self, text: &str) -> String {
        scrub_patterns(
            &self.known.apply(&scrub_record_text(text, self)),
            &mut self.shapes.borrow_mut(),
        )
    }

    /// A line of the app's log: no home folder says whose it is, no id in an address says whose it was.
    fn log(&self, text: &str) -> String {
        static HOME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r#"(/Users/|/home/|[A-Za-z]:\\(?:Users|Documents and Settings)\\)[^/\\\s"'<>]+"#,
            )
            .unwrap()
        });
        let text = self.text(text);
        let text = HOME.replace_all(&text, "${1}~");
        zero_ids(&text)
    }

    /// A value as the pages' addresses carry it, as it is in them once scrubbed.
    fn value(&self, text: &str) -> String {
        scrub_patterns(&self.known.apply(text), &mut self.shapes.borrow_mut())
    }

    fn page(&self, feed: &str, page: &crate::sources::source::KeptPage) -> ReportPage {
        let path = self.value(&path_of(&page.url));
        let system = system_of(feed);
        let status = f64::from(page.status);
        if system == ReportPageSystem::Six {
            let body = scrub_patterns(
                &self.known.apply(&scrub_six_records(&page.body, self)),
                &mut self.shapes.borrow_mut(),
            );
            return ReportPage {
                system,
                path,
                status,
                body,
            };
        }
        let Some(answer) = parse_json(&page.body) else {
            // Something other than data (Edunex's own error page): its words, as for any text.
            return ReportPage {
                system,
                path,
                status,
                body: self.value(&page.body),
            };
        };
        // Read before it's scrubbed: Edunex writes every "/" as "\/" and letters past ASCII as "é",
        // where no rule finds a link or a name. Written back plainly, they do.
        let body = match parse_json(&self.value(&edunex_core::json::stringify(&answer))) {
            Some(mut scrubbed) => {
                scrub_edunex_fields(&mut scrubbed, Some(self));
                pretty(&scrubbed)
            }
            None => {
                // Scrubbing left it unreadable: its people's fields go first then.
                let mut answer = answer;
                scrub_edunex_fields(&mut answer, Some(self));
                self.value(&pretty(&answer))
            }
        };
        ReportPage {
            system,
            path,
            status,
            body,
        }
    }
}

impl RecordRules for ReportScrubber {
    fn grade(&self, code: &str, _real: &str) -> String {
        self.made_up_grade(code)
    }
    /// Between half and twice the real amounts.
    fn amount_factor(&self) -> f64 {
        0.5 + 1.5 * self.roll("amount")
    }
    fn index(&self, real: &str) -> Option<String> {
        if let Some(fake) = self.indexes.borrow().get(real) {
            return Some(fake.clone());
        }
        let fake = fake_index(real, self.roll(&format!("index:{real}")));
        self.indexes
            .borrow_mut()
            .insert(real.to_string(), fake.clone());
        Some(fake)
    }
    fn makes_up_indexes(&self) -> bool {
        true
    }
}

impl MadeUp for ReportScrubber {
    fn grade(&self, key: &str) -> String {
        self.made_up_grade(key)
    }
    fn number(&self, real: f64, key: &str) -> f64 {
        let fake = 40.0 + 60.0 * self.roll(&format!("score:{key}:{}", number_to_string(real)));
        if real.fract() == 0.0 {
            (fake + 0.5).floor()
        } else {
            ((fake * 100.0) + 0.5).floor() / 100.0
        }
    }
}

/// `(?<=\/)\d{4,}(?=[/?#&\s"')]|$)` → zeros: the run after a "/" must be whole and end there.
fn zero_ids(text: &str) -> String {
    static RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/([0-9]{4,})").unwrap());
    RUN.replace_all(text, |c: &Captures| {
        let m = c.get(1).unwrap();
        let after = text[m.end()..].chars().next();
        let ends = after.is_none_or(|n| {
            matches!(n, '/' | '?' | '#' | '&' | '"' | '\'' | ')')
                || crate::alerts::shared::js::is_space(n)
        });
        if ends {
            format!("/{}", "0".repeat(m.as_str().len()))
        } else {
            c[0].to_string()
        }
    })
    .into_owned()
}

/// `JSON.stringify(value, null, 2)`: keys in JS's order, numbers as JS writes them.
pub fn pretty(value: &Value) -> String {
    let mut out = String::new();
    write_pretty(&mut out, value, 0);
    out
}

fn array_index(key: &str) -> Option<u32> {
    let n: u32 = key.parse().ok()?;
    (n.to_string() == key && n != u32::MAX).then_some(n)
}

fn write_pretty(out: &mut String, value: &Value, depth: usize) {
    let pad = |depth: usize| "  ".repeat(depth);
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&edunex_core::json::stringify(&Value::Number(n.clone()))),
        Value::String(s) => edunex_core::json::write_string(out, s),
        Value::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                write_pretty(out, item, depth + 1);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push(']');
        }
        Value::Object(map) => {
            if map.is_empty() {
                out.push_str("{}");
                return;
            }
            let mut keys: Vec<&String> = map.keys().collect();
            let mut indices: Vec<(u32, &String)> = keys
                .iter()
                .filter_map(|k| array_index(k).map(|n| (n, *k)))
                .collect();
            indices.sort();
            keys.retain(|k| array_index(k).is_none());
            let ordered: Vec<&String> = indices.into_iter().map(|(_, k)| k).chain(keys).collect();
            out.push_str("{\n");
            for (i, key) in ordered.iter().enumerate() {
                out.push_str(&pad(depth + 1));
                edunex_core::json::write_string(out, key);
                out.push_str(": ");
                write_pretty(out, &map[*key], depth + 1);
                if i + 1 < ordered.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad(depth));
            out.push('}');
        }
    }
}
