//! What zod does with Edunex's answers (`schemas.ts`, and the shapes in `task-records.ts`, `course-page.ts`,
//! `task-threads.ts`, `hand-in.ts`), as data: a [`Schema`] checks a JSON value and gives what zod's `parse`
//! gives (unknown keys dropped unless the object keeps them, transforms applied), or zod's first issue, word
//! for word ("0.course_code Invalid input: expected string, received undefined"), since that sentence is
//! what the Edunex status says when Edunex changes something.
//!
//! zod v4's rules kept here: an object checks its keys in the schema's order and keeps going after a
//! failure; a union takes its first option that passes, else the one option whose issues didn't abort (a
//! pattern or length check doesn't; a wrong type, a literal or a transform's input does), else says
//! "Invalid input" at the union.

use regex::Regex;
use serde_json::{Map, Value};
use std::sync::LazyLock;

/// One of zod's transforms after a check passed (`.transform(...)`), named by what it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    /// `Number`: a digit string or a number, as a number.
    ToNumber,
    /// The Edunex flag `true | 1` → true, `false | 0` → false.
    Flag,
    /// The submit bit: `1 | "1" | true` → true.
    SubmitBit,
    /// `value ?? null`.
    OrNull,
    /// `files ?? []`.
    OrEmpty,
}

