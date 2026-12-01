//! Takes everything personal out of what SIX and Edunex sent, on this computer, before anyone else sees it
//! (`src/engine/report/scrub.ts`). What a page is made of stays: its tags and classes, the labels SIX writes,
//! course codes and names, terms, dates, counts. Who it is about doesn't: names, student numbers, SIX's and
//! Edunex's ids, emails, phone numbers, meeting and file links, tokens, the chat with the academic advisor.
//! The Student's records keep their shape with made-up values (grades, amounts, IP and IPK, scores), so the
//! readers read the scrubbed page as they read the real one. Made-up values are stable.
//!
//! JavaScript's regular expressions here look behind and ahead, which Rust's `regex` doesn't: those are
//! matched by hand, each the way JavaScript's backtracking would end up matching it (said at each).

use crate::alerts::shared::js::{collapse_spaces, is_space, js_len, to_fixed, trim};
use regex::{Captures, Regex};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::LazyLock;

/// The made-up Student every committed test and picture uses (CONTRIBUTING.md).
pub const FAKE_NAME: &str = "Dimas Pratama";
pub const FAKE_EMAIL: &str = "dimas.pratama@mahasiswa.itb.ac.id";
pub const FAKE_PHONE: &str = "080000000000";
/// The made-up NIMs are 18223901 (the Student), 18223902, … (anyone else).
pub const FAKE_NIM: u64 = 18223901;
/// SIX's ids for students: 2021000001, 2021000002, …
pub const FAKE_SIX_ID: u64 = 2021000001;
/// Edunex's ids for the Student's records: 900001, 900002, …
pub const FAKE_EDUNEX_ID: u64 = 900001;

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a pattern of this file")
}

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| re($text));
    };
}

const FIRST: [&str; 26] = [
    "Andi", "Budi", "Citra", "Dewi", "Eko", "Fajar", "Gita", "Hadi", "Indra", "Joko", "Kartika",
    "Laras", "Maya", "Nanda", "Oki", "Putri", "Rizki", "Sari", "Tegar", "Utami", "Wahyu", "Yudi",
    "Bayu", "Nisa", "Reza", "Tari",
];
const LAST: [&str; 20] = [
    "Wijaya",
    "Santoso",
    "Kusuma",
    "Hidayat",
    "Saputra",
    "Lestari",
    "Nugroho",
    "Rahman",
    "Setiadi",
    "Halim",
    "Gunawan",
    "Firmansyah",
    "Permana",
    "Siregar",
    "Wibowo",
    "Yuliana",
    "Hartono",
    "Purnama",
    "Susanto",
    "Utomo",
];

/// Made-up people for everyone a page names besides the Student, each a different one.
#[derive(Debug, Default)]
pub struct FakePeople {
    used: Vec<String>,
    count: usize,
}

impl FakePeople {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> String {
        let i = self.count;
        self.count += 1;
        let mut fake = format!(
            "{} {}",
            FIRST[i % FIRST.len()],
            LAST[(i * 7 + i / FIRST.len()) % LAST.len()]
        );
        while self.used.contains(&fake) {
            fake.push_str(" Jr");
        }
        self.used.push(fake.clone());
        fake
    }
}

/// Text of an HTML fragment: tags out, the common entities read, whitespace collapsed (`stripTags`).
pub fn strip_tags(html: &str) -> String {
    pattern!(TAG, r"<[^>]+>");
    pattern!(CODE, r"&#([0-9]+);");
    let text = TAG.replace_all(html, " ").replace("&nbsp;", " ");
    let text = CODE.replace_all(&text, |c: &Captures| {
        let n: u64 = c[1].parse().unwrap_or(u64::MAX);
        match u32::try_from(n).ok().and_then(char::from_u32) {
            Some(ch) => ch.to_string(),
            // A surrogate stays one unit in JS; past the last code point JS throws: the entity stays.
            None if n <= 0x10ffff => "\u{fffd}".to_string(),
            None => c[0].to_string(),
        }
    });
    let text = text.replace("&amp;", "&");
    trim(&collapse_spaces(&text)).to_string()
}

/// A small, stable hash (FNV-1a over UTF-16 units): the same text always picks the same made-up value.
pub fn stable_hash(text: &str) -> u32 {
    let mut hash: u32 = 0x811c9dc5;
    for unit in text.encode_utf16() {
        hash ^= u32::from(unit);
        hash = hash.wrapping_mul(0x01000193);
    }
    hash
}

// ---------------------------------------------------------------- known values

fn is_digit(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_digit())
}
fn is_letter(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphabetic())
}
fn is_alphanumeric(c: Option<char>) -> bool {
    is_digit(c) || is_letter(c)
}

fn char_before(text: &str, at: usize) -> Option<char> {
    text[..at].chars().next_back()
}
fn char_at(text: &str, at: usize) -> Option<char> {
    text[at..].chars().next()
}
fn next_boundary(text: &str, at: usize) -> usize {
    at + char_at(text, at).map_or(1, char::len_utf8)
}

/// Whether the characters on either side of a place leave a word there whole.
pub type Apart = fn(Option<char>, Option<char>, bool, bool) -> bool;

