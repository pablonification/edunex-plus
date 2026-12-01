//! A small tree that can be changed, for the two places Edunex's source rewrites HTML (`answer-html.ts`,
//! `instructions-text.ts`, which use cheerio's `load(html, null, false)`): built from the engine's own
//! parser (`crate::html`), and written back as parse5's serializer writes it (`&`, `<`, `>` and no-break
//! spaces escaped in text; `&`, `"` and no-break spaces in attributes; void elements without an end tag).
//!
//! cheerio parses these fragments with parse5, the engine's parser is htmlparser2's: they build the same
//! tree for what Edunex's editor and the app's editor write (paragraphs, lists, marks, links, tables, which
//! the rewrites treat alike with or without an implied `<tbody>`). parse5's line endings are kept: CR LF and
//! a lone CR read as LF.

use crate::html::{self, Data};

pub type Id = usize;

#[derive(Debug, Clone)]
pub enum Kind {
    Root,
    Element {
        name: String,
        attrs: Vec<(String, String)>,
    },
    Text(String),
    Comment(String),
}

#[derive(Debug, Clone)]
struct Node {
    kind: Kind,
    parent: Option<Id>,
    children: Vec<Id>,
}

/// A fragment's tree; node 0 is its root.
#[derive(Debug, Clone)]
pub struct Dom {
    nodes: Vec<Node>,
}

const VOID: [&str; 18] = [
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "img", "input",
    "keygen", "link", "meta", "param", "source", "track", "wbr",
];
const RAW_TEXT: [&str; 8] = [
    "style",
    "script",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
    "noscript",
];

impl Dom {
    pub const ROOT: Id = 0;

    /// `load(html, null, false)`.
    pub fn parse(source: &str) -> Dom {
        let source = if source.contains('\r') {
            source.replace("\r\n", "\n").replace('\r', "\n")
        } else {
            source.to_string()
        };
        let doc = html::parse(&source);
        let mut dom = Dom {
            nodes: vec![Node {
                kind: Kind::Root,
                parent: None,
                children: Vec::new(),
            }],
        };
        dom.copy(&doc, 0, Self::ROOT);
        dom
    }

    fn copy(&mut self, doc: &html::Document, from: html::NodeId, to: Id) {
        for child in doc.node(from).child_nodes() {
            let kind = match doc.data(child.id()) {
                Data::Element { name, attrs } => Kind::Element {
                    name: name.clone(),
                    attrs: attrs.clone(),
                },
                Data::Text(text) => Kind::Text(text.clone()),
                Data::Comment(text) => Kind::Comment(text.clone()),
                Data::Other | Data::Document => continue,
            };
            // Adjacent text joins, as parse5 builds it.
            if let Kind::Text(text) = &kind
                && let Some(&last) = self.nodes[to].children.last()
                && let Kind::Text(before) = &mut self.nodes[last].kind
            {
                before.push_str(text);
                continue;
            }
            let id = self.push(kind, Some(to));
            self.nodes[to].children.push(id);
            if matches!(doc.data(child.id()), Data::Element { .. }) {
                self.copy(doc, child.id(), id);
            }
        }
    }

    fn push(&mut self, kind: Kind, parent: Option<Id>) -> Id {
        self.nodes.push(Node {
            kind,
            parent,
            children: Vec::new(),
        });
        self.nodes.len() - 1
    }

    pub fn kind(&self, id: Id) -> &Kind {
        &self.nodes[id].kind
    }

