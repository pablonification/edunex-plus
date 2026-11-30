//! Reading SIX's server-rendered pages (`six/html.ts`). Readers find what they need by its structure
//! (links, number patterns, table shapes), not its wording, so SIX's English pages read as its Indonesian
//! ones. Anything a reader can't place for certain is "SIX changed something", never a guess.

use crate::errors::{EngineError, ErrorKind};
use crate::html::{Document, Nodes};
pub use crate::html::{clean, parse};

/// "SIX changed something", with the page and what didn't fit, for the status detail.
pub fn changed(page: &str, what: &str) -> EngineError {
    EngineError::new(ErrorKind::VendorChanged, format!("SIX {page}: {what}"))
}

/// Every link target on the page.
pub fn links(doc: &Document) -> Vec<String> {
    hrefs(&doc.root().find("a[href]"))
}

pub fn hrefs(nodes: &Nodes<'_>) -> Vec<String> {
    nodes
        .iter()
        .map(|a| clean(a.attr("href").unwrap_or("")))
        .collect()
}

/// An ITB course code as the status page and timetable write it: two letters and four digits ("PL3002").
pub fn is_course_code(text: &str) -> bool {
    let b = text.as_bytes();
    b.len() == 6
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2..].iter().all(u8::is_ascii_digit)
}
