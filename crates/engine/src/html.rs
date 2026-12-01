//! Reading the services' server-rendered pages (SIX's): a page's tree, built as htmlparser2 builds it for
//! cheerio/slim in the TypeScript engine ([`parse`]: lenient, no HTML5 fix-ups such as an implied `<tbody>`),
//! and the few ways the readers look into it: CSS selectors ([`select`]), text, attributes, parents.
//!
//! Hand-rolled rather than a crate: `scraper` (html5ever) builds HTML5's tree, which differs from
//! htmlparser2's on SIX's loose markup (tables gain a `<tbody>`, so `table > tr` and row counts change), and
//! `tl` closes no tags implicitly. This is htmlparser2's own state machine, so the same page reads the same
//! tree on both engines (see `tests/six_parity.rs`), and it's quick: nodes in one arena, in document order.

mod entities;
mod parse;
pub mod select;

pub use select::Selector;

/// A node's place in its [`Document`]; ids follow document order.
pub type NodeId = usize;

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Document,
    Element {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Text(String),
    Comment(String),
    /// A `<!DOCTYPE …>` or `<?…>`: no text.
    Other,
}

#[derive(Debug, Clone)]
pub struct NodeData {
    pub data: Data,
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
}

/// A parsed page.
#[derive(Debug, Clone)]
pub struct Document {
    nodes: Vec<NodeData>,
    /// One past each node's last descendant: its subtree is `id + 1 .. ends[id]`.
    ends: Vec<NodeId>,
}

/// The page's tree, as htmlparser2 builds it (cheerio/slim's `load`).
pub fn parse(html: &str) -> Document {
    parse::parse(html)
}

/// Whitespace as JavaScript's `\s` (and `trim`) knows it.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `text.replace(/\s+/g, " ").trim()`: SIX's templates indent heavily, so text is compared collapsed.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if is_js_space(c) {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        }
    }
    out
}

/// JavaScript's `trim()`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

impl Document {
    fn new(nodes: Vec<NodeData>) -> Self {
        let mut ends = vec![0; nodes.len()];
        for id in (0..nodes.len()).rev() {
            ends[id] = nodes[id].children.last().map_or(id + 1, |&last| ends[last]);
        }
        Self { nodes, ends }
    }

    /// The whole page, as `$` in cheerio.
    pub fn root(&self) -> Nodes<'_> {
        Nodes {
            doc: self,
            ids: vec![0],
        }
    }

    pub fn node(&self, id: NodeId) -> Node<'_> {
        Node { doc: self, id }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub fn data(&self, id: NodeId) -> &Data {
        &self.nodes[id].data
    }

    fn is_element(&self, id: NodeId) -> bool {
        matches!(self.nodes[id].data, Data::Element { .. })
    }

    fn tag(&self, id: NodeId) -> Option<&str> {
        match &self.nodes[id].data {
            Data::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    fn attr(&self, id: NodeId, name: &str) -> Option<&str> {
        match &self.nodes[id].data {
            Data::Element { attrs, .. } => attrs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str()),
            _ => None,
        }
    }

    fn parent_element(&self, id: NodeId) -> Option<NodeId> {
        self.nodes[id].parent.filter(|&p| self.is_element(p))
    }

    /// domutils' `textContent`: every text under `id`, comments left out.
    fn text_into(&self, id: NodeId, out: &mut String) {
        for node in &self.nodes[id..self.ends[id]] {
            if let Data::Text(text) = &node.data {
                out.push_str(text);
            }
        }
    }
}

/// One node: what a reader holds of a page (a cell, a row, a table).
#[derive(Clone, Copy)]
pub struct Node<'d> {
    doc: &'d Document,
    id: NodeId,
}

impl std::fmt::Debug for Node<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{}#{}>", self.tag(), self.id)
    }
}

impl PartialEq for Node<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.doc, other.doc) && self.id == other.id
    }
}