    pub fn name(&self, id: Id) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { name, .. } => Some(name),
            _ => None,
        }
    }

    pub fn attr(&self, id: Id, key: &str) -> Option<&str> {
        match &self.nodes[id].kind {
            Kind::Element { attrs, .. } => attrs
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str()),
            _ => None,
        }
    }

    pub fn set_name(&mut self, id: Id, to: &str) {
        if let Kind::Element { name, .. } = &mut self.nodes[id].kind {
            *name = to.to_string();
        }
    }

    pub fn set_attrs(&mut self, id: Id, to: Vec<(String, String)>) {
        if let Kind::Element { attrs, .. } = &mut self.nodes[id].kind {
            *attrs = to;
        }
    }

    /// Every node under `id`, children first-to-last (`contents()`).
    pub fn contents(&self, id: Id) -> &[Id] {
        &self.nodes[id].children
    }

    /// The element children (`children()`).
    pub fn element_children(&self, id: Id) -> Vec<Id> {
        self.nodes[id]
            .children
            .iter()
            .copied()
            .filter(|&c| matches!(self.nodes[c].kind, Kind::Element { .. }))
            .collect()
    }

    /// The elements under `id`, in document order, matching `keep` (`find`).
    pub fn descendants(&self, id: Id, keep: &dyn Fn(&str) -> bool) -> Vec<Id> {
        let mut out = Vec::new();
        self.walk(id, &mut |dom, node| {
            if let Some(name) = dom.name(node)
                && keep(name)
            {
                out.push(node);
            }
        });
        out
    }

    fn walk(&self, id: Id, visit: &mut dyn FnMut(&Dom, Id)) {
        for &child in &self.nodes[id].children {
            visit(self, child);
            self.walk(child, visit);
        }
    }

    /// domutils' `textContent`: every text under `id`.
    pub fn text(&self, id: Id) -> String {
        let mut out = String::new();
        self.walk(id, &mut |dom, node| {
            if let Kind::Text(text) = &dom.nodes[node].kind {
                out.push_str(text);
            }
        });
        out
    }

    /// Takes `id` out of the tree (`remove()`).
    pub fn detach(&mut self, id: Id) {
        if let Some(parent) = self.nodes[id].parent.take() {
            self.nodes[parent].children.retain(|&c| c != id);
        }
    }

    /// Puts `with` (moved from wherever they are) where `id` is, and takes `id` out (`replaceWith`).
    pub fn replace_with(&mut self, id: Id, with: Vec<Id>) {
        for &node in &with {
            self.detach(node);
        }
        let Some(parent) = self.nodes[id].parent.take() else {
            return;
        };
        let at = self.nodes[parent]
            .children
            .iter()
            .position(|&c| c == id)
            .unwrap_or(0);
        for &node in &with {
            self.nodes[node].parent = Some(parent);
        }
        self.nodes[parent].children.splice(at..=at, with);
    }

    /// A new `<name>` holding `children` (moved), not yet in the tree.
    pub fn wrap(&mut self, name: &str, children: Vec<Id>) -> Id {
        let id = self.push(
            Kind::Element {
                name: name.to_string(),
                attrs: Vec::new(),
            },
            None,
        );
        for &child in &children {
            self.detach(child);
            self.nodes[child].parent = Some(id);
        }
        self.nodes[id].children = children;
        id
    }

    /// Whether `id` is still in the tree.
    pub fn attached(&self, mut id: Id) -> bool {
        while let Some(parent) = self.nodes[id].parent {
            id = parent;
        }
        id == Self::ROOT
    }

    /// The root's contents as parse5 writes them (cheerio's `$.root().html()`).
    pub fn html(&self) -> String {
        let mut out = String::new();
        for &child in &self.nodes[Self::ROOT].children {
            self.write(child, &mut out);
        }
        out
    }

    fn write(&self, id: Id, out: &mut String) {
        match &self.nodes[id].kind {
            Kind::Root => {}
            Kind::Element { name, attrs } => {
                out.push('<');
                out.push_str(name);
                for (key, value) in attrs {
                    out.push(' ');
                    out.push_str(key);
                    out.push_str("=\"");
                    escape(value, true, out);
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&name.as_str()) {
                    return;
                }
                for &child in &self.nodes[id].children {
                    self.write(child, out);
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            Kind::Text(text) => {
                let raw = self.nodes[id]
                    .parent
                    .and_then(|p| self.name(p))
                    .is_some_and(|p| RAW_TEXT.contains(&p));
                if raw {
                    out.push_str(text);
                } else {
                    escape(text, false, out);
                }
            }
            Kind::Comment(text) => {
                out.push_str("<!--");
                out.push_str(text);
                out.push_str("-->");
            }
        }
    }
}

/// entities' `escapeText` / `escapeAttribute`.
fn escape(text: &str, attribute: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attribute => out.push_str("&quot;"),
            '<' if !attribute => out.push_str("&lt;"),
            '>' if !attribute => out.push_str("&gt;"),
            c => out.push(c),
        }
    }
}

/// JavaScript's `decodeURIComponent`, or None where it throws (a stray "%", bytes that aren't UTF-8).
pub fn decode_uri_component(text: &str) -> Option<String> {
    if !text.contains('%') {
        return Some(text.to_string());
    }
    let bytes = text.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    while at < bytes.len() {
        if bytes[at] != b'%' {
            out.push(bytes[at]);
            at += 1;
            continue;
        }
        let (Some(&h), Some(&l)) = (bytes.get(at + 1), bytes.get(at + 2)) else {
            return None;
        };
        out.push(hex(h)? << 4 | hex(l)?);
        at += 3;
    }
    String::from_utf8(out).ok()
}