/// `text` with every place `word` stands whole replaced by `fake`, left to right, never overlapping, by plain
/// search: nothing from a page ever becomes a pattern (`replaceWhole`).
pub fn replace_whole(
    text: &str,
    word: &str,
    fake: &str,
    apart: impl Fn(Option<char>, Option<char>) -> bool,
) -> String {
    if word.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut kept = 0;
    let mut from = 0;
    while let Some(rel) = text[from..].find(word) {
        let at = from + rel;
        if apart(char_before(text, at), char_at(text, at + word.len())) {
            out.push_str(&text[kept..at]);
            out.push_str(fake);
            kept = at + word.len();
            from = kept;
        } else {
            from = next_boundary(text, at);
        }
    }
    out.push_str(&text[kept..]);
    out
}

/// Real value → fake value, replaced wherever it appears whole. The first fake given for a value stays.
#[derive(Debug, Default, Clone)]
pub struct Replacements {
    order: Vec<String>,
    map: HashMap<String, String>,
}

impl Replacements {
    /// Values under three characters are too common to replace.
    pub fn add(&mut self, real: &str, fake: &str) {
        if js_len(real) < 3 || real == fake || self.map.contains_key(real) {
            return;
        }
        self.order.push(real.to_string());
        self.map.insert(real.to_string(), fake.to_string());
    }

    pub fn has(&self, real: &str) -> bool {
        self.map.contains_key(real)
    }

    pub fn get(&self, real: &str) -> Option<&str> {
        self.map.get(real).map(String::as_str)
    }

    /// The real values, longest first.
    pub fn reals(&self) -> Vec<&str> {
        let mut reals: Vec<&str> = self.order.iter().map(String::as_str).collect();
        reals.sort_by_key(|r| std::cmp::Reverse(js_len(r)));
        reals
    }

    /// Every real value in `text` replaced, the longest first. Numbers only need non-digit neighbours;
    /// words need non-alphanumeric ones, so "_" and "-" still separate them.
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for real in self.reals() {
            let fake = &self.map[real];
            if real.chars().all(|c| c.is_ascii_digit()) {
                out = replace_whole(&out, real, fake, |b, a| !is_digit(b) && !is_digit(a));
            } else {
                let first = is_alphanumeric(real.chars().next());
                let last = is_alphanumeric(real.chars().next_back());
                out = replace_whole(&out, real, fake, |b, a| {
                    !(first && is_alphanumeric(b)) && !(last && is_alphanumeric(a))
                });
            }
        }
        out
    }
}

/// Every match of `pattern` in `text` that `keep` accepts, the way JavaScript's lookarounds would find them:
/// a match `keep` refuses is tried again one character on (`keep` sees the text and the match).
fn matches_where<'t>(
    pattern: &Regex,
    text: &'t str,
    keep: impl Fn(&str, &Captures<'t>) -> bool,
) -> Vec<Captures<'t>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at <= text.len() {
        let Some(caps) = pattern.captures_at(text, at) else {
            break;
        };
        let whole = caps.get(0).expect("a match");
        if keep(text, &caps) {
            at = if whole.end() > whole.start() {
                whole.end()
            } else {
                next_boundary(text, whole.end())
            };
            out.push(caps);
        } else {
            at = next_boundary(text, whole.start());
        }
    }
    out
}

/// `text.replace(pattern, with)` for those matches.
fn replace_where<'t>(
    pattern: &Regex,
    text: &'t str,
    keep: impl Fn(&str, &Captures<'t>) -> bool,
    with: impl Fn(&Captures<'t>) -> String,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in matches_where(pattern, text, keep) {
        let whole = caps.get(0).expect("a match");
        out.push_str(&text[last..whole.start()]);
        out.push_str(&with(&caps));
        last = whole.end();
    }
    out.push_str(&text[last..]);
    out
}

/// Maximal runs of ASCII digits: (start, end).
fn digit_runs(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            runs.push((start, i));
        } else {
            i += 1;
        }
    }
    runs
}

fn push_unique(out: &mut Vec<String>, value: &str) {
    if !out.iter().any(|v| v == value) {
        out.push(value.to_string());
    }
}

/// Student numbers: a program's three digits, the entry year's last two, then three ("18223901"):
/// `(?<!\d)(1\d{2}(?:1[5-9]|2\d)\d{3})(?!\d)`, which only a whole run of eight digits can meet.
fn nim_shaped(run: &str) -> bool {
    let b = run.as_bytes();
    b.len() == 8
        && b[0] == b'1'
        && ((b[3] == b'1' && (b'5'..=b'9').contains(&b[4])) || b[3] == b'2')
}

/// The student numbers in `text` (`studentNumbers`).
pub fn student_numbers(text: &str) -> Vec<String> {
    pattern!(MAHASISWA, r"mahasiswa:([0-9]{6,12})");
    pattern!(CONTEXT, r"context=[a-z]+:([0-9]{6,12})");
    pattern!(
        ROLE,
        r"(?-u:\b)(?:Calon Mahasiswa|Mahasiswa|Alumni)\s*-\s*([0-9]{6,12})"
    );
    pattern!(NIM_ROW, r"<th>NIM</th>\s*<td>\s*([0-9]{6,12})\s*</td>");
    let mut out = Vec::new();
    for (start, end) in digit_runs(text) {
        if nim_shaped(&text[start..end]) {
            push_unique(&mut out, &text[start..end]);
        }
    }
    // `(\d{6,12})(?!\d)`: the whole run, six to twelve long.
    let no_digit_after = |t: &str, c: &Captures| !is_digit(char_at(t, c.get(0).unwrap().end()));
    for pattern in [&*MAHASISWA, &*CONTEXT, &*ROLE] {
        for caps in matches_where(pattern, text, no_digit_after) {
            push_unique(&mut out, &caps[1]);
        }
    }
    for caps in NIM_ROW.captures_iter(text) {
        push_unique(&mut out, &caps[1]);
    }
    out
}