impl<'d> Node<'d> {
    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn doc(&self) -> &'d Document {
        self.doc
    }

    /// Its tag name, lower case; "" for anything but an element.
    pub fn tag(&self) -> &'d str {
        self.doc.tag(self.id).unwrap_or("")
    }

    pub fn is_element(&self) -> bool {
        self.doc.is_element(self.id)
    }

    pub fn attr(&self, name: &str) -> Option<&'d str> {
        self.doc.attr(self.id, name)
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.attr("class").is_some_and(|value| {
            value
                .split(|c: char| c.is_ascii_whitespace())
                .any(|word| word == class)
        })
    }

    /// cheerio's `.text()`.
    pub fn text(&self) -> String {
        let mut out = String::new();
        self.doc.text_into(self.id, &mut out);
        out
    }

    /// `clean(text())` in one pass, with no copy of the raw text.
    pub fn clean_text(&self) -> String {
        let mut out = String::new();
        let mut space = false;
        for node in &self.doc.nodes[self.id..self.doc.ends[self.id]] {
            let Data::Text(text) = &node.data else {
                continue;
            };
            for c in text.chars() {
                if is_js_space(c) {
                    space = true;
                } else {
                    if space && !out.is_empty() {
                        out.push(' ');
                    }
                    space = false;
                    out.push(c);
                }
            }
        }
        out
    }

    /// Its text without the text of child elements: cheerio's `clone().children().remove().end().text()`.
    pub fn own_text(&self) -> String {
        let mut out = String::new();
        for &child in &self.doc.nodes[self.id].children {
            if let Data::Text(text) = &self.doc.nodes[child].data {
                out.push_str(text);
            }
        }
        out
    }

    /// Its text leaving out what's inside elements matching `skip` (a nested table, say).
    pub fn text_without(&self, skip: &str) -> String {
        let skip = Selector::cached(skip);
        let mut out = String::new();
        let mut at = self.id + 1;
        while at < self.doc.ends[self.id] {
            if skip.matches(self.doc, at) {
                at = self.doc.ends[at];
                continue;
            }
            if let Data::Text(text) = &self.doc.nodes[at].data {
                out.push_str(text);
            }
            at += 1;
        }
        out
    }

    pub fn parent(&self) -> Option<Node<'d>> {
        self.doc.nodes[self.id]
            .parent
            .filter(|&p| p != 0 || self.doc.is_element(p))
            .map(|id| self.doc.node(id))
    }

    /// The element children (cheerio's `.children()`), in order.
    pub fn children(&self) -> Vec<Node<'d>> {
        self.doc.nodes[self.id]
            .children
            .iter()
            .filter(|&&id| self.doc.is_element(id))
            .map(|&id| self.doc.node(id))
            .collect()
    }

    /// Every child node, text too.
    pub fn child_nodes(&self) -> impl Iterator<Item = Node<'d>> + 'd {
        let doc = self.doc;
        doc.nodes[self.id]
            .children
            .iter()
            .map(move |&id| doc.node(id))
    }

    /// The element children matching `selector` (cheerio's `.children("th, td")`).
    pub fn children_matching(&self, selector: &str) -> Vec<Node<'d>> {
        let selector = Selector::cached(selector);
        self.children()
            .into_iter()
            .filter(|child| selector.matches(self.doc, child.id))
            .collect()
    }

    /// The descendants matching `selector`, in document order.
    pub fn find(&self, selector: &str) -> Nodes<'d> {
        Nodes {
            doc: self.doc,
            ids: vec![self.id],
        }
        .find(selector)
    }

    pub fn is(&self, selector: &str) -> bool {
        Selector::cached(selector).matches(self.doc, self.id)
    }

    /// The descendant elements named `tag` whose nearest `skip` ancestor is this node, not one inside it
    /// (a table's rows, not the rows of tables in its cells): `find(tag)` filtered by
    /// `closest(skip) == self`, in one walk that steps over each inner `skip` whole.
    pub fn find_tag_outside(&self, tag: &str, skip: &str) -> Vec<Node<'d>> {
        let mut out = Vec::new();
        let (mut id, end) = (self.id + 1, self.doc.ends[self.id]);
        while id < end {
            match self.doc.tag(id) {
                Some(name) if name == skip => {
                    id = self.doc.ends[id];
                    continue;
                }
                Some(name) if name == tag => out.push(self.doc.node(id)),
                _ => {}
            }
            id += 1;
        }
        out
    }

    /// This node or its nearest ancestor matching `selector`.
    pub fn closest(&self, selector: &str) -> Option<Node<'d>> {
        let selector = Selector::cached(selector);
        let mut at = Some(self.id);
        while let Some(id) = at {
            if selector.matches(self.doc, id) {
                return Some(self.doc.node(id));
            }
            at = self.doc.nodes[id].parent;
        }
        None
    }

    /// As a selection of one.
    pub fn nodes(&self) -> Nodes<'d> {
        Nodes {
            doc: self.doc,
            ids: vec![self.id],
        }
    }
}

