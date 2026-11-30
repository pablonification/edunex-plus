//! htmlparser2's `Tokenizer` and `Parser` (v10, HTML mode, entities decoded) with domhandler's tree, ported
//! state for state, so a page reads into the very tree cheerio/slim reads it into: lenient, and with none of
//! HTML5's fix-ups (no implied `<tbody>`, `<html>` or `<body>`, no foster-parenting). Only what htmlparser2
//! does: a few tags close others on opening (`openImpliesClose`), void elements never open, a stray `</p>`
//! or `</br>` opens one, and a closing tag closes everything up to its opening one, or nothing.

use super::entities::ENTITIES;
use super::{Data, Document, NodeData, NodeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Text,
    BeforeTagName,
    InTagName,
    InSelfClosingTag,
    BeforeClosingTagName,
    InClosingTagName,
    AfterClosingTagName,
    BeforeAttributeName,
    InAttributeName,
    AfterAttributeName,
    BeforeAttributeValue,
    InAttributeValueDq,
    InAttributeValueSq,
    InAttributeValueNq,
    BeforeDeclaration,
    InDeclaration,
    InProcessingInstruction,
    BeforeComment,
    CdataSequence,
    InSpecialComment,
    InCommentLike,
    BeforeSpecialS,
    BeforeSpecialT,
    SpecialStartSequence,
    InSpecialTag,
}

const CDATA: &[u8] = b"CDATA[";
const CDATA_END: &[u8] = b"]]>";
const COMMENT_END: &[u8] = b"-->";
const SCRIPT_END: &[u8] = b"</script";
const STYLE_END: &[u8] = b"</style";
const TITLE_END: &[u8] = b"</title";
const TEXTAREA_END: &[u8] = b"</textarea";
const XMP_END: &[u8] = b"</xmp";

fn is_whitespace(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\t' | 0x0c | b'\r')
}

fn is_end_of_tag_section(c: u8) -> bool {
    c == b'/' || c == b'>' || is_whitespace(c)
}

/// Where an entity sits: text (legacy names decode without `;` anywhere), or an attribute (only when no
/// letter, digit or `=` follows).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Legacy,
    Attribute,
}

/// The entity after an `&` at `at` (`at` is just past it): how many bytes it takes, and its text. None
/// when it isn't one (the `&` stays as it is). As `entities`' EntityDecoder over a whole input.
fn decode_entity(input: &[u8], at: usize, mode: Mode) -> Option<(usize, String)> {
    let rest = &input[at..];
    if rest.first() == Some(&b'#') {
        let (hex, digits_from) = match rest.get(1) {
            Some(c) if c | 0x20 == b'x' => (true, 2),
            _ => (false, 1),
        };
        let mut value: u64 = 0;
        let mut end = digits_from;
        while let Some(&c) = rest.get(end) {
            let digit = match c {
                b'0'..=b'9' => u64::from(c - b'0'),
                b'a'..=b'f' | b'A'..=b'F' if hex => u64::from((c | 0x20) - b'a' + 10),
                _ => break,
            };
            value = (value.saturating_mul(if hex { 16 } else { 10 })).saturating_add(digit);
            end += 1;
        }
        if end == digits_from {
            return None;
        }
        if rest.get(end) == Some(&b';') {
            end += 1;
        }
        return Some((end, replace_code_point(value).to_string()));
    }
    // The longest name that starts here: with its `;`, or a legacy one without.
    let longest = rest.len().min(32);
    for len in (1..=longest).rev() {
        let Ok(name) = std::str::from_utf8(&rest[..len]) else {
            continue;
        };
        let Ok(found) = ENTITIES.binary_search_by(|(known, _)| known.cmp(&name)) else {
            continue;
        };
        if mode == Mode::Attribute && !name.ends_with(';') {
            let next = rest.get(len).copied();
            if next.is_some_and(|c| c == b'=' || c.is_ascii_alphanumeric()) {
                return None;
            }
        }
        return Some((len, ENTITIES[found].1.to_string()));
    }
    None
}

