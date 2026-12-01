//! The bug ledger (`docs/rust/bugs.toml`, ADR 0019 Hill 8): its rows, read without a TOML crate (the file is ours and
//! keeps to one shape: `[[bug]]` tables of `key = "string"` or `key = number` lines), and the checks
//! `tests/bugs_ledger.rs` runs against the git log and the workspace's tests.

use std::collections::BTreeMap;
use std::fmt;

/// Where a fix landed.
pub const AREAS: &[&str] = &[
    "engine",
    "core",
    "desktop",
    "app-ui",
    "phone-ui",
    "phone-host",
    "ci",
    "docs",
    "release",
    "site",
    "relay",
];
/// How a row's rule is held: a Rust property, a TS fast-check property, or nothing to hold (no behaviour changed).
pub const KINDS: &[&str] = &["proptest", "fast-check", "not-behavior"];
pub const STATUSES: &[&str] = &["todo", "done"];

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Row {
    /// Line in bugs.toml where the row starts (for messages).
    pub line: usize,
    pub fields: BTreeMap<String, String>,
}

impl Row {
    pub fn get(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or("")
    }
    /// The row's name in messages: its sha or issue, then its subject.
    pub fn label(&self) -> String {
        let id = if self.get("sha").is_empty() {
            format!("issue #{}", self.get("issue"))
        } else {
            self.get("sha").chars().take(10).collect()
        };
        format!("{id} {} (bugs.toml:{})", self.get("subject"), self.line)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bugs.toml:{}: {}", self.line, self.message)
    }
}

/// Reads the ledger: comments, blank lines, `[[bug]]` headers and `key = value` lines; anything else is an error.
pub fn parse(text: &str) -> Result<Vec<Row>, ParseError> {
    let mut rows: Vec<Row> = Vec::new();
    for (at, raw) in text.lines().enumerate() {
        let line = at + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "[[bug]]" {
            rows.push(Row {
                line,
                ..Row::default()
            });
            continue;
        }
        let err = |message: &str| ParseError {
            line,
            message: message.to_string(),
        };
        let row = rows
            .last_mut()
            .ok_or_else(|| err("a field before the first [[bug]]"))?;
        let (key, value) = trimmed
            .split_once('=')
            .ok_or_else(|| err("expected `key = value`"))?;
        let key = key.trim();
        if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(err("a key is letters, digits and _"));
        }
        let value = value.trim();
        let parsed = if let Some(inner) = value.strip_prefix('"') {
            unquote(inner).ok_or_else(|| err("a string must close on its line"))?
        } else if !value.is_empty() && value.chars().all(|c| c.is_ascii_digit()) {
            value.to_string()
        } else {
            return Err(err("a value is a \"string\" or a whole number"));
        };
        if row.fields.insert(key.to_string(), parsed).is_some() {
            return Err(err("the same key twice in one row"));
        }
    }
    Ok(rows)
}

