//! A Task's instructions as a reader sees their words (`instructions-text.ts`), so two copies are compared
//! by what they say rather than by their markup: blocks keep their line breaks and list items their bullets
//! or numbers; links keep their address and pictures stand in by name; scripts and styles are dropped.

use super::dom::{Dom, Id, Kind, decode_uri_component};
use super::shared::normal_text;
use edunex_core::digest::sha256_hex;

const BLOCKS: [&str; 24] = [
    "p",
    "div",
    "section",
    "article",
    "header",
    "footer",
    "blockquote",
    "pre",
    "figure",
    "figcaption",
    "table",
    "tr",
    "ul",
    "ol",
    "dl",
    "dt",
    "dd",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
];
const DROP: [&str; 4] = ["script", "style", "template", "noscript"];

/// A link's file name as a reader sees it; a stray "%" leaves it as written.
fn file_name(src: &str) -> String {
    let path = src.split(['?', '#']).next().unwrap_or("");
    let name = path.rsplit('/').next().unwrap_or("");
    decode_uri_component(name).unwrap_or_else(|| name.to_string())
}

/// A picture's stand-in: its alt text or file name, and where it comes from (an inline one by a short hash).
fn picture(dom: &Dom, element: Id) -> String {
    let src = dom.attr(element, "src").unwrap_or("");
    let inline = src.starts_with("data:");
    let alt = crate::html::js_trim(dom.attr(element, "alt").unwrap_or(""));
    let name = if !alt.is_empty() {
        alt.to_string()
    } else if inline {
        String::new()
    } else {
        file_name(src)
    };
    let from = if inline {
        format!("data:{}", &sha256_hex(src)[..12])
    } else {
        src.to_string()
    };
    let mut out = if name.is_empty() {
        "[gambar]".to_string()
    } else {
        format!("[gambar: {name}]")
    };
    if !from.is_empty() {
        out.push_str(&format!(" ({from})"));
    }
    out
}

/// `text.replace(/\s+/g, " ")`.
fn spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = false;
    for c in text.chars() {
        if crate::html::is_js_space(c) {
            if !run {
                out.push(' ');
            }
            run = true;
        } else {
            run = false;
            out.push(c);
        }
    }
    out
}

struct List {
    ordered: bool,
    n: usize,
}

struct Walk<'d> {
    dom: &'d Dom,
    out: Vec<String>,
}

impl Walk<'_> {
    /// A new line, but not straight after a list item's mark.
    fn line(&mut self) {
        let Some(last) = self.out.last() else { return };
        let mark = last == "• "
            || last
                .strip_suffix(". ")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if last != "\n" && !mark {
            self.out.push("\n".into());
        }
    }

    fn walk(&mut self, nodes: &[Id], mut list: Option<&mut List>) {
        for &node in nodes {
            let element = match self.dom.kind(node) {
                Kind::Text(text) => {
                    self.out.push(spaced(text));
                    continue;
                }
                Kind::Element { .. } => node,
                _ => continue,
            };
            let tag = self.dom.name(element).unwrap_or("").to_lowercase();
            let children = self.dom.contents(element).to_vec();
            match tag.as_str() {
                "br" => self.out.push("\n".into()),
                "img" => self.out.push(picture(self.dom, element)),
                "li" => {
                    self.line();
                    let mark = match list.as_deref_mut() {
                        Some(list) => {
                            list.n += 1;
                            if list.ordered {
                                format!("{}. ", list.n)
                            } else {
                                "• ".into()
                            }
                        }
                        None => "• ".into(),
                    };
                    self.out.push(mark);
                    self.walk(&children, None);
                    self.line();
                }
                "ul" | "ol" => {
                    self.line();
                    let mut inner = List {
                        ordered: tag == "ol",
                        n: 0,
                    };
                    self.walk(&children, Some(&mut inner));
                    self.line();
                }
                "a" => {
                    self.walk(&children, list.as_deref_mut());
                    let href = crate::html::js_trim(self.dom.attr(element, "href").unwrap_or(""));
                    if !href.is_empty() && !self.dom.text(element).contains(href) {
                        self.out.push(format!(" ({href})"));
                    }
                }
                "td" | "th" => {
                    self.walk(&children, list.as_deref_mut());
                    self.out.push(" ".into());
                }
                _ => {
                    let block = BLOCKS.contains(&tag.as_str());
                    if block {
                        self.line();
                    }
                    self.walk(&children, list.as_deref_mut());
                    if block {
                        self.line();
                    }
                }
            }
        }
    }
}

/// `instructionsText`.
pub fn instructions_text(html: &str) -> String {
    if crate::html::js_trim(html).is_empty() {
        return String::new();
    }
    let mut dom = Dom::parse(html);
    for id in dom.descendants(Dom::ROOT, &|name| DROP.contains(&name)) {
        dom.detach(id);
    }
    let mut walk = Walk {
        dom: &dom,
        out: Vec::new(),
    };
    let top = dom.contents(Dom::ROOT).to_vec();
    walk.walk(&top, None);
    normal_text(&walk.out.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_lines_marks_links_and_pictures() {
        assert_eq!(
            instructions_text(
                "<p>Kerjakan:</p><ol><li><p>Satu</p></li><li>Dua</li></ol><ul><li>x</li></ul>"
            ),
            "Kerjakan:\n1. Satu\n2. Dua\n• x"
        );
        assert_eq!(
            instructions_text(
                r#"<p>Lihat <a href="https://x.id/a">di sini</a><img src="https://s/a%20b.png?x=1"><img alt=" Foto " src="data:image/png;base64,AAA"></p>"#
            ),
            format!(
                "Lihat di sini (https://x.id/a)[gambar: a b.png] (https://s/a%20b.png?x=1)[gambar: Foto] (data:{})",
                &sha256_hex("data:image/png;base64,AAA")[..12]
            )
        );
        assert_eq!(instructions_text("<p>a<script>x</script>b</p>"), "ab");
        assert_eq!(
            instructions_text(r#"<img src="https://s/100%.png">"#),
            "[gambar: 100%.png] (https://s/100%.png)"
        );
        assert_eq!(instructions_text("  "), "");
    }
}