/// As `entities`' replaceCodePoint: NUL, surrogates and beyond Unicode become U+FFFD, and C1 controls the
/// windows-1252 characters browsers read them as.
fn replace_code_point(code: u64) -> char {
    let mapped = match code {
        0 => 0xfffd,
        0x80 => 0x20ac,
        0x82 => 0x201a,
        0x83 => 0x0192,
        0x84 => 0x201e,
        0x85 => 0x2026,
        0x86 => 0x2020,
        0x87 => 0x2021,
        0x88 => 0x02c6,
        0x89 => 0x2030,
        0x8a => 0x0160,
        0x8b => 0x2039,
        0x8c => 0x0152,
        0x8e => 0x017d,
        0x91 => 0x2018,
        0x92 => 0x2019,
        0x93 => 0x201c,
        0x94 => 0x201d,
        0x95 => 0x2022,
        0x96 => 0x2013,
        0x97 => 0x2014,
        0x98 => 0x02dc,
        0x99 => 0x2122,
        0x9a => 0x0161,
        0x9b => 0x203a,
        0x9c => 0x0153,
        0x9e => 0x017e,
        0x9f => 0x0178,
        other => other,
    };
    u32::try_from(mapped)
        .ok()
        .and_then(char::from_u32)
        .unwrap_or('\u{fffd}')
}

/// `openImpliesClose`: opening the key closes these first, while they're on top.
fn implies_close(name: &str) -> &'static [&'static str] {
    const P: &[&str] = &["p"];
    const FORM: &[&str] = &[
        "input", "option", "optgroup", "select", "button", "datalist", "textarea",
    ];
    match name {
        "tr" => &["tr", "th", "td"],
        "th" => &["th"],
        "td" => &["thead", "th", "td"],
        "body" => &["head", "link", "script"],
        "li" => &["li"],
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "address" | "article" | "aside"
        | "blockquote" | "details" | "div" | "dl" | "fieldset" | "figcaption" | "figure"
        | "footer" | "form" | "header" | "hr" | "main" | "nav" | "ol" | "pre" | "section"
        | "table" | "ul" => P,
        "select" | "input" | "output" | "button" | "datalist" | "textarea" => FORM,
        "option" => &["option"],
        "optgroup" => &["optgroup", "option"],
        "dd" | "dt" => &["dd", "dt"],
        "rt" | "rp" => &["rt", "rp"],
        "tbody" | "tfoot" => &["thead", "tbody"],
        _ => &[],
    }
}

fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "br"
            | "col"
            | "command"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "isindex"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_foreign_context(name: &str) -> bool {
    matches!(name, "math" | "svg")
}

fn is_html_integration(name: &str) -> bool {
    matches!(
        name,
        "mi" | "mo" | "mn" | "ms" | "mtext" | "annotation-xml" | "foreignobject" | "desc" | "title"
    )
}

/// The Parser and domhandler together: the open elements (names and nodes), and the tree.
struct Builder<'a> {
    input: &'a str,
    nodes: Vec<NodeData>,
    /// Open elements, innermost last (htmlparser2's `stack`, reversed; domhandler's `tagStack` alongside).
    stack: Vec<NodeId>,
    foreign: Vec<bool>,
    /// The tag being opened, and its attributes.
    tagname: String,
    attribs: Option<Vec<(String, String)>>,
    attribname: String,
    attribvalue: String,
    /// domhandler's `lastNode`: text right after text (an entity, say) joins it.
    last_text: Option<NodeId>,
}

