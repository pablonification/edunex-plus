//! What `src/core/course-materials.ts` gives more than one reader: the words of a lecturer's HTML
//! (`htmlText`), which Edunex's Task edits and the alerts' announced meetings both read.

use crate::js::{collapse_spaces, trim};
use regex::Regex;
use std::sync::LazyLock;

/// The text of a lecturer's HTML, roughly (`htmlText`): its markup gone, its spaces collapsed.
pub fn html_text(html: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    static NBSP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&nbsp;|&#160;").unwrap());
    static AMP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&amp;").unwrap());
    static LT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&lt;").unwrap());
    static GT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&gt;").unwrap());
    static QUOT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&quot;").unwrap());
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#([0-9]+);").unwrap());
    let text = without_scripts(html);
    let text = TAG.replace_all(&text, " ");
    let text = NBSP.replace_all(&text, " ");
    let text = AMP.replace_all(&text, "&");
    let text = LT.replace_all(&text, "<");
    let text = GT.replace_all(&text, ">");
    let text = QUOT.replace_all(&text, "\"");
    let text = CODE.replace_all(&text, |c: &regex::Captures| {
        let n: f64 = c[1].parse().unwrap_or(f64::INFINITY);
        match (n > 0.0 && n <= 0x10ffff as f64)
            .then(|| char::from_u32(n as u32))
            .flatten()
        {
            Some(ch) => ch.to_string(),
            // A lone surrogate: JS keeps it as one unit; the nearest Rust text is the replacement character.
            None if n > 0.0 && n <= 0x10ffff as f64 => "\u{fffd}".to_string(),
            None => " ".to_string(),
        }
    });
    trim(&collapse_spaces(&text)).to_string()
}

/// `html.replace(/<(script|style)\b[\s\S]*?<\/\1>/gi, " ")`, with the backreference by hand.
fn without_scripts(html: &str) -> String {
    static OPEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)<(script|style)(?-u:\b)").unwrap());
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    while let Some(open) = OPEN.captures_at(html, at) {
        let whole = open.get(0).unwrap();
        let name = open[1].to_string();
        // The closing tag as written: the backreference matches the name in any case under /i.
        let lower = html[whole.end()..].to_ascii_lowercase();
        let close = format!("</{}>", name.to_ascii_lowercase());
        match lower.find(&close) {
            Some(rel) => {
                out.push_str(&html[at..whole.start()]);
                out.push(' ');
                at = whole.end() + rel + close.len();
            }
            None => {
                // No end: the regex tries the next "<script" further on.
                out.push_str(&html[at..whole.end()]);
                at = whole.end();
            }
        }
    }
    out.push_str(&html[at..]);
    out
}