/// SIX's ten-digit ids for a student, in its addresses (`sixStudentIds`).
pub fn six_student_ids(text: &str) -> Vec<String> {
    pattern!(ID, r"/([0-9]{10})");
    pattern!(QUERY, r"[?&]mahasiswa_id=([0-9]+)");
    let mut out = Vec::new();
    // `(?=[/?&"'#\s]|$)`
    let ends = |t: &str, c: &Captures| {
        char_at(t, c.get(0).unwrap().end())
            .is_none_or(|n| matches!(n, '/' | '?' | '&' | '"' | '\'' | '#') || is_space(n))
    };
    for caps in matches_where(&ID, text, ends) {
        push_unique(&mut out, &caps[1]);
    }
    for caps in QUERY.captures_iter(text) {
        push_unique(&mut out, &caps[1]);
    }
    out
}

// ---------------------------------------------------------------- people

/// "Prof. Dr. Ir. Nama Lengkap, M.T." → "Nama Lengkap"
pub fn core_name(full: &str) -> String {
    pattern!(
        TITLES,
        r"(?-u:\b)(Prof|Dr|Ir|Drs|Dra|Hj|H|Eng|Dr\.Eng)\.\s*"
    );
    let first = full.split(',').next().unwrap_or("");
    trim(&collapse_spaces(&TITLES.replace_all(first, ""))).to_string()
}

/// A name as people write one: capitalised words, four letters or more in all.
pub fn looks_like_name(core: &str) -> bool {
    pattern!(NAME, r"^[A-Z][A-Za-z'’.\-]+( [A-Za-z'’.\-]+)*$");
    js_len(core) >= 4 && NAME.is_match(core)
}

/// `fake` in the same case as `real`: all capitals, all small letters, or as it is.
fn same_case(real: &str, fake: &str) -> String {
    if real == real.to_uppercase() {
        fake.to_uppercase()
    } else if real == real.to_lowercase() {
        fake.to_lowercase()
    } else {
        fake.to_string()
    }
}

/// The ways the Student's name gets written, each with `fake` written the same way (`nameForms`).
pub fn name_forms(real: &str, fake: &str) -> Vec<(String, String)> {
    let parts: Vec<&str> = real.split(is_space).filter(|p| !p.is_empty()).collect();
    let fakes: Vec<&str> = fake.split(' ').collect();
    let mut forms = Vec::new();
    let mut add = |form: String, stand: &str| {
        let case = same_case(&form, stand);
        forms.push((form, case));
    };
    add(real.to_string(), fake);
    add(real.to_uppercase(), fake);
    if parts.len() > 1 {
        for joint in [" ", "-", "_", ".", ""] {
            let form = parts.join(joint);
            let stand = fakes.join(joint);
            for written in [form.clone(), form.to_uppercase(), form.to_lowercase()] {
                add(written, &stand);
            }
        }
    }
    for (i, part) in parts.iter().enumerate() {
        if i > 0 && js_len(part) < 4 {
            continue;
        }
        let stand = if i == 0 {
            fakes[0]
        } else {
            fakes[fakes.len() - 1]
        };
        let mut chars = part.chars();
        let capitalised = match chars.next() {
            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str().to_lowercase()),
            None => String::new(),
        };
        for written in [part.to_string(), capitalised, part.to_uppercase()] {
            add(written, stand);
        }
    }
    forms
}

/// Someone written with an academic title before or a degree after (`TITLED`): the second form's
/// `(?=,[ \t]*(?:S|M|B|D|Ph)\.)` can only hold where its greedy run of words ends, so it's checked there.
fn titled(text: &str) -> Vec<String> {
    pattern!(
        TITLED,
        concat!(
            r"(?:(?-u:\b)(?:Prof|Dr|Ir|Drs|Dra|Hj|Eng)\.\s*)+[A-Z][A-Za-z'’\-]+(?:[ \t]+[A-Z][A-Za-z'’.\-]*)*",
            r"|(?-u:\b)[A-Z][a-z'’\-]+(?:[ \t]+[A-Z][a-z'’.\-]+)*"
        )
    );
    pattern!(DEGREE, r"^,[ \t]*(?:S|M|B|D|Ph)\.");
    pattern!(FIRST_FORM, r"^(?:(?-u:\b)(?:Prof|Dr|Ir|Drs|Dra|Hj|Eng)\.)");
    matches_where(&TITLED, text, |t, c| {
        let whole = c.get(0).unwrap();
        // The first form matched: no lookahead.
        FIRST_FORM.is_match(whole.as_str()) || DEGREE.is_match(&t[whole.end()..])
    })
    .into_iter()
    .map(|c| c[0].to_string())
    .collect()
}

/// Edunex objects that are a person: they carry a person's own fields.
pub fn is_person_object(o: &Map<String, Value>) -> bool {
    [
        "user_id",
        "nidn",
        "front_degree",
        "back_degree",
        "last_online",
        "place_of_birth",
    ]
    .iter()
    .any(|k| o.contains_key(*k))
}

