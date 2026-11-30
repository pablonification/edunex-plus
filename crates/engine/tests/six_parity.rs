//! The Rust SIX engine against the TypeScript one, on SIX's recorded pages (`test/fixtures/six`): the same
//! tree from each page, and the same reading of it. `six_parity.mjs` says what TypeScript makes of them; it
//! runs once per test binary, with Node 22 and the repo's `node_modules`. Without them (a machine with no
//! Node), these tests say so and pass: the other `six_*` tests still hold the Rust side to the TS tests'
//! expectations.

use edunex_engine::html::{self, Data, Document, NodeId};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// What the TypeScript engine says, or None where Node or the packages aren't there.
fn corpus() -> Option<&'static Value> {
    static CORPUS: OnceLock<Option<Value>> = OnceLock::new();
    CORPUS
        .get_or_init(|| {
            let root = root();
            if !root.join("node_modules/cheerio").exists() {
                eprintln!("six_parity: no node_modules; the TypeScript side isn't compared");
                return None;
            }
            let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("six-parity.json");
            let node = std::env::var("NODE").unwrap_or_else(|_| "node".into());
            let status = Command::new(node)
                .arg(root.join("crates/engine/tests/six_parity.mjs"))
                .arg(&out)
                .current_dir(&root)
                .status();
            match status {
                Ok(status) if status.success() => {
                    Some(serde_json::from_str(&std::fs::read_to_string(&out).ok()?).ok()?)
                }
                other => {
                    eprintln!("six_parity: node didn't run ({other:?}); the TypeScript side isn't compared");
                    None
                }
            }
        })
        .as_ref()
}

fn serialize(doc: &Document, id: NodeId, out: &mut String) {
    for child in doc.node(id).child_nodes() {
        match doc.data(child.id()) {
            Data::Element { name, attrs } => {
                out.push('<');
                out.push_str(name);
                for (key, value) in attrs {
                    out.push(' ');
                    out.push_str(key);
                    out.push('=');
                    edunex_core::json::write_string(out, value);
                }
                out.push('>');
                serialize(doc, child.id(), out);
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
            Data::Text(text) => edunex_core::json::write_string(out, text),
            Data::Comment(text) => {
                out.push_str("<!--");
                edunex_core::json::write_string(out, text);
                out.push_str("-->");
            }
            Data::Other | Data::Document => out.push_str("<!>"),
        }
    }
}

#[test]
fn every_recorded_page_reads_into_cheerios_tree() {
    let Some(corpus) = corpus() else { return };
    let trees = corpus["trees"].as_object().expect("trees");
    assert!(trees.len() >= 20, "the SIX recordings are there");
    for (file, expected) in trees {
        let page = std::fs::read_to_string(root().join("test/fixtures/six").join(file)).unwrap();
        let mut ours = String::new();
        serialize(&html::parse(&page), 0, &mut ours);
        let expected = expected.as_str().unwrap();
        if ours != expected {
            let at = ours
                .bytes()
                .zip(expected.bytes())
                .position(|(a, b)| a != b)
                .unwrap_or(ours.len().min(expected.len()));
            let from = at.saturating_sub(200);
            panic!(
                "{file}: the trees part at byte {at}\n ours: {}\n   ts: {}",
                &ours[from..(at + 200).min(ours.len())],
                &expected[from..(at + 200).min(expected.len())]
            );
        }
    }
}