/// The text of a basic TOML string after its opening quote, up to its closing one (`\"`, `\\`, `\n`, `\t`).
fn unquote(rest: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let tail = chars.as_str().trim();
                return (tail.is_empty() || tail.starts_with('#')).then_some(out);
            }
            '\\' => match chars.next()? {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                _ => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// Writes a value as a basic TOML string.
pub fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// What's wrong with a row on its own (fields, kinds, a reason where one is due).
pub fn row_problems(row: &Row) -> Vec<String> {
    let mut problems = Vec::new();
    let label = row.label();
    if row.get("sha").is_empty() == row.get("issue").is_empty() {
        problems.push(format!(
            "{label}: a row has a sha or an issue, not both or neither"
        ));
    }
    for key in ["subject", "area", "broke", "kind", "status"] {
        if row.get(key).is_empty() {
            problems.push(format!("{label}: `{key}` is empty"));
        }
    }
    let known = [
        "sha",
        "issue",
        "subject",
        "area",
        "broke",
        "kind",
        "reason",
        "test",
        "status",
        "rust_test",
        "fixed_by",
        "proof",
    ];
    for key in row.fields.keys() {
        if !known.contains(&key.as_str()) {
            problems.push(format!("{label}: unknown field `{key}`"));
        }
    }
    if !row.get("area").is_empty() && !AREAS.contains(&row.get("area")) {
        problems.push(format!(
            "{label}: area `{}` isn't one of {AREAS:?}",
            row.get("area")
        ));
    }
    if !row.get("kind").is_empty() && !KINDS.contains(&row.get("kind")) {
        problems.push(format!(
            "{label}: kind `{}` isn't one of {KINDS:?}",
            row.get("kind")
        ));
    }
    if !row.get("status").is_empty() && !STATUSES.contains(&row.get("status")) {
        problems.push(format!(
            "{label}: status `{}` isn't one of {STATUSES:?}",
            row.get("status")
        ));
    }
    let not_behavior = row.get("kind") == "not-behavior";
    if not_behavior && row.get("reason").is_empty() {
        problems.push(format!("{label}: not-behavior needs a `reason`"));
    }
    if !not_behavior && !row.get("reason").is_empty() {
        problems.push(format!("{label}: `reason` is only for not-behavior rows"));
    }
    if row.get("status") == "done" && !not_behavior && row.get("test").is_empty() {
        problems.push(format!("{label}: done, but no `test` named"));
    }
    if not_behavior && (!row.get("test").is_empty() || row.get("status") != "done") {
        problems.push(format!(
            "{label}: a not-behavior row has no test and is done"
        ));
    }
    let proof = row.get("proof");
    if !proof.is_empty() {
        if !is_proof(proof) {
            problems.push(format!(
                "{label}: `proof` is \"mutation: <what was put back>\" or \"ts-parent\", not `{proof}`"
            ));
        }
        if row.get("test").is_empty() {
            problems.push(format!(
                "{label}: a `proof` is for a row whose test is written"
            ));
        }
    }
    if needs_proof(row) && row.get("status") == "done" && proof.is_empty() {
        problems.push(format!(
            "{label}: done, but no `proof` that its property fails on the code before the fix"
        ));
    }
    if !row.get("rust_test").is_empty() && row.get("kind") != "fast-check" {
        problems.push(format!(
            "{label}: `rust_test` is for a row a TS property holds until the port has its own"
        ));
    }
    problems
}

/// How a property was shown to fail on the code before its fix: a mutation put the bug back in the Rust code
/// (`mutation: <what>`), or the property ran against the TS engine at the fix's parent (`ts-parent`).
pub fn is_proof(proof: &str) -> bool {
    proof == "ts-parent"
        || proof
            .strip_prefix("mutation: ")
            .is_some_and(|what| !what.trim().is_empty())
}

/// An engine or core row with a rule to hold owes a proof that its property catches the bug.
pub fn needs_proof(row: &Row) -> bool {
    matches!(row.get("area"), "engine" | "core") && row.get("kind") != "not-behavior"
}

/// Counts for the summary line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub rows: usize,
    pub done: usize,
    pub todo: usize,
    pub not_behavior: usize,
    pub proptest: usize,
    pub fast_check: usize,
    /// Rows a TS property holds whose Rust proptest is still owed (`rust_test = "todo"`).
    pub rust_owed: usize,
    /// Engine and core rows with a rule to hold, and how many of them carry a `proof`.
    pub engine_core: usize,
    pub engine_core_proven: usize,
}

pub fn counts(rows: &[Row]) -> Counts {
    let mut c = Counts {
        rows: rows.len(),
        ..Counts::default()
    };
    for row in rows {
        match row.get("kind") {
            "not-behavior" => c.not_behavior += 1,
            "proptest" => c.proptest += 1,
            "fast-check" => c.fast_check += 1,
            _ => {}
        }
        if row.get("rust_test") == "todo" {
            c.rust_owed += 1;
        }
        if needs_proof(row) {
            c.engine_core += 1;
            if !row.get("proof").is_empty() {
                c.engine_core_proven += 1;
            }
        }
        if row.get("kind") != "not-behavior" {
            match row.get("status") {
                "done" => c.done += 1,
                "todo" => c.todo += 1,
                _ => {}
            }
        }
    }
    c
}

/// Whether Rust source names a function `name` (a `#[test]` fn or a proptest! one).
pub fn rust_defines_fn(source: &str, name: &str) -> bool {
    source.match_indices("fn ").any(|(at, _)| {
        let rest = &source[at + 3..];
        rest.starts_with(name)
            && rest[name.len()..]
                .chars()
                .next()
                .is_some_and(|c| c == '(' || c == '<' || c.is_whitespace())
            && source[..at]
                .chars()
                .last()
                .is_none_or(|c| !c.is_alphanumeric() && c != '_')
    })
}