impl<'a> Builder<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            nodes: vec![NodeData {
                data: Data::Document,
                parent: None,
                children: Vec::new(),
            }],
            stack: Vec::new(),
            foreign: vec![false],
            tagname: String::new(),
            attribs: None,
            attribname: String::new(),
            attribvalue: String::new(),
            last_text: None,
        }
    }

    /// The input between two places; nothing when they cross (a comment as short as `<!-->`).
    fn slice(&self, start: usize, end: usize) -> &'a str {
        if start >= end {
            return "";
        }
        &self.input[start..end]
    }

    fn add(&mut self, data: Data) -> NodeId {
        let parent = self.stack.last().copied().unwrap_or(0);
        let id = self.nodes.len();
        self.nodes.push(NodeData {
            data,
            parent: Some(parent),
            children: Vec::new(),
        });
        self.nodes[parent].children.push(id);
        self.last_text = None;
        id
    }

    fn text(&mut self, data: &str) {
        if let Some(last) = self.last_text
            && let Data::Text(text) = &mut self.nodes[last].data
        {
            text.push_str(data);
            return;
        }
        let id = self.add(Data::Text(data.to_string()));
        self.last_text = Some(id);
    }

    fn comment(&mut self, data: &str) {
        self.add(Data::Comment(data.to_string()));
    }

    fn close_top(&mut self) {
        self.last_text = None;
        self.stack.pop();
    }

    fn on_open_tag_name(&mut self, start: usize, end: usize) {
        let name = self.slice(start, end).to_ascii_lowercase();
        self.emit_open_tag(name);
    }

    fn emit_open_tag(&mut self, name: String) {
        let closes = implies_close(&name);
        while self
            .stack
            .last()
            .is_some_and(|&open| closes.contains(&self.name_of(open)))
        {
            self.close_top();
        }
        if !is_void(&name) {
            if is_foreign_context(&name) {
                self.foreign.push(true);
            } else if is_html_integration(&name) {
                self.foreign.push(false);
            }
        }
        self.tagname = name;
        self.attribs = Some(Vec::new());
    }

    /// The opening tag is complete: its element joins the tree (and a void one closes at once).
    /// Whether it opened an element that stays open (not a void one).
    fn end_open_tag(&mut self) -> bool {
        let name = std::mem::take(&mut self.tagname);
        let attrs = self.attribs.take().unwrap_or_default();
        let open = !is_void(&name);
        let id = self.add(Data::Element { name, attrs });
        if open {
            self.stack.push(id);
        }
        open
    }

    fn name_of(&self, id: NodeId) -> &str {
        match &self.nodes[id].data {
            Data::Element { name, .. } => name,
            _ => "",
        }
    }

    fn on_open_tag_end(&mut self) {
        self.end_open_tag();
    }

    fn on_close_tag(&mut self, start: usize, end: usize) {
        let name = self.slice(start, end).to_ascii_lowercase();
        if (is_foreign_context(&name) || is_html_integration(&name)) && self.foreign.len() > 1 {
            self.foreign.pop();
        }
        if !is_void(&name) {
            if let Some(pos) = self
                .stack
                .iter()
                .rposition(|&open| self.name_of(open) == name)
            {
                while self.stack.len() > pos {
                    self.close_top();
                }
            } else if name == "p" {
                // An implied `<p>` before the stray close.
                self.emit_open_tag("p".into());
                self.close_current_tag();
            }
        } else if name == "br" {
            self.add(Data::Element {
                name: "br".into(),
                attrs: Vec::new(),
            });
        }
    }

    fn on_self_closing_tag(&mut self) {
        if *self.foreign.last().unwrap_or(&false) {
            self.close_current_tag();
        } else {
            self.on_open_tag_end();
        }
    }

    /// Opens the tag and closes it at once (htmlparser2's `closeCurrentTag`: the element just opened is on
    /// top, unless it's void).
    fn close_current_tag(&mut self) {
        if self.end_open_tag() {
            self.close_top();
        }
    }

    fn on_attrib_end(&mut self) {
        let name = std::mem::take(&mut self.attribname);
        let value = std::mem::take(&mut self.attribvalue);
        if let Some(attribs) = &mut self.attribs
            && !attribs.iter().any(|(known, _)| *known == name)
        {
            attribs.push((name, value));
        }
    }

    fn on_declaration(&mut self) {
        self.add(Data::Other);
    }
}

/// The tokenizer over the whole page at once.
struct Tokenizer<'a> {
    buf: &'a [u8],
    state: State,
    section_start: usize,
    index: usize,
    is_special: bool,
    sequence: &'static [u8],
    sequence_index: usize,
    b: Builder<'a>,
}