/// Calls `visit` on every object inside `value`, the outer ones first.
pub fn walk(value: &Value, visit: &mut impl FnMut(&Map<String, Value>)) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| walk(item, visit)),
        Value::Object(o) => {
            visit(o);
            o.values().for_each(|item| walk(item, visit));
        }
        _ => {}
    }
}

fn walk_mut(value: &mut Value, visit: &mut impl FnMut(&mut Map<String, Value>)) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| walk_mut(item, visit)),
        Value::Object(o) => {
            visit(o);
            o.values_mut().for_each(|item| walk_mut(item, visit));
        }
        _ => {}
    }
}

const PERSON_FIELDS: [&str; 5] = [
    "lecturer",
    "created_by",
    "updated_by",
    "sent_by",
    "verified_by",
];

/// People an Edunex response names, as core names (`peopleInEdunex`).
pub fn people_in_edunex(value: &Value) -> Vec<String> {
    pattern!(ADDED, r"^(.*?) has been added new");
    let mut out = Vec::new();
    walk(value, &mut |o| {
        for (key, field) in o {
            if PERSON_FIELDS.contains(&key.as_str())
                && let Some(field) = field.as_str()
            {
                out.push(field.to_string());
            }
        }
        if (is_person_object(o) || o.contains_key("username"))
            && let Some(name) = o.get("name").and_then(Value::as_str)
        {
            out.push(name.to_string());
        }
        if let Some(message) = o.get("message").and_then(Value::as_str)
            && let Some(who) = ADDED.captures(message)
            && !who[1].is_empty()
        {
            out.push(who[1].to_string());
        }
        for field in o.values() {
            if let Some(field) = field.as_str() {
                out.extend(titled(field));
            }
        }
    });
    out.iter()
        .map(|n| core_name(n))
        .filter(|n| looks_like_name(n))
        .collect()
}

/// People a SIX page names, as core names (`peopleOnSixPage`).
pub fn people_on_six_page(html: &str, path: &str) -> Vec<String> {
    pattern!(ADVISOR, r"<th>Dosen Wali</th>\s*<td>([\s\S]*?)</td>");
    pattern!(DIV, r"<div>([^<]{4,90})</div>");
    pattern!(COMMA, r",\s*[A-Z]");
    pattern!(TAG, r"<[^>]*>");
    let mut out = Vec::new();
    for caps in ADVISOR.captures_iter(html) {
        out.push(strip_tags(&caps[1]));
    }
    if path.contains("kuesioner") {
        for caps in DIV.captures_iter(html) {
            if COMMA.is_match(&caps[1]) {
                out.push(trim(&caps[1]).to_string());
            }
        }
    }
    for text in TAG.split(html) {
        out.extend(titled(text));
    }
    out.iter()
        .map(|n| core_name(n))
        .filter(|n| looks_like_name(n))
        .collect()
}

/// Who a SIX page is about: the name in its student details or its top bar (`studentNameOnSixPage`).
pub fn student_name_on_six_page(html: &str) -> Option<String> {
    pattern!(ROW, r"<th>Nama</th>\s*<td>([\s\S]*?)</td>");
    pattern!(
        BAR,
        r"<a(?-u:\b)[^>]*(?-u:\b)dropdown-toggle(?-u:\b)[^>]*>\s*<(?:i|span)(?-u:\b)[^>]*(?-u:\b)fa-user-circle-o(?-u:\b)[^>]*>\s*</(?:i|span)>\s*([^<]{3,80}?)\s*<"
    );
    let found = ROW
        .captures(html)
        .map(|c| c[1].to_string())
        .or_else(|| BAR.captures(html).map(|c| c[1].to_string()))
        .unwrap_or_default();
    let name = strip_tags(&found);
    (js_len(&name) >= 3).then_some(name)
}

// ---------------------------------------------------------------- links, tokens, contacts

/// Made-up stand-ins for values found by their shape, the same one each time a value comes back.
#[derive(Debug, Default, Clone)]
pub struct Shapes {
    pub file_links: HashMap<String, usize>,
    pub long_numbers: HashMap<String, String>,
}

/// Already made up (zeros, the fake phone, SIX's fake ids), or a moment in milliseconds.
fn not_personal_number(digits: &str) -> bool {
    pattern!(
        NOT_PERSONAL,
        r"^(?:0+[0-9]{0,3}|080000000000|20210000[0-9][0-9]|1[5-9][0-9]{11}|20[0-9]{11})$"
    );
    NOT_PERSONAL.is_match(digits)
}

