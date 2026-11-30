//! Every word on screen, in Bahasa Indonesia and English, from `src/core/strings` (the one place they're
//! written) by way of `crates/core/strings.json` (`node scripts/rust/strings.mjs`). [`translate`] fills
//! `{name}` placeholders and picks plural forms as `src/core/strings.ts`' `translate()` does.

use crate::json::number_to_string;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The generated table, embedded in the binary.
pub const STRINGS_JSON: &str = include_str!("../strings.json");
/// The fingerprint of the sources `strings.json` was written from (see [`sources_fingerprint`]).
pub const STRINGS_SOURCES: &str = include_str!("../strings.sources");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Id,
    En,
}

/// Which words to use where the desktop and the phone say a thing differently (`wording.native.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wording {
    Desktop,
    Phone,
}

/// A placeholder's value: `translate()`'s `string | number`.
#[derive(Clone, Debug, PartialEq)]
pub enum Var {
    Str(String),
    Num(f64),
}

impl Var {
    fn text(&self) -> String {
        match self {
            Var::Str(s) => s.clone(),
            Var::Num(n) => number_to_string(*n),
        }
    }

    /// `Number(value)`, for the count that picks a plural form.
    fn number(&self) -> f64 {
        match self {
            Var::Num(n) => *n,
            Var::Str(s) => {
                let t = s.trim();
                if t.is_empty() {
                    0.0
                } else {
                    t.parse().unwrap_or(f64::NAN)
                }
            }
        }
    }
}

impl From<&str> for Var {
    fn from(s: &str) -> Self {
        Var::Str(s.into())
    }
}
impl From<String> for Var {
    fn from(s: String) -> Self {
        Var::Str(s)
    }
}
macro_rules! var_from_number {
    ($($t:ty),*) => {$(impl From<$t> for Var { fn from(n: $t) -> Self { Var::Num(n as f64) } })*};
}
var_from_number!(f64, f32, i64, i32, u64, u32, usize);

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum English {
    One(String),
    Forms { one: String, other: String },
}

#[derive(Debug, Deserialize)]
struct Entry {
    id: String,
    en: English,
}

#[derive(Deserialize)]
struct Table {
    strings: HashMap<String, Entry>,
    phone: HashMap<String, Entry>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        serde_json::from_str(STRINGS_JSON).expect("strings.json is the generated table")
    })
}

/// Whether the catalog has `key` (an alert's text keys are checked against it, as `AlertText` does).
pub fn has_key(key: &str) -> bool {
    table().strings.contains_key(key)
}

/// `Intl.PluralRules(lang).select(count) === "one"`: Indonesian has no plural; English's one is exactly ±1.
fn is_one(lang: Lang, count: f64) -> bool {
    lang == Lang::En && count.abs() == 1.0
}

/// `translate(lang, key, vars)` on the desktop. An unknown key gives the key itself (TS's types rule it out).
pub fn translate(lang: Lang, key: &str, vars: &[(&str, Var)]) -> String {
    translate_with(Wording::Desktop, lang, key, vars)
}

/// `translate()` with the desktop's or the phone's wording.
pub fn translate_with(wording: Wording, lang: Lang, key: &str, vars: &[(&str, Var)]) -> String {
    let t = table();
    let entry = (wording == Wording::Phone)
        .then(|| t.phone.get(key))
        .flatten()
        .or_else(|| t.strings.get(key));
    let Some(entry) = entry else {
        return key.to_string();
    };
    let text = match (lang, &entry.en) {
        (Lang::Id, _) => &entry.id,
        (Lang::En, English::One(text)) => text,
        (Lang::En, English::Forms { one, other }) => {
            let count = vars
                .iter()
                .find(|(name, _)| *name == "count")
                .map_or(0.0, |(_, v)| v.number());
            if is_one(lang, count) { one } else { other }
        }
    };
    fill(text, vars)
}

/// `text.replace(/\{(\w+)\}/g, …)`: a placeholder without a value stays as written.
fn fill(text: &str, vars: &[(&str, Var)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let name_len = after
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        if name_len > 0 && after.as_bytes().get(name_len) == Some(&b'}') {
            let name = &after[..name_len];
            match vars.iter().find(|(n, _)| *n == name) {
                Some((_, value)) => out.push_str(&value.text()),
                None => out.push_str(&rest[open..open + name_len + 2]),
            }
            rest = &after[name_len + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// The files `strings.json` comes from, relative to the repository root, sorted (as the script lists them).
pub fn source_files(root: &std::path::Path) -> std::io::Result<Vec<String>> {
    let mut files = vec![
        "src/core/strings.ts".to_string(),
        "src/core/intl.ts".to_string(),
    ];
    for entry in std::fs::read_dir(root.join("src/core/strings"))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.ends_with(".ts") {
            files.push(format!("src/core/strings/{name}"));
        }
    }
    files.sort();
    Ok(files)
}

/// The fingerprint `scripts/rust/strings.mjs` writes beside `strings.json`, of the sources as they are now.
pub fn sources_fingerprint(root: &std::path::Path) -> std::io::Result<String> {
    crate::fingerprint::fingerprint(root, &source_files(root)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_placeholders_and_keeps_unknown_ones() {
        let vars = [("a", Var::from("x")), ("n", Var::from(1234.5))];
        assert_eq!(
            fill("{a} and {n}, {b}, {not a name}, {", &vars),
            "x and 1234.5, {b}, {not a name}, {"
        );
        assert_eq!(fill("{a}{a}", &vars), "xx");
    }

    #[test]
    fn english_counts_pick_one_only_for_exactly_one() {
        assert!(is_one(Lang::En, 1.0));
        assert!(is_one(Lang::En, -1.0));
        assert!(!is_one(Lang::En, 1.5));
        assert!(!is_one(Lang::Id, 1.0));
        assert_eq!(Var::from("1").number(), 1.0);
        assert_eq!(Var::from("").number(), 0.0);
    }
}
