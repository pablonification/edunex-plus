//! How a generated file says what it was generated from: FNV-1a 64 over each source's path and text
//! (CRLF read as LF), as the generators (`scripts/rust/strings.mjs`, `crates/core/gen/models.mjs`)
//! compute it. A test compares it with the sources as they are now, so a stale file fails `cargo test`.

use std::path::Path;

pub fn fingerprint(root: &Path, files: &[String]) -> std::io::Result<String> {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut feed = |bytes: &[u8]| {
        for b in bytes {
            hash = (hash ^ *b as u64).wrapping_mul(0x100000001b3);
        }
    };
    for file in files {
        feed(format!("{file}\n").as_bytes());
        feed(
            std::fs::read_to_string(root.join(file))?
                .replace("\r\n", "\n")
                .as_bytes(),
        );
        feed(&[0]);
    }
    Ok(format!("{hash:016x}"))
}

/// `crates/core/gen/models.mjs`' `sources()`: what `models.rs` is generated from, sorted.
pub fn model_sources(root: &Path) -> std::io::Result<Vec<String>> {
    let mut files: Vec<String> = [
        "src/core/models.ts",
        "src/core/contract.ts",
        "src/core/route.ts",
        "src/core/snapshot.ts",
        "crates/core/gen/models.mjs",
    ]
    .map(String::from)
    .into();
    for entry in std::fs::read_dir(root.join("src/core/models"))? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if name.ends_with(".ts") {
            files.push(format!("src/core/models/{name}"));
        }
    }
    files.sort();
    Ok(files)
}