/// Meeting links and their ids and passcodes, signed file links, course join tokens, session tokens, form
/// tokens, phone numbers, emails, and any other number of nine digits or more, by their shape (`scrubPatterns`).
pub fn scrub_patterns(text: &str, shapes: &mut Shapes) -> String {
    pattern!(
        TEAMS,
        r#"https://teams\.(?:microsoft|live)\.com/[^"'\s<>\\)]+"#
    );
    pattern!(ZOOM, r#"https://[A-Za-z0-9_.\-]*zoom\.us/[^"'\s<>\\)]+"#);
    pattern!(
        BLOB,
        r#"https://[a-z0-9]+\.blob\.core\.windows\.net/[^"'\s<>\\)]+"#
    );
    pattern!(COURSE_TOKEN, r"(?i)(Course Tokens?\s*:\s*)[A-Z0-9]{4,}");
    pattern!(
        MEETING_ID,
        r"(?i)((?:Meeting|Rapat) ID\s*:?\s*)[0-9 ]{6,}[0-9]"
    );
    pattern!(
        PASSCODE,
        r#"(?i)((?:Passcode|Kode sandi|Password)\s*:?\s*)[^\s<"\\]+"#
    );
    pattern!(
        JWT,
        r"eyJ[A-Za-z0-9_\-]{8,}\.eyJ[A-Za-z0-9_\-]{8,}(?:\.[A-Za-z0-9_\-]*)?"
    );
    pattern!(
        SIGNED,
        r#"(?i)([?&](?:sig|signature|token|access_token)=)[^&"'\s<>\\]+"#
    );
    pattern!(CALENDAR, r#"(?i)/pub\\*/calm\\*/[^"'\s<]+"#);
    pattern!(HEX, r"(?i)[0-9a-f]{32,}");
    pattern!(
        CSRF,
        r#"(?i)(<meta(?-u:\b)[^>]*(?-u:\b)name=["']csrf-token["'][^>]*(?-u:\b)content=["'])[^"']*"#
    );
    pattern!(INPUT, r"(?i)<input(?-u:\b)[^>]*>");
    pattern!(HIDDEN, r#"(?i)(?-u:\b)type=["']?hidden(?-u:\b)"#);
    pattern!(VALUE, r#"(?i)((?-u:\b)value=["'])[^"']*"#);
    pattern!(PHONE, r"(?:\+62|62|0)8[0-9]{7,11}");
    pattern!(
        EMAIL,
        r"[A-Za-z0-9_.+\-]+@([A-Za-z0-9_\-]+(?:\.[A-Za-z0-9_\-]+)+)"
    );

    let text = TEAMS.replace_all(
        text,
        "https://teams.microsoft.com/meet/000000000000?p=fixture",
    );
    let text = ZOOM.replace_all(&text, "https://zoom.us/j/0000000000");
    let text = BLOB.replace_all(&text, |c: &Captures| {
        let next = shapes.file_links.len() + 1;
        let n = *shapes.file_links.entry(c[0].to_string()).or_insert(next);
        format!("https://edunexfixture.blob.core.windows.net/edunex/fixture-{n}")
    });
    let text = COURSE_TOKEN.replace_all(&text, "${1}FIXTUR");
    let text = MEETING_ID.replace_all(&text, "${1}000 000 000");
    let text = PASSCODE.replace_all(&text, "${1}fixture");
    let text = JWT.replace_all(&text, "fixture-token");
    let text = SIGNED.replace_all(&text, "${1}fixture");
    let text = CALENDAR.replace_all(&text, |c: &Captures| {
        HEX.replace_all(&c[0], "fixture").into_owned()
    });
    let text = CSRF.replace_all(&text, "${1}fixture");
    let text = INPUT.replace_all(&text, |c: &Captures| {
        let tag = &c[0];
        if HIDDEN.is_match(tag) {
            VALUE.replacen(tag, 1, "${1}fixture").into_owned()
        } else {
            tag.to_string()
        }
    });
    // `(?<!\d)(?:\+62|62|0)8\d{7,11}(?!\d)`: no digit on either side of the whole number.
    let text = replace_where(
        &PHONE,
        &text,
        |t, c| {
            let m = c.get(0).unwrap();
            !is_digit(char_before(t, m.start())) && !is_digit(char_at(t, m.end()))
        },
        |_| FAKE_PHONE.to_string(),
    );
    // `[\w.+-]+@(?!example\.com)…`
    let text = replace_where(
        &EMAIL,
        &text,
        |_, c| !c[1].starts_with("example.com"),
        |c| {
            if &c[0] == FAKE_EMAIL {
                c[0].to_string()
            } else {
                "someone@example.com".to_string()
            }
        },
    );
    // `(?<![A-Za-z0-9.,])\d{9,}(?![A-Za-z0-9])`: only a whole run of digits can meet it.
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (start, end) in digit_runs(&text) {
        let before = char_before(&text, start);
        let after = char_at(&text, end);
        if end - start < 9
            || before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '.' || c == ',')
            || after.is_some_and(|c| c.is_ascii_alphanumeric())
        {
            continue;
        }
        let digits = &text[start..end];
        out.push_str(&text[last..start]);
        if not_personal_number(digits) {
            out.push_str(digits);
        } else {
            let next = shapes.long_numbers.len() + 1;
            let fake = shapes
                .long_numbers
                .entry(digits.to_string())
                .or_insert_with(|| format!("{}{next:03}", "0".repeat(digits.len() - 3)))
                .clone();
            out.push_str(&fake);
        }
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

// ---------------------------------------------------------------- Edunex

/// Made-up values for a Student's records, where only their shape is needed (a report).
pub trait MadeUp {
    /// A letter grade for a course.
    fn grade(&self, key: &str) -> String;
    /// A score or grade point, of the same kind (whole or not) as `real`.
    fn number(&self, real: f64, key: &str) -> f64;
}

fn is_letter_grade(text: &str) -> bool {
    matches!(text, "A" | "AB" | "B" | "BC" | "C" | "D" | "E")
}

/// JavaScript's truthiness.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// A picture's address can carry its person's name: one made up on the same site.
fn fake_picture(url: &str) -> String {
    pattern!(ORIGIN, r"^https?://[^/]+");
    match ORIGIN.find(url) {
        Some(origin) => format!("{}/fixture.jpg", origin.as_str()),
        None => "fixture.jpg".to_string(),
    }
}

fn id_text(o: &Map<String, Value>) -> String {
    match o.get("id") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => {
            edunex_core::json::number_to_string(n.as_f64().unwrap_or(f64::NAN))
        }
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => "[object Object]".to_string(),
    }
}

/// People's own fields in an Edunex response, the Student's answers and lecturers' comments, lecturers'
/// staff numbers; with `made_up` (a report), the Student's scores and grades too (`scrubEdunexFields`).
pub fn scrub_edunex_fields(value: &mut Value, made_up: Option<&dyn MadeUp>) {
    pattern!(STAFF, r"^[0-9]{15,}$");
    walk_mut(value, &mut |o| {
        if is_person_object(o) {
            for k in [
                "address",
                "place_of_birth",
                "phone_number",
                "religion",
                "ms_account",
                "zoom_email",
                "notification_email",
            ] {
                if o.get(k).is_some_and(truthy) {
                    o.insert(k.into(), Value::String("-".into()));
                }
            }
            if o.get("date_of_birth").is_some_and(truthy) {
                o.insert(
                    "date_of_birth".into(),
                    Value::String("2000-01-01T00:00:00.000Z".into()),
                );
            }
            if o.get("nidn").is_some_and(truthy) {
                o.insert("nidn".into(), Value::String("0000000000".into()));
            }
            if o.get("thumbnail")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                o.insert("thumbnail".into(), Value::Null);
            }
        }
        for k in ["thumbnail", "avatar", "photo"] {
            if let Some(url) = o.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                let fake = fake_picture(url);
                o.insert(k.into(), Value::String(fake));
            }
        }
        // The Student's own work and lecturers' feedback on it.
        if o.contains_key("is_sent") && o.contains_key("task_id") {
            if o.get("answer")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                o.insert("answer".into(), Value::String("<p>Jawaban.</p>".into()));
            }
            if o.get("comment")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                o.insert("comment".into(), Value::String("Komentar.".into()));
            }
        }
        // What the Student and their lecturers wrote to each other under an answer.
        if o.contains_key("commentable_type")
            && o.get("comment")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
        {
            o.insert("comment".into(), Value::String("<p>Komentar.</p>".into()));
        }
        // Lecturer staff numbers sit in "email" on lecturer objects.
        if o.get("email")
            .and_then(Value::as_str)
            .is_some_and(|s| STAFF.is_match(s))
        {
            o.insert("email".into(), Value::String("000000000000000000".into()));
        }
        let Some(made_up) = made_up else { return };
        let mut keys = vec!["score", "point", "nilai"];
        if o.contains_key("index") {
            keys.push("total");
        }
        let id = id_text(o);
        for k in keys {
            if let Some(n) = o.get(k).and_then(Value::as_f64).filter(|n| *n != 0.0) {
                let fake = made_up.number(n, &format!("{k}:{id}"));
                o.insert(k.into(), number_value(fake));
            }
        }
        for k in ["index", "letter", "grade"] {
            if o.get(k)
                .and_then(Value::as_str)
                .is_some_and(is_letter_grade)
            {
                let fake = made_up.grade(&format!("{k}:{id}"));
                o.insert(k.into(), Value::String(fake));
            }
        }
    });
}

