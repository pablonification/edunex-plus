//! The CSS selectors the readers use (css-select's meaning, for what they need): tags, `*`, `.class`, `#id`,
//! `[attr]`, `[attr=v]`, `[attr^=v]`, `[attr$=v]`, `[attr*=v]`, `[attr~=v]`, the descendant and child
//! combinators, and lists (`th, td`). Anything else is a mistake in the reader, so it panics in its tests.

use super::{Document, NodeId};

#[derive(Debug, Clone, PartialEq)]
enum Op {
    Exists,
    Equals,
    Prefix,
    Suffix,
    Contains,
    Word,
}

#[derive(Debug, Clone, PartialEq)]
struct Attr {
    name: String,
    op: Op,
    value: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Compound {
    tag: Option<String>,
    attrs: Vec<Attr>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Combinator {
    Descendant,
    Child,
}

/// One complex selector, right to left: the subject first, then each step up with how it's joined.
#[derive(Debug, Clone, PartialEq)]
struct Complex {
    subject: Compound,
    up: Vec<(Combinator, Compound)>,
}

/// A parsed selector list.
#[derive(Debug, Clone, PartialEq)]
pub struct Selector(Vec<Complex>);

fn is_ident(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()
}

thread_local! {
    /// Selectors already read on this thread: the readers ask the same few for every row of a table.
    static SEEN: std::cell::RefCell<std::collections::HashMap<String, std::rc::Rc<Selector>>> =
        std::cell::RefCell::default();
}

impl Selector {
    /// `parse`, remembered on this thread.
    pub fn cached(text: &str) -> std::rc::Rc<Selector> {
        SEEN.with(|seen| {
            if let Some(known) = seen.borrow().get(text) {
                return known.clone();
            }
            let parsed = std::rc::Rc::new(Selector::parse(text));
            seen.borrow_mut().insert(text.to_string(), parsed.clone());
            parsed
        })
    }

    pub fn parse(text: &str) -> Selector {
        let mut list = Vec::new();
        for part in split_list(text) {
            list.push(parse_complex(part.trim()).unwrap_or_else(|| {
                panic!("selector {text:?} isn't one the readers' engine reads")
            }));
        }
        Selector(list)
    }

    pub fn matches(&self, doc: &Document, id: NodeId) -> bool {
        doc.is_element(id) && self.0.iter().any(|complex| complex.matches(doc, id))
    }
}

/// Splits on commas outside quotes and brackets.
fn split_list(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut depth, mut quote, mut from) = (0, None, 0);
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '[') => depth += 1,
            (None, ']') => depth -= 1,
            (None, ',') if depth == 0 => {
                parts.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[from..]);
    parts
}

fn parse_complex(text: &str) -> Option<Complex> {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let mut steps: Vec<Compound> = Vec::new();
    // joins[i] joins steps[i] to steps[i + 1].
    let mut joins: Vec<Combinator> = Vec::new();
    let mut pending = None;
    loop {
        while at < chars.len() && chars[at].is_whitespace() {
            at += 1;
        }
        if at >= chars.len() {
            break;
        }
        if chars[at] == '>' {
            pending = Some(Combinator::Child);
            at += 1;
            continue;
        }
        let compound = parse_compound(&chars, &mut at)?;
        if !steps.is_empty() {
            joins.push(pending.take().unwrap_or(Combinator::Descendant));
        }
        pending = None;
        steps.push(compound);
    }
    let subject = steps.pop()?;
    let mut up = Vec::new();
    while let Some(step) = steps.pop() {
        up.push((joins[steps.len()], step));
    }
    Some(Complex { subject, up })
}

