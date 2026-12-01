//! The open-source software the app is built with, and its licences (src/app/shell/licences.tsx). The list is
//! the app's own dependencies as `cargo metadata` names them (`licences.json`, written from the lock file:
//! normal dependencies of `edunex-desktop`, the workspace's own crates left out).

use serde::Deserialize;

/// Slint's licence asks for this, beside its mark (ADR 0019: the Royalty-free Licence 2.0).
pub const SLINT_NOTE: &str = "Slint 1.19 · Royalty-free Licence 2.0 (slint.dev)";

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Licence {
    pub name: String,
    pub version: String,
    pub licence: String,
}

pub fn list() -> Vec<Licence> {
    serde_json::from_str(include_str!("licences.json")).expect("licences.json is a list")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slint_and_wry_are_listed_with_their_licences() {
        let all = list();
        let slint = all.iter().find(|l| l.name == "slint").expect("slint");
        assert!(slint.licence.contains("Royalty-free"));
        assert!(all.iter().any(|l| l.name == "wry"));
        assert!(all.iter().all(|l| !l.name.starts_with("edunex")));
    }
}
