//! The rows a read left out, as the page wrote them (`report/cells.ts`, ADR 0014): each found in its
//! scrubbed page by its text, with its table's header row, so a report shows the exact markup that didn't
//! fit without the rest of the page. And the row's shape from what SIX really wrote: every word an "a",
//! every number a "9".
//!
//! TS reads the markup with htmlparser2's start and end indices. The engine's HTML tree (the same tree,
//! proven by `six_parity.rs`) keeps no positions, so [`tr_spans`] scans the page for each `<tr>`'s span by
//! htmlparser2's own rules (an implied close ends where the tag that implied it names itself), and the Nth
//! span is the tree's Nth `tr`.

use super::reread::same_text;
use crate::alerts::shared::js::{collapse_spaces, js_len, js_slice_to, trim};
use crate::html::{self, Node};
use edunex_core::models::{ReportCell, ReportPage, ReportPageSystem, SkippedRow};
use regex::Regex;
use std::sync::LazyLock;

const MAX_HTML: usize = 2_000;
/// As a reader keeps a row (`sources/skipped.ts`).
const ROW_LENGTH: usize = 120;

/// "4 · PL-3002 · Ekonomi · 85.71%" → "9 · a-9 · a · 9.9%"
pub fn shape_of(text: &str) -> String {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{M}]+").unwrap());
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Nd}+").unwrap());
    NUMBER
        .replace_all(&WORD.replace_all(text, "a"), "9")
        .into_owned()
}

/// `text` cut to `max` characters (UTF-16 units), "…" last.
fn clip(text: &str, max: usize) -> String {
    if js_len(text) > max {
        format!("{}…", js_slice_to(text, max - 1))
    } else {
        text.to_string()
    }
}

/// Each row left out (`real`, with `scrubbed` its words in the report), found in the scrubbed pages.
pub fn find_cells(rows: &[(SkippedRow, SkippedRow)], pages: &[ReportPage]) -> Vec<ReportCell> {
    if rows.is_empty() {
        return Vec::new();
    }
    let tables: Vec<Vec<FoundRow>> = pages
        .iter()
        .filter(|p| p.system == ReportPageSystem::Six)
        .map(|p| table_rows(&p.body))
        .collect();
    rows.iter()
        .map(|(real, scrubbed)| {
            let found = tables
                .iter()
                .find_map(|rows| rows.iter().find(|row| same_text(&row.text, &scrubbed.row)));
            ReportCell {
                row: scrubbed.row.clone(),
                html: clip(found.map_or("", |f| f.html.as_str()), MAX_HTML),
                header: clip(found.map_or("", |f| f.header.as_str()), MAX_HTML),
                shape: shape_of(&real.row),
            }
        })
        .collect()
}

struct FoundRow {
    text: String,
    html: String,
    header: String,
}

fn clean(text: &str) -> String {
    trim(&collapse_spaces(text)).to_string()
}

/// Every table row of a page, with its markup as written and its table's header row.
fn table_rows(body: &str) -> Vec<FoundRow> {
    let doc = html::parse(body);
    let spans = tr_spans(body);
    let rows: Vec<Node<'_>> = doc.root().find("tr").to_vec();
    let source = |index: usize| {
        spans.get(index).map_or(String::new(), |(s, e)| {
            body[*s..(*e + 1).min(body.len())].to_string()
        })
    };
    let index_of = |node: &Node<'_>| rows.iter().position(|r| r.id() == node.id());
    rows.iter()
        .enumerate()
        .map(|(i, tr)| {
            let cells = tr.children_matching("th,td");
            let header = tr.closest("table").and_then(|table| {
                table.find("tr").to_vec().into_iter().find(|row| {
                    row.closest("table").is_some_and(|t| t.id() == table.id())
                        && row.id() != tr.id()
                        && !row.children_matching("th,td").is_empty()
                        && row.children_matching("td").is_empty()
                })
            });
            let text = cells
                .iter()
                .map(|cell| clean(&cell.text()))
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            FoundRow {
                text: clip(&text, ROW_LENGTH),
                html: source(i),
                header: header
                    .and_then(|h| index_of(&h))
                    .map_or(String::new(), source),
            }
        })
        .collect()
}

