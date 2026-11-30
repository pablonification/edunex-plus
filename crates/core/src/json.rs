//! JSON written the way JavaScript's `JSON.stringify` writes it, so saved files and hashes match the
//! TypeScript engine's byte for byte. `serde_json` alone differs in two places: it writes a whole `f64`
//! as `1.0` (JS: `1`) and large or tiny numbers as `1e21` (JS: `1e+21`); and JS orders an object's
//! integer-like keys first. Reading needs serde_json's `float_roundtrip` (on in this crate): without it a
//! number like 123456789012345680000 can come back one bit off. Always serialize datasets through [`to_string`], never `serde_json::to_string`.

use serde::Serialize;
use serde_json::{Map, Value};
use std::fmt::Write;

/// `JSON.stringify(value)`: keys in the order JS keeps them (integer-like first, ascending; then the rest
/// as inserted).
pub fn to_string<T: Serialize + ?Sized>(value: &T) -> serde_json::Result<String> {
    Ok(stringify(&serde_json::to_value(value)?))
}

/// `JSON.stringify(value)` of a parsed JSON value.
pub fn stringify(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, false);
    out
}

/// `JSON.stringify(value, allKeysSorted)`: every object's keys in JS's sort order (UTF-16 code units).
pub fn stringify_sorted(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value, true);
    out
}

/// `String(number)`: JavaScript's Number::toString for a finite or non-finite `f64`.
pub fn number_to_string(n: f64) -> String {
    if n.is_nan() {
        return "NaN".into();
    }
    if n == 0.0 {
        return "0".into();
    }
    if n.is_infinite() {
        return if n > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    // Rust's `{:e}` gives the shortest digits that read back as the same f64, as JS does.
    let sci = format!("{:e}", n.abs());
    let (mantissa, exp) = sci.split_once('e').expect("{:e} has an exponent");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n_exp = exp.parse::<i32>().expect("exponent") + 1; // value = 0.digits × 10^n_exp
    let mut out = String::new();
    if n < 0.0 {
        out.push('-');
    }
    if k <= n_exp && n_exp <= 21 {
        out.push_str(&digits);
        out.extend(std::iter::repeat_n('0', (n_exp - k) as usize));
    } else if 0 < n_exp && n_exp <= 21 {
        out.push_str(&digits[..n_exp as usize]);
        out.push('.');
        out.push_str(&digits[n_exp as usize..]);
    } else if -6 < n_exp && n_exp <= 0 {
        out.push_str("0.");
        out.extend(std::iter::repeat_n('0', (-n_exp) as usize));
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = n_exp - 1;
        let _ = write!(out, "e{}{}", if e < 0 { '-' } else { '+' }, e.abs());
    }
    out
}

fn write_number(out: &mut String, n: &serde_json::Number) {
    if let Some(i) = n.as_i64() {
        // Integers beyond 2^53 read into JS as the nearest f64; write them as JS would.
        if i.unsigned_abs() <= 1 << 53 {
            let _ = write!(out, "{i}");
            return;
        }
    }
    let f = n.as_f64().unwrap_or(f64::NAN);
    // JSON.stringify writes non-finite numbers as null.
    if f.is_finite() {
        out.push_str(&number_to_string(f));
    } else {
        out.push_str("null");
    }
}

/// A JS string literal as `JSON.stringify` writes it (JSON's escapes; nothing else escaped).
pub fn write_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A key JS treats as an array index ("0", "17"; not "01" or "-1"): such keys come first in an object.
fn array_index(key: &str) -> Option<u32> {
    if key.is_empty()
        || (key.len() > 1 && key.starts_with('0'))
        || !key.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    key.parse::<u32>().ok().filter(|i| *i != u32::MAX)
}

/// JS's default sort for strings: by UTF-16 code units.
pub fn js_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn ordered_keys(map: &Map<String, Value>, sorted: bool) -> Vec<&String> {
    let mut keys: Vec<&String> = map.keys().collect();
    if sorted {
        keys.sort_by(|a, b| js_cmp(a, b));
    } else {
        // Stable: integer-like keys first by value, the rest keep insertion order.
        keys.sort_by_key(|k| array_index(k).map_or((1, 0), |i| (0, i)));
    }
    keys
}

fn write_value(out: &mut String, value: &Value, sorted: bool) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(out, n),
        Value::String(s) => write_string(out, s),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item, sorted);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (i, key) in ordered_keys(map, sorted).into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, &map[key], sorted);
            }
            out.push('}');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_read_as_javascript_writes_them() {
        for (n, js) in [
            (1.0, "1"),
            (-1.5, "-1.5"),
            (0.1, "0.1"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1.5e-7, "1.5e-7"),
            (0.000001, "0.000001"),
            (1.7976931348623157e308, "1.7976931348623157e+308"),
            (5e-324, "5e-324"),
            (1764547200000.0, "1764547200000"),
            (-0.0, "0"),
            (0.30000000000000004, "0.30000000000000004"),
        ] {
            assert_eq!(number_to_string(n), js, "{n}");
        }
    }

    #[test]
    fn objects_put_integer_keys_first_unless_sorted() {
        let v: Value =
            serde_json::from_str(r#"{"b":1,"10":2,"a":[1.0,"x\n\u0001"],"2":null,"01":true}"#)
                .unwrap();
        assert_eq!(
            stringify(&v),
            r#"{"2":null,"10":2,"b":1,"a":[1,"x\n\u0001"],"01":true}"#
        );
        assert_eq!(
            stringify_sorted(&v),
            r#"{"01":true,"10":2,"2":null,"a":[1,"x\n\u0001"],"b":1}"#
        );
        assert_eq!(to_string(&json!({"t": 2.0})).unwrap(), r#"{"t":2}"#);
    }

    #[test]
    fn sorting_follows_utf16_like_javascript() {
        // By code point U+FF5E comes first; in UTF-16 U+1F600 (0xD83D 0xDE00) does, as in JS.
        let v: Value = serde_json::from_str(r#"{"😀":1,"～":2}"#).unwrap();
        assert_eq!(stringify_sorted(&v), r#"{"😀":1,"～":2}"#);
    }
}
