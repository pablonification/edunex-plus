//! The Student's written answer, cleaned before it goes to Edunex (`answer-html.ts`): only the plain
//! formatting Edunex's own editor (CKEditor) writes for an answer, and no attribute but a link's address.
//! Edunex shows answers to lecturers as they are, without cleaning them, so nothing else is sent.

use super::dom::Dom;
use edunex_core::course_materials::html_text;

const KEEP: [&str; 16] = [
    "p",
    "br",
    "strong",
    "em",
    "u",
    "s",
    "a",
    "ul",
    "ol",
    "li",
    "blockquote",
    "h2",
    "h3",
    "h4",
    "code",
    "pre",
];
/// Gone with what's inside: none of it is text the Student wrote.
const DROP: [&str; 18] = [
    "script", "style", "template", "noscript", "iframe", "object", "embed", "svg", "math", "img",
    "picture", "video", "audio", "canvas", "input", "button", "select", "textarea",
];
/// Blocks Edunex's editor doesn't write: one holding only text becomes a paragraph.
const BLOCK: [&str; 22] = [
    "div",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "aside",
    "nav",
    "address",
    "figure",
    "figcaption",
    "table",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "td",
    "th",
    "dl",
    "dt",
    "dd",
    "center",
];
const HOLDS_BLOCKS: [&str; 8] = ["p", "ul", "ol", "blockquote", "h2", "h3", "h4", "pre"];

/// The same formatting under another name.
fn same(tag: &str) -> &str {
    match tag {
        "b" => "strong",
        "i" => "em",
        "strike" | "del" => "s",
        "h1" => "h2",
        "h5" | "h6" => "h4",
        other => other,
    }
}

fn is_link(href: &str) -> bool {
    let lower = href.get(..8).unwrap_or(href).to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
}

/// `cleanAnswer`.
pub fn clean_answer(html: &str) -> String {
    let mut dom = Dom::parse(html);
    for id in dom.descendants(Dom::ROOT, &|name| DROP.contains(&name)) {
        dom.detach(id);
    }
    // Innermost first, so unwrapping an element never skips its children.
    let elements = dom.descendants(Dom::ROOT, &|_| true);
    for &element in elements.iter().rev() {
        let lower = dom.name(element).unwrap_or("").to_lowercase();
        let tag = same(&lower).to_string();
        let href = if tag == "a" {
            crate::html::js_trim(dom.attr(element, "href").unwrap_or("")).to_string()
        } else {
            String::new()
        };
        if BLOCK.contains(&tag.as_str())
            && dom
                .descendants(element, &|name| HOLDS_BLOCKS.contains(&name))
                .is_empty()
        {
            let contents = dom.contents(element).to_vec();
            let paragraph = dom.wrap("p", contents);
            dom.replace_with(element, vec![paragraph]);
            continue;
        }
        if !KEEP.contains(&tag.as_str()) || (tag == "a" && !is_link(&href)) {
            let contents = dom.contents(element).to_vec();
            dom.replace_with(element, contents);
            continue;
        }
        dom.set_name(element, &tag);
        dom.set_attrs(
            element,
            if tag == "a" {
                vec![("href".to_string(), href)]
            } else {
                Vec::new()
            },
        );
    }
    // A list item holding one paragraph is written without it, as CKEditor writes lists.
    for item in dom.descendants(Dom::ROOT, &|name| name == "li") {
        let only = dom.element_children(item);
        if only.len() == 1 && dom.name(only[0]) == Some("p") && dom.contents(item).len() == 1 {
            let contents = dom.contents(only[0]).to_vec();
            dom.replace_with(only[0], contents);
        }
    }
    // Empty paragraphs are only spacing; Edunex's reader drops them too.
    for paragraph in dom.descendants(Dom::ROOT, &|name| name == "p") {
        let text = dom.text(paragraph);
        let breaks = dom.descendants(paragraph, &|name| name == "br").len();
        if crate::html::js_trim(&text).is_empty() && breaks == dom.element_children(paragraph).len()
        {
            dom.detach(paragraph);
        }
    }
    crate::html::js_trim(&dom.html()).to_string()
}

/// `answerWords`: the words of an answer, without its formatting (what Edunex requires before it saves one).
pub fn answer_words(html: &str) -> String {
    html_text(html)
}

#[cfg(test)]
mod tests {
    use super::*;

    // test/engine/answer-html.test.ts
    #[test]
    fn keeps_plain_formatting_as_edunexs_editor_writes_it() {
        let same = "<p>Berikut <strong>Bab II</strong>, <em>lihat</em> <u>lampiran</u> <s>lama</s>.</p><blockquote><p>Kutipan</p></blockquote>";
        assert_eq!(clean_answer(same), same);
        assert_eq!(
            clean_answer(
                "<ul><li><p>satu</p></li><li><p>dua</p></li></ul><ol><li><p>a</p><p>b</p></li></ol>"
            ),
            "<ul><li>satu</li><li>dua</li></ul><ol><li><p>a</p><p>b</p></li></ol>"
        );
        assert_eq!(
            clean_answer("<p><b>tebal</b> <i>miring</i></p><h1>Judul</h1>"),
            "<p><strong>tebal</strong> <em>miring</em></p><h2>Judul</h2>"
        );
    }

    #[test]
    fn drops_what_could_run_or_hide() {
        assert_eq!(
            clean_answer(
                r#"<p onclick="x()" style="color:red" class="a">Teks<script>alert(1)</script><img src="https://a/b.png" onerror="x()"><iframe src="https://evil"></iframe></p>"#
            ),
            "<p>Teks</p>"
        );
        assert_eq!(
            clean_answer(
                r#"<p><a href="https://drive.google.com/x" target="_blank" rel="noopener">tautan</a> <a href="javascript:alert(1)">jahat</a></p>"#
            ),
            r#"<p><a href="https://drive.google.com/x">tautan</a> jahat</p>"#
        );
        assert_eq!(
            clean_answer(
                r#"<div><span style="font-size:20px">Dari Word</span></div><table><tr><td>sel</td></tr></table>"#
            ),
            "<p>Dari Word</p><p>sel</p>"
        );
    }

    #[test]
    fn empty_paragraphs_are_only_spacing() {
        assert_eq!(
            clean_answer("<p></p><p>Isi</p><p>&nbsp;</p><p><br></p>"),
            "<p>Isi</p>"
        );
        assert_eq!(clean_answer("<p></p>"), "");
        assert_eq!(answer_words("<p>&nbsp;</p><p><br></p>"), "");
        assert_eq!(
            answer_words("<p>Lihat <strong>lampiran</strong></p>"),
            "Lihat lampiran"
        );
    }
}