/// What opening a tag closes first (htmlparser2's `openImpliesClose`).
fn implies_close(name: &str) -> &'static [&'static str] {
    const FORM: &[&str] = &[
        "input", "option", "optgroup", "select", "button", "datalist", "textarea",
    ];
    const P: &[&str] = &["p"];
    match name {
        "tr" => &["tr", "th", "td"],
        "th" => &["th"],
        "td" => &["thead", "th", "td"],
        "body" => &["head", "link", "script"],
        "li" => &["li"],
        "select" | "input" | "output" | "button" | "datalist" | "textarea" => FORM,
        "option" => &["option"],
        "optgroup" => &["optgroup", "option"],
        "dd" | "dt" => &["dd", "dt"],
        "rt" | "rp" => &["rt", "rp"],
        "tbody" | "tfoot" => &["thead", "tbody"],
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "address" | "article" | "aside"
        | "blockquote" | "details" | "div" | "dl" | "fieldset" | "figcaption" | "figure"
        | "footer" | "form" | "header" | "hr" | "main" | "nav" | "ol" | "pre" | "section"
        | "table" | "ul" => P,
        _ => &[],
    }
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "br"
            | "col"
            | "command"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "isindex"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Each `<tr>`'s span in `body` (byte offsets, the end inclusive), in document order, as htmlparser2 marks
/// them: an explicit `</tr>` ends at the character after its name; an implied close ends where the tag
/// that implied it (or the close tag that popped it) names itself.
pub fn tr_spans(body: &str) -> Vec<(usize, usize)> {
    let b = body.as_bytes();
    let mut stack: Vec<(String, Option<usize>)> = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let close = |entry: (String, Option<usize>), end: usize, spans: &mut Vec<(usize, usize)>| {
        if let (name, Some(slot)) = entry
            && name == "tr"
        {
            spans[slot].1 = end;
        }
    };
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let start = i;
        if body[i..].starts_with("<!--") {
            i = body[i + 4..].find("-->").map_or(b.len(), |e| i + 4 + e + 3);
            continue;
        }
        if matches!(b.get(i + 1), Some(b'!' | b'?')) {
            i = body[i..].find('>').map_or(b.len(), |e| i + e + 1);
            continue;
        }
        let closing = b.get(i + 1) == Some(&b'/');
        let name_start = i + 1 + usize::from(closing);
        if !b.get(name_start).is_some_and(u8::is_ascii_alphabetic) {
            i += 1;
            continue;
        }
        let mut name_end = name_start;
        while name_end < b.len()
            && !(b[name_end].is_ascii_whitespace() || b[name_end] == b'/' || b[name_end] == b'>')
        {
            name_end += 1;
        }
        let name = body[name_start..name_end].to_ascii_lowercase();
        // To the tag's end, quotes and all.
        let mut j = name_end;
        let mut quote: Option<u8> = None;
        while j < b.len() {
            match (quote, b[j]) {
                (Some(q), c) if c == q => quote = None,
                (None, b'"' | b'\'')
                    if j > name_end && matches!(b[j - 1], b'=' | b' ' | b'\t' | b'\n' | b'\r') =>
                {
                    quote = Some(b[j]);
                }
                (None, b'>') => break,
                _ => {}
            }
            j += 1;
        }
        let tag_end = j.min(b.len());
        if closing {
            if let Some(pos) = stack.iter().rposition(|(n, _)| *n == name) {
                while stack.len() > pos {
                    let entry = stack.pop().expect("popped within the stack");
                    close(entry, name_end, &mut spans);
                }
            }
            i = tag_end + 1;
            continue;
        }
        // htmlparser2 pops while the top is any of what the tag implies closed.
        while stack
            .last()
            .is_some_and(|(n, _)| implies_close(&name).contains(&n.as_str()))
        {
            let entry = stack.pop().expect("the top");
            close(entry, name_end, &mut spans);
        }
        if name == "tr" {
            spans.push((start, b.len().saturating_sub(1)));
        }
        if !is_void(&name) {
            let slot = (name == "tr").then(|| spans.len() - 1);
            stack.push((name.clone(), slot));
        }
        i = tag_end + 1;
        // Raw text: nothing inside is a tag.
        if matches!(name.as_str(), "script" | "style" | "textarea" | "title") {
            let end_tag = format!("</{name}");
            let lower = body[i.min(b.len())..].to_ascii_lowercase();
            i = lower.find(&end_tag).map_or(b.len(), |e| i + e);
        }
    }
    spans
}