/// Whether TS source names a test or property `name`: as a quoted title (`it("…"`, `property("…"`).
pub fn ts_names_test(source: &str, name: &str) -> bool {
    ['"', '\'', '`']
        .iter()
        .any(|q| source.contains(&format!("{q}{name}{q}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rows_strings_numbers_and_escapes() {
        let text = "# the ledger\n\n[[bug]]\nsha = \"abc\"\nsubject = \"fix(six): say \\\"no\\\" \\\\ ok\" # why\n\n[[bug]]\nissue = 360\n";
        let rows = parse(text).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].get("subject"), "fix(six): say \"no\" \\ ok");
        assert_eq!(rows[1].get("issue"), "360");
        assert_eq!(rows[1].line, 7);
    }

    #[test]
    fn refuses_what_isnt_the_ledgers_shape() {
        assert_eq!(parse("sha = \"a\"").unwrap_err().line, 1);
        assert!(parse("[[bug]]\nsha = \"a").is_err());
        assert!(parse("[[bug]]\nsha = [1]").is_err());
        assert!(parse("[[bug]]\nsha = \"a\"\nsha = \"b\"").is_err());
    }

    #[test]
    fn quote_and_parse_round_trip() {
        for value in ["plain", "with \"quotes\"", "back\\slash", "tab\tand\nline"] {
            let rows = parse(&format!("[[bug]]\nsubject = {}\n", quote(value))).unwrap();
            assert_eq!(rows[0].get("subject"), value);
        }
    }

    #[test]
    fn finds_rust_fns_and_ts_titles_by_whole_name() {
        let rust = "proptest! { #[test] fn six_pace_holds(a in 0u8..) {} }\nfn other_six_pace_holds_too() {}";
        assert!(rust_defines_fn(rust, "six_pace_holds"));
        assert!(!rust_defines_fn(rust, "six_pace"));
        assert!(!rust_defines_fn(rust, "pace_holds"));
        assert!(ts_names_test(
            "property(\"dates keep their day\", () => {})",
            "dates keep their day"
        ));
        assert!(!ts_names_test(
            "it(\"dates keep their day twice\")",
            "dates keep their day"
        ));
    }

    #[test]
    fn flags_rows_that_dont_hold_together() {
        let mut row = Row::default();
        for (k, v) in [
            ("sha", "abc"),
            ("subject", "fix: x"),
            ("area", "engine"),
            ("broke", "a rule"),
            ("kind", "not-behavior"),
            ("status", "done"),
        ] {
            row.fields.insert(k.into(), v.into());
        }
        assert_eq!(row_problems(&row).len(), 1, "not-behavior without a reason");
        row.fields.insert("reason".into(), "copy only".into());
        assert!(row_problems(&row).is_empty());
        row.fields.insert("kind".into(), "proptest".into());
        assert_eq!(
            row_problems(&row).len(),
            3,
            "a reason on a behaviour row, done without a test, and done without a proof"
        );
    }

    #[test]
    fn a_done_engine_or_core_row_says_how_its_property_was_proven() {
        let mut row = Row::default();
        for (k, v) in [
            ("sha", "abc1234"),
            ("subject", "fix: x"),
            ("area", "engine"),
            ("broke", "a rule"),
            ("kind", "proptest"),
            ("test", "a_rule_holds"),
            ("status", "done"),
        ] {
            row.fields.insert(k.into(), v.into());
        }
        assert_eq!(row_problems(&row).len(), 1, "done without a proof");
        for good in ["ts-parent", "mutation: read a cut page as whole"] {
            row.fields.insert("proof".into(), good.into());
            assert!(row_problems(&row).is_empty(), "{good}");
        }
        for bad in ["mutation:", "mutation:  ", "ran it", "ts-parent "] {
            row.fields.insert("proof".into(), bad.into());
            assert_eq!(row_problems(&row).len(), 1, "{bad}");
        }
        // A desktop row's proof is welcome but not owed.
        row.fields.insert("area".into(), "desktop".into());
        row.fields.remove("proof");
        assert!(row_problems(&row).is_empty());
        // A proof with no test is a mistake.
        row.fields.insert("proof".into(), "ts-parent".into());
        row.fields.insert("test".into(), String::new());
        row.fields.insert("status".into(), "todo".into());
        assert_eq!(row_problems(&row).len(), 1);
    }

    #[test]
    fn counts_engine_and_core_rows_and_their_proofs() {
        let text = "[[bug]]\narea = \"engine\"\nkind = \"proptest\"\nproof = \"ts-parent\"\nstatus = \"done\"\n\
            [[bug]]\narea = \"core\"\nkind = \"fast-check\"\nstatus = \"todo\"\n\
            [[bug]]\narea = \"core\"\nkind = \"not-behavior\"\nstatus = \"done\"\n\
            [[bug]]\narea = \"phone-ui\"\nkind = \"fast-check\"\nstatus = \"todo\"\n";
        let c = counts(&parse(text).unwrap());
        assert_eq!((c.engine_core, c.engine_core_proven), (2, 1));
    }
}