/// A selection, as a cheerio object: nodes in document order, none twice.
#[derive(Clone)]
pub struct Nodes<'d> {
    doc: &'d Document,
    ids: Vec<NodeId>,
}

impl std::fmt::Debug for Nodes<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl<'d> Nodes<'d> {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = Node<'d>> + '_ {
        self.ids.iter().map(|&id| self.doc.node(id))
    }

    pub fn to_vec(&self) -> Vec<Node<'d>> {
        self.iter().collect()
    }

    pub fn first(&self) -> Option<Node<'d>> {
        self.ids.first().map(|&id| self.doc.node(id))
    }

    pub fn last(&self) -> Option<Node<'d>> {
        self.ids.last().map(|&id| self.doc.node(id))
    }

    pub fn get(&self, index: usize) -> Option<Node<'d>> {
        self.ids.get(index).map(|&id| self.doc.node(id))
    }

    /// Every descendant of the selection matching `selector`, in document order.
    pub fn find(&self, selector: &str) -> Nodes<'d> {
        let selector = Selector::cached(selector);
        let mut ids = Vec::new();
        let mut done = 0;
        for &from in &self.ids {
            // Selections are in document order, so a later context inside an earlier one is already covered.
            let start = (from + 1).max(done);
            let end = self.doc.ends[from];
            for id in start..end {
                if selector.matches(self.doc, id) {
                    ids.push(id);
                }
            }
            done = done.max(end);
        }
        Nodes { doc: self.doc, ids }
    }

    pub fn filter(&self, keep: impl Fn(Node<'d>) -> bool) -> Nodes<'d> {
        Nodes {
            doc: self.doc,
            ids: self
                .ids
                .iter()
                .copied()
                .filter(|&id| keep(self.doc.node(id)))
                .collect(),
        }
    }

    pub fn filter_matching(&self, selector: &str) -> Nodes<'d> {
        let selector = Selector::cached(selector);
        self.filter(|node| selector.matches(self.doc, node.id))
    }

    /// cheerio's `.text()`: every node's text, one after another.
    pub fn text(&self) -> String {
        let mut out = String::new();
        for &id in &self.ids {
            self.doc.text_into(id, &mut out);
        }
        out
    }

    /// The first node's attribute.
    pub fn attr(&self, name: &str) -> Option<&'d str> {
        self.first().and_then(|node| node.attr(name))
    }

    /// Whether any node matches.
    pub fn is(&self, selector: &str) -> bool {
        let selector = Selector::cached(selector);
        self.ids.iter().any(|&id| selector.matches(self.doc, id))
    }

    pub fn has_class(&self, class: &str) -> bool {
        self.iter().any(|node| node.has_class(class))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_whitespace_as_javascript_does() {
        assert_eq!(clean("  a \u{a0}\n b\t"), "a b");
        assert_eq!(clean(""), "");
        assert_eq!(js_trim("\u{feff} x \u{3000}"), "x");
    }

    #[test]
    fn finds_in_document_order_once() {
        let doc = parse("<div id=a><div id=b><p>1</p></div><p>2</p></div><p>3</p>");
        let divs = doc.root().find("div");
        assert_eq!(divs.len(), 2);
        assert_eq!(divs.find("p").text(), "123".get(0..2).unwrap());
        assert_eq!(doc.root().find("div > p").text(), "12");
        assert_eq!(doc.root().find("#b p").text(), "1");
        let p = doc.root().find("p").first().unwrap();
        assert_eq!(p.closest("div").and_then(|d| d.attr("id")), Some("b"));
        assert_eq!(p.parent().unwrap().attr("id"), Some("b"));
    }
}
