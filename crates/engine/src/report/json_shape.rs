//! An Edunex answer that didn't fit, as the report's issue shows it (`report/json-shape.ts`): the item its
//! check names, each value turned into its type, the field the check failed on marked. Field names and types
//! only, never a value.

use serde_json::Value;

/// "/course/tasks: data.8.attributes.files Invalid input: …" → ["data", "8", "attributes", "files"].
pub fn check_path(check: &str) -> Option<Vec<String>> {
    // `^\/\S*: (\S+) `
    let rest = check.strip_prefix('/')?;
    let colon = rest.find(": ")?;
    if rest[..colon].chars().any(char::is_whitespace) {
        return None;
    }
    let after = &rest[colon + 2..];
    let end = after.find(|c: char| c.is_whitespace())?;
    // JS's `\S+` then a space: the path ends at the first whitespace, which must be a space.
    if !after[end..].starts_with(' ') || end == 0 {
        return None;
    }
    let path = &after[..end];
    (path != "(root)").then(|| path.split('.').map(str::to_string).collect())
}

const DEPTH: usize = 4;
const FIELDS: usize = 60;
const LINES: usize = 120;
const MARK: &str = "  ← the check";

fn is_index(part: &str) -> bool {
    !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit())
}

/// The item `path` runs through, as lines of its shape with the failing field marked: (at, shape).
pub fn item_shape(body: &str, path: &[String]) -> Option<(String, String)> {
    let last = path.iter().rposition(|p| is_index(p));
    let to = match last {
        Some(i) => &path[..=i],
        None => &path[..0],
    };
    let root: Value = serde_json::from_str(body).ok()?;
    let mut value = &root;
    for part in to {
        value = match value {
            Value::Object(o) => o.get(part)?,
            Value::Array(items) => match part.parse::<usize>() {
                // `array["08"]` is undefined in JS: only the index as JS writes it.
                Ok(i) if i.to_string() == *part => items.get(i)?,
                // JS reads `array["x"]`: undefined.
                _ => return None,
            },
            _ => return None,
        };
    }
    let rest: Vec<&str> = path[to.len()..].iter().map(String::as_str).collect();
    let lines = render(value, Some(&rest), "", 0);
    let shape = if lines.len() > LINES {
        let mut cut = lines[..LINES].to_vec();
        cut.push("…".into());
        cut
    } else {
        lines
    };
    let at = if to.is_empty() {
        "(the whole answer)".to_string()
    } else {
        to.join(".")
    };
    Some((at, shape.join("\n")))
}

fn type_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        _ => "object",
    }
}

/// `value`'s shape as lines, the first without its indent; `route`: what's left of the check's path.
fn render(value: &Value, route: Option<&[&str]>, indent: &str, depth: usize) -> Vec<String> {
    let mark = if route.is_some_and(<[&str]>::is_empty) {
        MARK
    } else {
        ""
    };
    let inner = format!("{indent}  ");
    let (next, rest): (Option<&str>, &[&str]) = match route {
        Some([first, rest @ ..]) => (Some(first), rest),
        _ => (None, &[]),
    };
    match value {
        Value::Array(items) => {
            if items.is_empty() {
                return vec![format!("[]{mark}")];
            }
            let named = next
                .is_some_and(|n| is_index(n) && n.parse::<usize>().is_ok_and(|i| i < items.len()));
            let index = if named {
                next.unwrap().parse::<usize>().unwrap()
            } else {
                0
            };
            let label = format!(
                "{} {}, item {index}:",
                items.len(),
                if items.len() == 1 { "item" } else { "items" }
            );
            if depth >= DEPTH && !named {
                return vec![format!("[{label} …]{mark}")];
            }
            let mut lines =
                render(&items[index], named.then_some(rest), &inner, depth + 1).into_iter();
            let first = lines.next().unwrap_or_default();
            let mut out = vec![format!("[{label}{mark}"), format!("{inner}{first}")];
            out.extend(lines);
            out.push(format!("{indent}]"));
            out
        }
        Value::Object(fields) => {
            if depth >= DEPTH && next.is_none() {
                let n = fields.len();
                return vec![format!(
                    "{{{n} {} …}}{mark}",
                    if n == 1 { "field" } else { "fields" }
                )];
            }
            let mut out = vec![format!("{{{mark}")];
            for (key, field) in fields.iter().take(FIELDS) {
                let route = (Some(key.as_str()) == next).then_some(rest);
                let mut lines = render(field, route, &inner, depth + 1).into_iter();
                let first = lines.next().unwrap_or_default();
                out.push(format!("{inner}{key}: {first}"));
                out.extend(lines);
            }
            if fields.len() > FIELDS {
                out.push(format!("{inner}… {} more fields", fields.len() - FIELDS));
            }
            if let Some(next) = next
                && !fields.contains_key(next)
            {
                out.push(format!("{inner}{next}: (missing){MARK}"));
            }
            out.push(format!("{indent}}}"));
            out
        }
        other => vec![format!("{}{mark}", type_of(other))],
    }
}