/// A number as JSON keeps it: whole numbers as integers, as JS writes them.
pub fn number_value(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}

// ---------------------------------------------------------------- SIX records

/// How a report makes up the Student's records on SIX's pages.
pub trait RecordRules {
    /// The made-up grade for a course (`real`: its letter grade), the same on every page.
    fn grade(&self, code: &str, real: &str) -> String;
    /// What every amount is multiplied by, rounded to the thousand.
    fn amount_factor(&self) -> f64;
    /// A made-up IP or IPK in place of each real one; None leaves them.
    fn index(&self, real: &str) -> Option<String>;
    /// Whether IP and IPK are made up at all (a report: yes; the fixtures script recomputes them).
    fn makes_up_indexes(&self) -> bool;
}

/// The text between tags (style sheets and comments left alone), each run through `change` (`mapText`).
pub fn map_text(html: &str, change: impl Fn(&str) -> String) -> String {
    pattern!(
        PARTS,
        r"(?i)<style(?-u:\b)[^>]*>[\s\S]*?</style>|<!--[\s\S]*?-->|<[^>]*>"
    );
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    for m in PARTS.find_iter(html) {
        if m.start() > last {
            out.push_str(&change(&html[last..m.start()]));
        }
        out.push_str(m.as_str());
        last = m.end();
    }
    if last < html.len() {
        out.push_str(&change(&html[last..]));
    }
    out
}

/// Where `grade` first stands as a word in a cell's text (`gradeAt`).
fn grade_at(inner: &str, grade: &str) -> Option<usize> {
    let mut start = 0;
    loop {
        let stop = inner[start..].find('<').map_or(inner.len(), |e| start + e);
        let mut from = start;
        while let Some(rel) = inner[from..].find(grade) {
            let at = from + rel;
            if at + grade.len() > stop {
                break;
            }
            if !is_letter(char_before(inner, at)) && !is_letter(char_at(inner, at + grade.len())) {
                return Some(at);
            }
            from = next_boundary(inner, at);
        }
        let next = inner[start..].find('>')?;
        start = start + next + 1;
    }
}