impl<'a> Tokenizer<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            buf: input.as_bytes(),
            state: State::Text,
            section_start: 0,
            index: 0,
            is_special: false,
            sequence: &[],
            sequence_index: 0,
            b: Builder::new(input),
        }
    }

    fn text_until(&mut self, end: usize) {
        if self.section_start < end {
            let text = self.b.slice(self.section_start, end);
            self.b.text(text);
        }
    }

    fn fast_forward_to(&mut self, c: u8) -> bool {
        match memchr(c, &self.buf[(self.index + 1).min(self.buf.len())..]) {
            Some(at) => {
                self.index += 1 + at;
                true
            }
            None => {
                self.index = self.buf.len() - 1;
                false
            }
        }
    }

    /// At an `&` in `base` state: decodes the entity there, if it's one, as the text or attribute it's in.
    fn entity(&mut self) {
        let mode = if matches!(self.state, State::Text | State::InSpecialTag) {
            Mode::Legacy
        } else {
            Mode::Attribute
        };
        let Some((used, text)) = decode_entity(self.buf, self.index + 1, mode) else {
            return;
        };
        let start = self.index;
        if mode == Mode::Legacy {
            self.text_until(start);
            self.b.text(&text);
        } else {
            if self.section_start < start {
                let data = self.b.slice(self.section_start, start);
                self.b.attribvalue.push_str(data);
            }
            self.b.attribvalue.push_str(&text);
        }
        self.section_start = start + 1 + used;
        self.index = self.section_start - 1;
    }

    fn run(mut self) -> Builder<'a> {
        while self.index < self.buf.len() {
            let c = self.buf[self.index];
            self.step(c);
            self.index += 1;
        }
        self.finish();
        self.b
    }

    fn step(&mut self, c: u8) {
        match self.state {
            State::Text => self.state_text(c),
            State::SpecialStartSequence => self.state_special_start_sequence(c),
            State::InSpecialTag => self.state_in_special_tag(c),
            State::CdataSequence => self.state_cdata_sequence(c),
            State::InAttributeValueDq => self.in_attribute_value(c, b'"'),
            State::InAttributeName => self.state_in_attribute_name(c),
            State::InCommentLike => self.state_in_comment_like(c),
            State::InSpecialComment => self.state_in_special_comment(c),
            State::BeforeAttributeName => self.state_before_attribute_name(c),
            State::InTagName => self.state_in_tag_name(c),
            State::InClosingTagName => self.state_in_closing_tag_name(c),
            State::BeforeTagName => self.state_before_tag_name(c),
            State::AfterAttributeName => self.state_after_attribute_name(c),
            State::InAttributeValueSq => self.in_attribute_value(c, b'\''),
            State::BeforeAttributeValue => self.state_before_attribute_value(c),
            State::BeforeClosingTagName => self.state_before_closing_tag_name(c),
            State::AfterClosingTagName => self.state_after_closing_tag_name(c),
            State::BeforeSpecialS => self.state_before_special_s(c),
            State::BeforeSpecialT => self.state_before_special_t(c),
            State::InAttributeValueNq => self.state_in_attribute_value_nq(c),
            State::InSelfClosingTag => self.state_in_self_closing_tag(c),
            State::InDeclaration => self.state_in_declaration(c),
            State::BeforeDeclaration => self.state_before_declaration(c),
            State::BeforeComment => self.state_before_comment(c),
            State::InProcessingInstruction => self.state_in_processing_instruction(c),
        }
    }

    fn state_text(&mut self, c: u8) {
        if c == b'<' {
            self.text_until(self.index);
            self.state = State::BeforeTagName;
            self.section_start = self.index;
        } else if c == b'&' {
            self.entity();
        }
    }

    fn state_special_start_sequence(&mut self, c: u8) {
        let is_end = self.sequence_index == self.sequence.len();
        let is_match = if is_end {
            is_end_of_tag_section(c)
        } else {
            (c | 0x20) == self.sequence[self.sequence_index]
        };
        if !is_match {
            self.is_special = false;
        } else if !is_end {
            self.sequence_index += 1;
            return;
        }
        self.sequence_index = 0;
        self.state = State::InTagName;
        self.state_in_tag_name(c);
    }

    fn state_in_special_tag(&mut self, c: u8) {
        if self.sequence_index == self.sequence.len() {
            if c == b'>' || is_whitespace(c) {
                let end_of_text = self.index - self.sequence.len();
                self.text_until(end_of_text);
                self.is_special = false;
                self.section_start = end_of_text + 2;
                self.state_in_closing_tag_name(c);
                return;
            }
            self.sequence_index = 0;
        }
        if (c | 0x20) == self.sequence[self.sequence_index] {
            self.sequence_index += 1;
        } else if self.sequence_index == 0 {
            if self.sequence == TITLE_END {
                if c == b'&' {
                    self.entity();
                }
            } else if self.fast_forward_to(b'<') {
                self.sequence_index = 1;
            }
        } else {
            self.sequence_index = usize::from(c == b'<');
        }
    }

    fn state_cdata_sequence(&mut self, c: u8) {
        if c == CDATA[self.sequence_index] {
            self.sequence_index += 1;
            if self.sequence_index == CDATA.len() {
                self.state = State::InCommentLike;
                self.sequence = CDATA_END;
                self.sequence_index = 0;
                self.section_start = self.index + 1;
            }
        } else {
            self.sequence_index = 0;
            self.state = State::InDeclaration;
            self.state_in_declaration(c);
        }
    }

    fn state_in_comment_like(&mut self, c: u8) {
        if c == self.sequence[self.sequence_index] {
            self.sequence_index += 1;
            if self.sequence_index == self.sequence.len() {
                // Comments and CDATA (a comment too, in HTML) end here: `-->` or `]]>` aren't theirs.
                let text = self.b.slice(self.section_start, self.index - 2);
                if self.sequence == CDATA_END {
                    let wrapped = format!("[CDATA[{text}]]");
                    self.b.comment(&wrapped);
                } else {
                    self.b.comment(text);
                }
                self.sequence_index = 0;
                self.section_start = self.index + 1;
                self.state = State::Text;
            }
        } else if self.sequence_index == 0 {
            if self.fast_forward_to(self.sequence[0]) {
                self.sequence_index = 1;
            }
        } else if c != self.sequence[self.sequence_index - 1] {
            self.sequence_index = 0;
        }
    }

    fn start_special(&mut self, sequence: &'static [u8], offset: usize) {
        self.is_special = true;
        self.sequence = sequence;
        self.sequence_index = offset;
        self.state = State::SpecialStartSequence;
    }

    fn state_before_tag_name(&mut self, c: u8) {
        if c == b'!' {
            self.state = State::BeforeDeclaration;
            self.section_start = self.index + 1;
        } else if c == b'?' {
            self.state = State::InProcessingInstruction;
            self.section_start = self.index + 1;
        } else if c.is_ascii_alphabetic() {
            let lower = c | 0x20;
            self.section_start = self.index;
            self.state = if lower == b's' {
                State::BeforeSpecialS
            } else if lower == b't' || lower == b'x' {
                State::BeforeSpecialT
            } else {
                State::InTagName
            };
        } else if c == b'/' {
            self.state = State::BeforeClosingTagName;
        } else {
            self.state = State::Text;
            self.state_text(c);
        }
    }

    fn state_in_tag_name(&mut self, c: u8) {
        if is_end_of_tag_section(c) {
            self.b.on_open_tag_name(self.section_start, self.index);
            self.section_start = usize::MAX;
            self.state = State::BeforeAttributeName;
            self.state_before_attribute_name(c);
        }
    }

    fn state_before_closing_tag_name(&mut self, c: u8) {
        if is_whitespace(c) {
        } else if c == b'>' {
            self.state = State::Text;
        } else {
            self.state = if c.is_ascii_alphabetic() {
                State::InClosingTagName
            } else {
                State::InSpecialComment
            };
            self.section_start = self.index;
        }
    }

    fn state_in_closing_tag_name(&mut self, c: u8) {
        if c == b'>' || is_whitespace(c) {
            self.b.on_close_tag(self.section_start, self.index);
            self.section_start = usize::MAX;
            self.state = State::AfterClosingTagName;
            self.state_after_closing_tag_name(c);
        }
    }

    fn state_after_closing_tag_name(&mut self, c: u8) {
        if c == b'>' || self.fast_forward_to(b'>') {
            self.state = State::Text;
            self.section_start = self.index + 1;
        }
    }

    fn state_before_attribute_name(&mut self, c: u8) {
        if c == b'>' {
            self.b.on_open_tag_end();
            if self.is_special {
                self.state = State::InSpecialTag;
                self.sequence_index = 0;
            } else {
                self.state = State::Text;
            }
            self.section_start = self.index + 1;
        } else if c == b'/' {
            self.state = State::InSelfClosingTag;
        } else if !is_whitespace(c) {
            self.state = State::InAttributeName;
            self.section_start = self.index;
        }
    }

    fn state_in_self_closing_tag(&mut self, c: u8) {
        if c == b'>' {
            self.b.on_self_closing_tag();
            self.state = State::Text;
            self.section_start = self.index + 1;
            self.is_special = false;
        } else if !is_whitespace(c) {
            self.state = State::BeforeAttributeName;
            self.state_before_attribute_name(c);
        }
    }

    fn state_in_attribute_name(&mut self, c: u8) {
        if c == b'=' || is_end_of_tag_section(c) {
            self.b.attribname = self
                .b
                .slice(self.section_start, self.index)
                .to_ascii_lowercase();
            self.section_start = self.index;
            self.state = State::AfterAttributeName;
            self.state_after_attribute_name(c);
        }
    }

    fn state_after_attribute_name(&mut self, c: u8) {
        if c == b'=' {
            self.state = State::BeforeAttributeValue;
        } else if c == b'/' || c == b'>' {
            self.b.on_attrib_end();
            self.section_start = usize::MAX;
            self.state = State::BeforeAttributeName;
            self.state_before_attribute_name(c);
        } else if !is_whitespace(c) {
            self.b.on_attrib_end();
            self.state = State::InAttributeName;
            self.section_start = self.index;
        }
    }

    fn state_before_attribute_value(&mut self, c: u8) {
        if c == b'"' {
            self.state = State::InAttributeValueDq;
            self.section_start = self.index + 1;
        } else if c == b'\'' {
            self.state = State::InAttributeValueSq;
            self.section_start = self.index + 1;
        } else if !is_whitespace(c) {
            self.section_start = self.index;
            self.state = State::InAttributeValueNq;
            self.state_in_attribute_value_nq(c);
        }
    }

    fn attrib_data(&mut self) {
        if self.section_start < self.index {
            let data = self.b.slice(self.section_start, self.index);
            self.b.attribvalue.push_str(data);
        }
    }

    fn in_attribute_value(&mut self, c: u8, quote: u8) {
        if c == quote {
            self.attrib_data();
            self.section_start = usize::MAX;
            self.b.on_attrib_end();
            self.state = State::BeforeAttributeName;
        } else if c == b'&' {
            self.entity();
        }
    }

    fn state_in_attribute_value_nq(&mut self, c: u8) {
        if is_whitespace(c) || c == b'>' {
            self.attrib_data();
            self.section_start = usize::MAX;
            self.b.on_attrib_end();
            self.state = State::BeforeAttributeName;
            self.state_before_attribute_name(c);
        } else if c == b'&' {
            self.entity();
        }
    }

    fn state_before_declaration(&mut self, c: u8) {
        if c == b'[' {
            self.state = State::CdataSequence;
            self.sequence_index = 0;
        } else {
            self.state = if c == b'-' {
                State::BeforeComment
            } else {
                State::InDeclaration
            };
        }
    }

    fn state_in_declaration(&mut self, c: u8) {
        if c == b'>' || self.fast_forward_to(b'>') {
            self.b.on_declaration();
            self.state = State::Text;
            self.section_start = self.index + 1;
        }
    }

    fn state_in_processing_instruction(&mut self, c: u8) {
        if c == b'>' || self.fast_forward_to(b'>') {
            self.b.on_declaration();
            self.state = State::Text;
            self.section_start = self.index + 1;
        }
    }

    fn state_before_comment(&mut self, c: u8) {
        if c == b'-' {
            self.state = State::InCommentLike;
            self.sequence = COMMENT_END;
            // Short comments (`<!-->`) are allowed.
            self.sequence_index = 2;
            self.section_start = self.index + 1;
        } else {
            self.state = State::InDeclaration;
        }
    }

    fn state_in_special_comment(&mut self, c: u8) {
        if c == b'>' || self.fast_forward_to(b'>') {
            let text = self.b.slice(self.section_start, self.index);
            self.b.comment(text);
            self.state = State::Text;
            self.section_start = self.index + 1;
        }
    }

    fn state_before_special_s(&mut self, c: u8) {
        let lower = c | 0x20;
        if lower == SCRIPT_END[3] {
            self.start_special(SCRIPT_END, 4);
        } else if lower == STYLE_END[3] {
            self.start_special(STYLE_END, 4);
        } else {
            self.state = State::InTagName;
            self.state_in_tag_name(c);
        }
    }

    fn state_before_special_t(&mut self, c: u8) {
        match c | 0x20 {
            b'i' => self.start_special(TITLE_END, 4),
            b'e' => self.start_special(TEXTAREA_END, 4),
            b'm' => self.start_special(XMP_END, 4),
            _ => {
                self.state = State::InTagName;
                self.state_in_tag_name(c);
            }
        }
    }

    /// The end of the page: what's left is text, a comment, or a tag cut off (dropped); open elements close.
    fn finish(&mut self) {
        let end = self.buf.len();
        if self.section_start < end {
            match self.state {
                State::InCommentLike => {
                    let text = self.b.slice(self.section_start, end);
                    if self.sequence == CDATA_END {
                        let wrapped = format!("[CDATA[{text}]]");
                        self.b.comment(&wrapped);
                    } else {
                        self.b.comment(text);
                    }
                }
                State::InTagName
                | State::BeforeAttributeName
                | State::BeforeAttributeValue
                | State::AfterAttributeName
                | State::InAttributeName
                | State::InAttributeValueSq
                | State::InAttributeValueDq
                | State::InAttributeValueNq
                | State::InClosingTagName => {}
                _ => self.text_until(end),
            }
        }
    }
}