fn parse_compound(chars: &[char], at: &mut usize) -> Option<Compound> {
    let mut compound = Compound::default();
    let ident = |at: &mut usize| {
        let start = *at;
        while *at < chars.len() && is_ident(chars[*at]) {
            *at += 1;
        }
        (start < *at).then(|| chars[start..*at].iter().collect::<String>())
    };
    if *at < chars.len() && chars[*at] == '*' {
        *at += 1;
    } else if *at < chars.len() && is_ident(chars[*at]) {
        compound.tag = Some(ident(at)?.to_ascii_lowercase());
    }
    while *at < chars.len() {
        match chars[*at] {
            '.' => {
                *at += 1;
                let class = ident(at)?;
                compound.attrs.push(Attr {
                    name: "class".into(),
                    op: Op::Word,
                    value: class,
                });
            }
            '#' => {
                *at += 1;
                let id = ident(at)?;
                compound.attrs.push(Attr {
                    name: "id".into(),
                    op: Op::Equals,
                    value: id,
                });
            }
            '[' => {
                *at += 1;
                let name = ident(at)?.to_ascii_lowercase();
                let op = match chars.get(*at)? {
                    ']' => Op::Exists,
                    '=' => Op::Equals,
                    '^' => Op::Prefix,
                    '$' => Op::Suffix,
                    '*' => Op::Contains,
                    '~' => Op::Word,
                    _ => return None,
                };
                let mut value = String::new();
                if op != Op::Exists {
                    *at += if op == Op::Equals { 1 } else { 2 };
                    match chars.get(*at)? {
                        q @ ('"' | '\'') => {
                            let q = *q;
                            *at += 1;
                            while *at < chars.len() && chars[*at] != q {
                                value.push(chars[*at]);
                                *at += 1;
                            }
                            *at += 1;
                        }
                        _ => value = ident(at)?,
                    }
                }
                if chars.get(*at) != Some(&']') {
                    return None;
                }
                *at += 1;
                compound.attrs.push(Attr { name, op, value });
            }
            c if c.is_whitespace() || c == '>' => break,
            _ => return None,
        }
    }
    Some(compound)
}

/// Attributes whose values HTML compares in any case (css-select's list, the ones a reader might meet).
fn case_insensitive(name: &str) -> bool {
    matches!(
        name,
        "type" | "checked" | "disabled" | "selected" | "readonly" | "multiple" | "method" | "lang"
    )
}

impl Compound {
    fn matches(&self, doc: &Document, id: NodeId) -> bool {
        let Some(name) = doc.tag(id) else {
            return false;
        };
        if self.tag.as_deref().is_some_and(|tag| tag != name) {
            return false;
        }
        self.attrs.iter().all(|attr| {
            let Some(actual) = doc.attr(id, &attr.name) else {
                return false;
            };
            let fold = case_insensitive(&attr.name);
            let (actual, value) = if fold {
                (actual.to_lowercase(), attr.value.to_lowercase())
            } else {
                (actual.to_string(), attr.value.clone())
            };
            match attr.op {
                Op::Exists => true,
                Op::Equals => actual == value,
                // css-select: an empty value matches nothing for these.
                Op::Prefix => !value.is_empty() && actual.starts_with(&value),
                Op::Suffix => !value.is_empty() && actual.ends_with(&value),
                Op::Contains => !value.is_empty() && actual.contains(&value),
                Op::Word => {
                    !value.is_empty()
                        && !value.contains(char::is_whitespace)
                        && actual.split(is_html_space).any(|word| word == value)
                }
            }
        })
    }
}

fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}')
}

impl Complex {
    fn matches(&self, doc: &Document, id: NodeId) -> bool {
        self.subject.matches(doc, id) && Self::up_from(doc, id, &self.up)
    }

    /// Whether the steps above `id` hold, backtracking over descendant combinators.
    fn up_from(doc: &Document, id: NodeId, up: &[(Combinator, Compound)]) -> bool {
        let Some(((join, step), rest)) = up.split_first() else {
            return true;
        };
        let mut parent = doc.parent_element(id);
        while let Some(at) = parent {
            if step.matches(doc, at) && Self::up_from(doc, at, rest) {
                return true;
            }
            if *join == Combinator::Child {
                return false;
            }
            parent = doc.parent_element(at);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_selectors_the_readers_use() {
        let list = Selector::parse("li.active > a[href^=\"/pub/locale/\"]");
        assert_eq!(list.0.len(), 1);
        assert_eq!(list.0[0].up.len(), 1);
        assert_eq!(list.0[0].up[0].0, Combinator::Child);
        let list = Selector::parse("form[action*=\"/registrasi/rencanastudi/\"] .panel");
        assert_eq!(list.0[0].up[0].0, Combinator::Descendant);
        let list = Selector::parse("button, a, input[type=submit], input[type=button]");
        assert_eq!(list.0.len(), 4);
        let list = Selector::parse(".page-header h1 small");
        assert_eq!(list.0[0].up.len(), 2);
        assert_eq!(list.0[0].up[0].1.tag.as_deref(), Some("h1"));
        Selector::parse("a[data-url*='/pertemuan/']");
        Selector::parse("[disabled], .disabled, [aria-disabled=true]");
        Selector::parse(".tab-pane#wajib");
        Selector::parse("div[title] > span.text-muted");
    }
}