/// `(<td\b[^>]*>\s*([A-Z]{2}\d[\dXYZ]{3})(?![\dA-Za-z])`: the code SIX's readers read in a row.
fn row_code(row: &str) -> Option<String> {
    pattern!(CODE, r"<td(?-u:\b)[^>]*>\s*([A-Z]{2}[0-9][0-9XYZ]{3})");
    matches_where(&CODE, row, |t, c| {
        !is_alphanumeric(char_at(t, c.get(0).unwrap().end()))
    })
    .first()
    .map(|c| c[1].to_string())
}

/// In a row with a course code, any cell that holds just a letter grade gets that course's made-up one.
fn grades_in_rows(html: &str, rules: &dyn RecordRules) -> String {
    pattern!(ROW, r"(?i)<tr(?-u:\b)[^>]*>[\s\S]*?</tr>");
    pattern!(CELL, r"(?i)(<td(?-u:\b)[^>]*>)([\s\S]*?)(</td>)");
    pattern!(NESTED, r"(?i)<t[dr](?-u:\b)");
    ROW.replace_all(html, |row: &Captures| {
        let row = &row[0];
        let Some(code) = row_code(row) else {
            return row.to_string();
        };
        CELL.replace_all(row, |cell: &Captures| {
            let (open, inner, close) = (&cell[1], &cell[2], &cell[3]);
            let text = strip_tags(inner);
            if NESTED.is_match(inner) || !is_letter_grade(&text) {
                return cell[0].to_string();
            }
            match grade_at(inner, &text) {
                None => cell[0].to_string(),
                Some(at) => format!(
                    "{open}{}{}{}{close}",
                    &inner[..at],
                    rules.grade(&code, &text),
                    &inner[at + text.len()..]
                ),
            }
        })
        .into_owned()
    })
    .into_owned()
}

/// `\d{1,3}(?:([.,])\d{3})+` at `at`, then `(?!\d|[.,]\d)`, backtracking as JS would: (end, the last
/// separator).
fn amount_at(text: &[u8], at: usize) -> Option<(usize, u8)> {
    let digit = |i: usize| text.get(i).is_some_and(u8::is_ascii_digit);
    let lead = (0..3).take_while(|i| digit(at + i)).count();
    for first in (1..=lead).rev() {
        // The groups that follow, as many as there are.
        let mut ends: Vec<(usize, u8)> = Vec::new();
        let mut i = at + first;
        while matches!(text.get(i), Some(b'.' | b',')) && (1..=3).all(|k| digit(i + k)) {
            ends.push((i + 4, text[i]));
            i += 4;
        }
        for &(end, separator) in ends.iter().rev() {
            let next_digit = digit(end);
            let separator_digit = matches!(text.get(end), Some(b'.' | b',')) && digit(end + 1);
            if !next_digit && !separator_digit {
                return Some((end, separator));
            }
        }
    }
    None
}

/// SIX's amounts, scaled together so a bill and its payment still agree (`amounts`):
/// `(Rp\.?\s?)?(?<![\d.,])(\d{1,3}(?:([.,])\d{3})+)(?!\d|[.,]\d)`.
fn amounts(text: &str, factor: f64) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut p = 0;
    while p < bytes.len() {
        if !text.is_char_boundary(p) {
            p += 1;
            continue;
        }
        let mut found: Option<(usize, usize, usize, u8)> = None;
        // With "Rp" first (its "." and space each tried with, then without), then without it.
        let mut starts: Vec<usize> = Vec::new();
        if text[p..].starts_with("Rp") {
            let after = p + 2;
            let dot = text[after..].starts_with('.');
            for with_dot in [true, false] {
                if with_dot && !dot {
                    continue;
                }
                let q = after + usize::from(with_dot);
                let space = char_at(text, q).filter(|c| is_space(*c));
                if let Some(space) = space {
                    starts.push(q + space.len_utf8());
                }
                starts.push(q);
            }
        }
        let rp_starts = starts.len();
        starts.push(p);
        for (k, q) in starts.into_iter().enumerate() {
            let before = char_before(text, q);
            if before.is_some_and(|c| c.is_ascii_digit() || c == '.' || c == ',') {
                continue;
            }
            if let Some((end, separator)) = amount_at(bytes, q) {
                found = Some((if k < rp_starts { p } else { q }, q, end, separator));
                break;
            }
        }
        let Some((start, number, end, separator)) = found else {
            p += 1;
            continue;
        };
        let n = &text[number..end];
        let rp = &text[start..number];
        out.push_str(&text[last..start]);
        let groups = n.split(separator as char).count();
        if rp.is_empty() && groups < 3 {
            out.push_str(&text[start..end]);
        } else {
            let digits: String = n.chars().filter(char::is_ascii_digit).collect();
            let value =
                ((digits.parse::<f64>().unwrap_or(0.0) * factor / 1000.0) + 0.5).floor() * 1000.0;
            let plain = edunex_core::json::number_to_string(value);
            out.push_str(rp);
            out.push_str(&group_thousands(&plain, separator as char));
        }
        last = end;
        p = end;
    }
    out.push_str(&text[last..]);
    out
}