#[derive(Debug)]
pub enum Schema {
    Unknown,
    Number,
    /// `z.number().int()`.
    Int,
    /// `z.number().int().positive()`.
    PositiveInt,
    String,
    /// `z.string().regex(…)`, with the pattern as zod writes it (`/^\d+$/`).
    Pattern(&'static LazyLock<Regex>, &'static str),
    /// `z.string().url()`.
    Url,
    /// `z.string().min(min).max(max)`.
    Sized(usize, usize),
    Bool,
    LitStr(&'static str),
    LitNum(f64),
    Nullable(Box<Schema>),
    Optional(Box<Schema>),
    Union(Vec<Schema>),
    Array(Box<Schema>),
    /// `z.array(…).max(n)`.
    ArrayMax(Box<Schema>, usize),
    /// Keys in the schema's order; `loose`: unknown keys kept (`looseObject`, `.passthrough()`).
    Object(Vec<(&'static str, Schema)>, bool),
    /// `z.record(z.string(), …)`.
    Record(Box<Schema>),
    /// A check, then a transform (zod's pipe: any issue in the check aborts).
    Pipe(Box<Schema>, Transform),
}

/// Builders, so schemas read like the zod they stand for.
pub mod build {
    use super::*;

    pub fn obj(fields: Vec<(&'static str, Schema)>) -> Schema {
        Schema::Object(fields, false)
    }
    pub fn loose(fields: Vec<(&'static str, Schema)>) -> Schema {
        Schema::Object(fields, true)
    }
    pub fn arr(item: Schema) -> Schema {
        Schema::Array(Box::new(item))
    }
    pub fn null(inner: Schema) -> Schema {
        Schema::Nullable(Box::new(inner))
    }
    pub fn opt(inner: Schema) -> Schema {
        Schema::Optional(Box::new(inner))
    }
    /// `.nullable().optional()`.
    pub fn nullish(inner: Schema) -> Schema {
        opt(null(inner))
    }
    pub fn union(options: Vec<Schema>) -> Schema {
        Schema::Union(options)
    }
    pub fn pipe(inner: Schema, transform: Transform) -> Schema {
        Schema::Pipe(Box::new(inner), transform)
    }
    pub fn record(value: Schema) -> Schema {
        Schema::Record(Box::new(value))
    }
}

/// A place in the value: a key or an index.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub path: Vec<Seg>,
    pub message: String,
    /// zod's `continue: false`: a wrong type, a literal, anything under a transform.
    aborts: bool,
}

impl Issue {
    fn new(message: impl Into<String>, aborts: bool) -> Self {
        Self {
            path: Vec::new(),
            message: message.into(),
            aborts,
        }
    }

    /// `issue.path.join(".") || "(root)"`, then the message.
    pub fn describe(&self) -> String {
        let path: Vec<String> = self
            .path
            .iter()
            .map(|seg| match seg {
                Seg::Key(key) => key.clone(),
                Seg::Index(at) => at.to_string(),
            })
            .collect();
        let path = path.join(".");
        format!(
            "{} {}",
            if path.is_empty() { "(root)" } else { &path },
            self.message
        )
    }
}

/// What zod says it received: `typeof`, with null and arrays named.
fn received(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn expected(what: &str, value: Option<&Value>) -> Issue {
    Issue::new(
        format!(
            "Invalid input: expected {what}, received {}",
            received(value)
        ),
        true,
    )
}

/// JavaScript's `Number(value)` for what the transforms see (digit strings and numbers).
fn number_of(value: &Value) -> Value {
    match value {
        Value::String(text) => text
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::Null, Value::Number),
        other => other.clone(),
    }
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64()
}

fn transform(how: Transform, value: Option<Value>) -> Option<Value> {
    match how {
        Transform::ToNumber => value.map(|v| number_of(&v)),
        Transform::Flag => {
            value.map(|v| Value::Bool(v == Value::Bool(true) || number(&v) == Some(1.0)))
        }
        Transform::SubmitBit => value.map(|v| {
            Value::Bool(
                v == Value::Bool(true) || number(&v) == Some(1.0) || v.as_str() == Some("1"),
            )
        }),
        Transform::OrNull => Some(value.unwrap_or(Value::Null)),
        Transform::OrEmpty => Some(match value {
            None | Some(Value::Null) => Value::Array(Vec::new()),
            Some(v) => v,
        }),
    }
}

/// Runs `schema` on `value` (None: the key isn't there): what zod's parse returns (None: undefined), or
/// every issue, in zod's order.
fn run(schema: &Schema, value: Option<&Value>) -> Result<Option<Value>, Vec<Issue>> {
    let one = |issue: Issue| Err(vec![issue]);
    match schema {
        Schema::Unknown => Ok(value.cloned()),
        Schema::Number => match value {
            Some(Value::Number(_)) => Ok(value.cloned()),
            _ => one(expected("number", value)),
        },
        Schema::Int | Schema::PositiveInt => match value {
            Some(Value::Number(n)) => {
                let n = n.as_f64().unwrap_or(f64::NAN);
                if n.fract() != 0.0 || n.abs() > 9_007_199_254_740_991.0 {
                    return one(Issue::new(
                        "Invalid input: expected int, received number",
                        true,
                    ));
                }
                if matches!(schema, Schema::PositiveInt) && n <= 0.0 {
                    return one(Issue::new("Too small: expected number to be >0", false));
                }
                Ok(value.cloned())
            }
            _ => one(expected("number", value)),
        },
        Schema::String => match value {
            Some(Value::String(_)) => Ok(value.cloned()),
            _ => one(expected("string", value)),
        },
        Schema::Pattern(re, shown) => match value {
            Some(Value::String(text)) if re.is_match(text) => Ok(value.cloned()),
            Some(Value::String(_)) => one(Issue::new(
                format!("Invalid string: must match pattern {shown}"),
                false,
            )),
            _ => one(expected("string", value)),
        },
        Schema::Url => match value {
            Some(Value::String(text)) if url::Url::parse(text).is_ok() => Ok(value.cloned()),
            Some(Value::String(_)) => one(Issue::new("Invalid URL", false)),
            _ => one(expected("string", value)),
        },
        Schema::Sized(min, max) => match value {
            Some(Value::String(text)) => {
                // zod counts UTF-16 code units, as `length` does.
                let length = text.encode_utf16().count();
                if length < *min {
                    one(Issue::new(
                        format!("Too small: expected string to have >={min} characters"),
                        false,
                    ))
                } else if length > *max {
                    one(Issue::new(
                        format!("Too big: expected string to have <={max} characters"),
                        false,
                    ))
                } else {
                    Ok(value.cloned())
                }
            }
            _ => one(expected("string", value)),
        },
        Schema::Bool => match value {
            Some(Value::Bool(_)) => Ok(value.cloned()),
            _ => one(expected("boolean", value)),
        },
        Schema::LitStr(literal) => match value {
            Some(Value::String(text)) if text == literal => Ok(value.cloned()),
            _ => one(Issue::new(
                format!("Invalid input: expected \"{literal}\""),
                true,
            )),
        },
        Schema::LitNum(literal) => match value {
            Some(Value::Number(n)) if n.as_f64() == Some(*literal) => Ok(value.cloned()),
            _ => one(Issue::new(
                format!(
                    "Invalid input: expected {}",
                    edunex_core::json::number_to_string(*literal)
                ),
                true,
            )),
        },
        Schema::Nullable(inner) => match value {
            Some(Value::Null) => Ok(Some(Value::Null)),
            _ => run(inner, value),
        },
        Schema::Optional(inner) => match value {
            None => Ok(None),
            _ => run(inner, value),
        },
        Schema::Union(options) => {
            let mut results = Vec::with_capacity(options.len());
            for option in options {
                match run(option, value) {
                    Ok(out) => return Ok(out),
                    Err(issues) => results.push(issues),
                }
            }
            let mut standing = results
                .into_iter()
                .filter(|issues| !issues.iter().any(|issue| issue.aborts));
            match (standing.next(), standing.next()) {
                (Some(issues), None) => Err(issues),
                _ => one(Issue::new("Invalid input", true)),
            }
        }
        Schema::Array(item) | Schema::ArrayMax(item, _) => {
            let Some(Value::Array(items)) = value else {
                return one(expected("array", value));
            };
            let mut out = Vec::with_capacity(items.len());
            let mut issues = Vec::new();
            for (at, element) in items.iter().enumerate() {
                match run(item, Some(element)) {
                    Ok(parsed) => out.push(parsed.unwrap_or(Value::Null)),
                    Err(found) => issues.extend(found.into_iter().map(|mut issue| {
                        issue.path.insert(0, Seg::Index(at));
                        issue
                    })),
                }
            }
            if let Schema::ArrayMax(_, max) = schema
                && items.len() > *max
            {
                issues.push(Issue::new(
                    format!("Too big: expected array to have <={max} items"),
                    false,
                ));
            }
            if issues.is_empty() {
                Ok(Some(Value::Array(out)))
            } else {
                Err(issues)
            }
        }
        Schema::Object(fields, keep) => {
            let Some(Value::Object(input)) = value else {
                return one(expected("object", value));
            };
            let mut out = Map::new();
            let mut issues = Vec::new();
            for (key, field) in fields {
                match run(field, input.get(*key)) {
                    Ok(Some(parsed)) => {
                        out.insert((*key).to_string(), parsed);
                    }
                    Ok(None) => {}
                    Err(found) => issues.extend(found.into_iter().map(|mut issue| {
                        issue.path.insert(0, Seg::Key((*key).to_string()));
                        issue
                    })),
                }
            }
            if !issues.is_empty() {
                return Err(issues);
            }
            if *keep {
                for (key, value) in input {
                    if !fields.iter().any(|(known, _)| known == key) {
                        out.insert(key.clone(), value.clone());
                    }
                }
            }
            Ok(Some(Value::Object(out)))
        }
        Schema::Record(item) => {
            let Some(Value::Object(input)) = value else {
                return one(expected("record", value));
            };
            let mut out = Map::new();
            let mut issues = Vec::new();
            for (key, element) in input {
                match run(item, Some(element)) {
                    Ok(parsed) => {
                        out.insert(key.clone(), parsed.unwrap_or(Value::Null));
                    }
                    Err(found) => issues.extend(found.into_iter().map(|mut issue| {
                        issue.path.insert(0, Seg::Key(key.clone()));
                        issue
                    })),
                }
            }
            if issues.is_empty() {
                Ok(Some(Value::Object(out)))
            } else {
                Err(issues)
            }
        }
        Schema::Pipe(inner, how) => match run(inner, value) {
            Ok(parsed) => Ok(transform(*how, parsed)),
            Err(issues) => Err(issues
                .into_iter()
                .map(|issue| Issue {
                    aborts: true,
                    ..issue
                })
                .collect()),
        },
    }
}

impl Schema {
    /// `schema.safeParse(value)`: zod's output, or its first issue.
    pub fn parse(&self, value: &Value) -> Result<Value, Issue> {
        match run(self, Some(value)) {
            Ok(out) => Ok(out.unwrap_or(Value::Null)),
            Err(mut issues) => Err(issues.swap_remove(0)),
        }
    }

    /// Whether `value` passes (`safeParse(value).success`).
    pub fn accepts(&self, value: &Value) -> bool {
        run(self, Some(value)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::build::*;
    use super::*;
    use serde_json::json;

    static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]+$").unwrap());

    fn id() -> Schema {
        pipe(
            union(vec![Schema::Int, Schema::Pattern(&DIGITS, r"/^\d+$/")]),
            Transform::ToNumber,
        )
    }

    fn said(schema: &Schema, value: Value) -> String {
        match schema.parse(&value) {
            Ok(out) => format!("ok {out}"),
            Err(issue) => issue.describe(),
        }
    }

    // Each as zod 4.6.7 says it (checked on Node 22).
    #[test]
    fn says_what_zod_says() {
        assert_eq!(said(&id(), json!(1.5)), "(root) Invalid input");
        assert_eq!(
            said(&id(), json!("a")),
            r"(root) Invalid string: must match pattern /^\d+$/"
        );
        assert_eq!(said(&id(), json!("12")), "ok 12.0");
        let ab = obj(vec![("a", Schema::Number), ("b", Schema::String)]);
        assert_eq!(
            said(&ab, json!({ "b": 1 })),
            "a Invalid input: expected number, received undefined"
        );
        assert_eq!(
            said(&arr(Schema::Number), json!([1, "a", null])),
            "1 Invalid input: expected number, received string"
        );
        assert_eq!(
            said(&Schema::LitStr("modules"), json!("x")),
            r#"(root) Invalid input: expected "modules""#
        );
        let bit = union(vec![Schema::LitNum(0.0), Schema::LitNum(1.0), Schema::Bool]);
        assert_eq!(said(&bit, json!(2)), "(root) Invalid input");
        assert_eq!(said(&null(Schema::String), Value::Null), "ok null");
        let check = obj(vec![(
            "v",
            pipe(opt(null(Schema::String)), Transform::OrNull),
        )]);
        assert_eq!(said(&check, json!({})), r#"ok {"v":null}"#);
        let nested = union(vec![
            obj(vec![
                ("a", Schema::Pattern(&DIGITS, r"/^\d+$/")),
                ("b", Schema::Number),
            ]),
            Schema::Number,
        ]);
        assert_eq!(said(&nested, json!({ "a": "y" })), "(root) Invalid input");
        let only = union(vec![
            obj(vec![("a", Schema::Pattern(&DIGITS, r"/^\d+$/"))]),
            Schema::Number,
        ]);
        assert_eq!(
            said(&only, json!({ "a": "y" })),
            r"a Invalid string: must match pattern /^\d+$/"
        );
        assert_eq!(said(&Schema::Url, json!("http://")), "(root) Invalid URL");
        assert_eq!(
            said(&Schema::PositiveInt, json!(0)),
            "(root) Too small: expected number to be >0"
        );
        assert_eq!(
            said(&record(Schema::Unknown), json!([])),
            "(root) Invalid input: expected record, received array"
        );
        assert_eq!(
            said(
                &loose(vec![("name", Schema::String)]),
                json!({ "x": 1, "name": "a" })
            ),
            r#"ok {"name":"a","x":1}"#
        );
    }
}