fn memchr(c: u8, haystack: &[u8]) -> Option<usize> {
    haystack.iter().position(|&b| b == c)
}

/// The page's tree, as htmlparser2 and domhandler build it.
pub(super) fn parse(html: &str) -> Document {
    let built = Tokenizer::new(html).run();
    Document::new(built.nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entities_decode_as_htmlparser2_does() {
        let text = |html: &str| parse(&format!("<p>{html}</p>")).root().find("p").text();
        let title = |html: &str| {
            parse(&format!("<a title=\"{html}\">"))
                .root()
                .find("a")
                .attr("title")
                .unwrap_or_default()
                .to_string()
        };
        // Each as cheerio/slim reads it (checked against cheerio 1.2.0 on Node 22).
        let cases = [
            ("a &amp&b c", "a &&b c", "a &&b c"),
            ("&amp;x", "&x", "&x"),
            ("&ampx", "&x", "&ampx"),
            ("&notit;", "\u{ac}it;", "&notit;"),
            ("&lt", "<", "<"),
            ("&LT", "<", "<"),
            ("&#x41", "A", "A"),
            ("&#65;", "A", "A"),
            ("&#0;", "\u{fffd}", "\u{fffd}"),
            ("&#x80;", "\u{20ac}", "\u{20ac}"),
            ("&nbsp;", "\u{a0}", "\u{a0}"),
            ("&copy2", "\u{a9}2", "&copy2"),
            ("&frac12;", "\u{bd}", "\u{bd}"),
            ("&xi&", "&xi&", "&xi&"),
            ("&AMP", "&", "&"),
        ];
        for (html, in_text, in_attribute) in cases {
            assert_eq!(text(html), in_text, "{html} in text");
            assert_eq!(title(html), in_attribute, "{html} in an attribute");
        }
    }

    #[test]
    fn no_html5_fix_ups() {
        let doc = parse("<table><tr><td>a<td>b</table><p>x<div>y</div>");
        let root = doc.root();
        assert_eq!(root.find("tbody").len(), 0);
        assert_eq!(root.find("td").len(), 2);
        // `<div>` closes the open `<p>`.
        assert_eq!(root.find("p div").len(), 0);
        assert_eq!(root.find("html").len(), 0);
    }

    #[test]
    fn closing_tags_close_what_they_name_or_nothing() {
        let doc = parse("<div><span>a</div>b</span><ul><li>1<li>2</ul></p><br/></br>");
        let root = doc.root();
        assert_eq!(root.find("div span").text(), "a");
        assert_eq!(root.find("li").len(), 2);
        assert_eq!(root.find("ul > li").len(), 2);
        // A stray `</p>` opens one, as does a stray `</br>`.
        assert_eq!(root.find("p").len(), 1);
        assert_eq!(root.find("br").len(), 2);
    }

    #[test]
    fn script_and_title_keep_their_text() {
        let doc = parse(
            "<title>a &amp; b</title><script>if (a<b) x = '</div>';</script><style>p{}</style>",
        );
        let root = doc.root();
        assert_eq!(root.find("title").text(), "a & b");
        assert_eq!(root.find("script").text(), "if (a<b) x = '</div>';");
        assert_eq!(root.find("div").len(), 0);
    }

    #[test]
    fn cut_short_pages_drop_the_tag_they_end_in() {
        let doc = parse("<div class=\"a\">text<span cla");
        assert_eq!(doc.root().find("div").text(), "text");
        assert_eq!(doc.root().find("span").len(), 0);
        let doc = parse("<p>x<!-- unended");
        assert_eq!(doc.root().find("p").text(), "x");
    }
}