/// `String(value).replace(/\B(?=(\d{3})+(?!\d))/g, separator)`.
fn group_thousands(plain: &str, separator: char) -> String {
    let digits = plain.len();
    if !plain.bytes().all(|b| b.is_ascii_digit()) {
        return plain.to_string();
    }
    let mut out = String::new();
    for (i, c) in plain.chars().enumerate() {
        if i > 0 && (digits - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

/// IP and IPK as SIX writes them ("3.26", "3,5"), with no other number around them:
/// `(?<![\d.,])[0-4][.,]\d{1,3}(?!\d|[.,]\d)`.
fn indexes(text: &str, rules: &dyn RecordRules) -> String {
    let b = text.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut p = 0;
    while p + 2 < b.len() + 1 {
        let starts = (b'0'..=b'4').contains(&b[p])
            && matches!(b.get(p + 1), Some(b'.' | b','))
            && !(p > 0 && (b[p - 1].is_ascii_digit() || b[p - 1] == b'.' || b[p - 1] == b','));
        if starts {
            let run = (0..).take_while(|k| digit(p + 2 + k)).count();
            let end = p + 2 + run;
            let ok = (1..=3).contains(&run)
                && !digit(end)
                && !(matches!(b.get(end), Some(b'.' | b',')) && digit(end + 1));
            if ok && let Some(fake) = rules.index(&text[p..end]) {
                out.push_str(&text[last..p]);
                out.push_str(&fake);
                last = end;
                p = end;
                continue;
            }
        }
        p += 1;
        if p >= b.len() {
            break;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// The messages between the Student and their academic advisor: each "Pesan.", who and when kept.
fn advisor_chat(html: &str) -> String {
    pattern!(
        START,
        r#"Percakapan dengan Dosen Wali|id=["']pesanwali["']"#
    );
    pattern!(TEXT, r">([^<]+)<");
    pattern!(
        CHAT_TIME,
        r"^\s*(?:&mdash;|—)?(?:&nbsp;|\s)*[0-9]{1,2}(?:&nbsp;|\s)+[A-Za-z]{3,}\.?(?:&nbsp;|\s)+[0-9]{4}(?:&nbsp;|\s)+[0-9]{1,2}[.:][0-9]{2}(?:[.:][0-9]{2})?\s*$"
    );
    pattern!(
        CHAT_WHO,
        r"(?i)^\s*(?:Mahasiswa|Dosen Wali|Student|Academic advisor)\s*$"
    );
    let Some(start) = START.find(html).map(|m| m.start()) else {
        return html.to_string();
    };
    let Some(end) = ["</ul>", "</form>"]
        .iter()
        .filter_map(|tag| html[start..].find(tag).map(|e| start + e))
        .min()
    else {
        return html.to_string();
    };
    let chat = TEXT.replace_all(&html[start..end], |c: &Captures| {
        let text = &c[1];
        if trim(text).is_empty() || CHAT_WHO.is_match(text) || CHAT_TIME.is_match(text) {
            c[0].to_string()
        } else {
            "> Pesan. <".to_string()
        }
    });
    format!("{}{chat}{}", &html[..start], &html[end..])
}

/// The Student's records on a SIX page: their sex and age, grades, amounts, the advisor's chat, IP and IPK.
pub fn scrub_six_records(html: &str, rules: &dyn RecordRules) -> String {
    pattern!(
        AGE,
        r"(?i)(?-u:\b)(?:Laki-laki|Perempuan|Male|Female),\s*[0-9]{1,3}\s*(?:tahun|years? old)"
    );
    pattern!(FEMALE, r"(?-u:\b)fa-female(?-u:\b)");
    let out = AGE.replace_all(html, "Laki-laki, 20 tahun");
    let out = FEMALE.replace_all(&out, "fa-male");
    let out = grades_in_rows(&out, rules);
    let out = amounts(&out, rules.amount_factor());
    let out = advisor_chat(&out);
    if rules.makes_up_indexes() {
        map_text(&out, |text| indexes(text, rules))
    } else {
        out
    }
}

/// A row or a check's words, as a reader writes them from a page: the same made-up grades, amounts and IPs
/// as the page they came from (`scrubRecordText`).
pub fn scrub_record_text(text: &str, rules: &dyn RecordRules) -> String {
    pattern!(CODE, r"^[A-Z]{2}[0-9][0-9XYZ]{3}");
    let parts: Vec<&str> = text.split(" · ").collect();
    let code = parts
        .iter()
        .find(|part| {
            CODE.find(part)
                .is_some_and(|m| !is_alphanumeric(char_at(part, m.end())))
        })
        .map(|part| part[..6].to_string());
    let out = match code {
        Some(code) => parts
            .iter()
            .map(|part| {
                if is_letter_grade(part) {
                    rules.grade(&code, part)
                } else {
                    part.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join(" · "),
        None => text.to_string(),
    };
    let out = amounts(&out, rules.amount_factor());
    if rules.makes_up_indexes() {
        indexes(&out, rules)
    } else {
        out
    }
}

/// A made-up IP or IPK in place of `real` ("3.26" → "2.71"), from `roll` (`index` in report.ts).
pub fn fake_index(real: &str, roll: f64) -> String {
    let decimals = real.chars().count().saturating_sub(2);
    let separator = real.chars().nth(1).unwrap_or('.');
    to_fixed(2.0 + 2.0 * roll, decimals).replacen('.', &separator.to_string(), 1)
}
