//! A lecturer's HTML (instructions, a note, a comment) as plain blocks the window can draw: paragraphs and
//! list items, in order (`LecturerHtml` renders Edunex's HTML; the native window draws its text). Bold, links
//! and pictures aren't drawn yet: their words are kept.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Para(String),
    /// A list item: its marker ("1.", "•") and words.
    Item(String, String),
}

#[cfg(test)]
impl Block {
    pub fn text(&self) -> &str {
        match self {
            Block::Para(t) | Block::Item(_, t) => t,
        }
    }
}

fn decode(text: &str) -> String {
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#(\d+);").unwrap());
    static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\r\n\u{a0}]+").unwrap());
    let text = text
        .replace("&nbsp;", " ")
        .replace("&#160;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&");
    let text = CODE.replace_all(&text, |c: &regex::Captures| {
        c[1].parse::<u32>()
            .ok()
            .and_then(char::from_u32)
            .map_or(" ".to_string(), String::from)
    });
    SPACE.replace_all(&text, " ").trim().to_string()
}

/// The blocks of Edunex's HTML: each `<p>`, `<li>` (numbered inside `<ol>`), heading or `<br>`-separated
/// line is one block; empty ones drop out.
pub fn blocks(html: &str) -> Vec<Block> {
    static TOKEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<(/?)([a-z0-9]+)[^>]*>|([^<]+)").unwrap());
    static SKIP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<(script|style)\b.*?</(script|style)>").unwrap());
    let html = SKIP.replace_all(html, " ");
    let mut out = Vec::new();
    let mut text = String::new();
    // The open lists: Some(n) an ordered one at item n, None a bulleted one.
    let mut lists: Vec<Option<usize>> = Vec::new();
    let mut marker: Option<String> = None;
    let flush = |text: &mut String, marker: &mut Option<String>, out: &mut Vec<Block>| {
        let words = decode(text);
        text.clear();
        if words.is_empty() {
            return;
        }
        out.push(match marker.take() {
            Some(m) => Block::Item(m, words),
            None => Block::Para(words),
        });
    };
    for c in TOKEN.captures_iter(&html) {
        if let Some(words) = c.get(3) {
            text.push_str(words.as_str());
            continue;
        }
        let closing = &c[1] == "/";
        let tag = c[2].to_ascii_lowercase();
        match (tag.as_str(), closing) {
            ("ol", false) => {
                flush(&mut text, &mut marker, &mut out);
                lists.push(Some(0));
            }
            ("ul", false) => {
                flush(&mut text, &mut marker, &mut out);
                lists.push(None);
            }
            ("ol" | "ul", true) => {
                flush(&mut text, &mut marker, &mut out);
                lists.pop();
            }
            ("li", false) => {
                flush(&mut text, &mut marker, &mut out);
                marker = Some(match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{n}.")
                    }
                    _ => "•".to_string(),
                });
            }
            ("br", _) => {
                // A line break inside a list item stays in the item.
                if marker.is_some() {
                    text.push(' ');
                } else {
                    flush(&mut text, &mut marker, &mut out);
                }
            }
            (
                "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "blockquote" | "tr",
                _,
            ) => {
                // A paragraph inside a list item is that item's words.
                if marker.is_some() && tag != "li" {
                    text.push(' ');
                } else {
                    flush(&mut text, &mut marker, &mut out);
                }
            }
            _ => {}
        }
    }
    flush(&mut text, &mut marker, &mut out);
    out
}

/// Whether the HTML says anything in words (`plainText(...)` non-empty).
pub fn has_words(html: &str) -> bool {
    !blocks(html).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_and_numbered_items_in_order() {
        let html = "<p>Kerjakan Bab II dari template proposal TA.</p><p>Ketentuan Pengumpulan:</p><ol><li>File diunggah dengan format .pdf dan sertakan juga link drive file.</li><li>Penamaan file ‘NIM Nama - Tugas 02.pdf’.</li></ol>";
        assert_eq!(
            blocks(html),
            [
                Block::Para("Kerjakan Bab II dari template proposal TA.".into()),
                Block::Para("Ketentuan Pengumpulan:".into()),
                Block::Item(
                    "1.".into(),
                    "File diunggah dengan format .pdf dan sertakan juga link drive file.".into()
                ),
                Block::Item(
                    "2.".into(),
                    "Penamaan file ‘NIM Nama - Tugas 02.pdf’.".into()
                ),
            ]
        );
    }

    #[test]
    fn breaks_bullets_entities_and_empty_paragraphs() {
        let html = "<p>Tugas membuat ringkasan dari:<br>1. Part 2</p><p>&nbsp;</p><ul><li><strong>A</strong> &amp; B</li></ul>";
        assert_eq!(
            blocks(html),
            [
                Block::Para("Tugas membuat ringkasan dari:".into()),
                Block::Para("1. Part 2".into()),
                Block::Item("•".into(), "A & B".into()),
            ]
        );
        assert!(!has_words("<p>&nbsp;</p>"));
    }
}
