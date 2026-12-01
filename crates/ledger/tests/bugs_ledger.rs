//! The bug ledger holds (ADR 0019, Hill 8): every `fix…` commit on main and mobile has a row in docs/rust/bugs.toml,
//! every row holds together, and a row naming its test names one that exists: a Rust fn in the workspace (proptest)
//! or a test title under test/ or mobile/ (fast-check).
//!
//! `LEDGER_REFS` (default `origin/main origin/mobile`) picks the history; refs this clone doesn't have are skipped,
//! and with none of them, HEAD's.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ledger::{counts, parse, row_problems, rust_defines_fn, ts_names_test};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(root())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Fix commits in the history: (full sha, subject).
fn fix_commits() -> Vec<(String, String)> {
    let wanted =
        std::env::var("LEDGER_REFS").unwrap_or_else(|_| "origin/main origin/mobile".into());
    let mut refs: Vec<&str> = wanted
        .split_whitespace()
        .filter(|r| git(&["rev-parse", "--verify", "--quiet", r]).is_some())
        .collect();
    if refs.is_empty() {
        eprintln!("ledger: none of {wanted} here; reading HEAD's history");
        refs.push("HEAD");
    }
    let mut args = vec!["log", "--format=%H%x09%s"];
    args.extend(refs);
    git(&args)
        .expect("git log")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, s)| s.starts_with("fix"))
        .map(|(h, s)| (h.to_string(), s.to_string()))
        .collect()
}

/// Every file under `dir` with one of `extensions`, skipping build output and dependencies.
fn files(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if !["node_modules", "target", ".git", "fixtures", "golden"].contains(&name.as_ref()) {
                files(&path, extensions, out);
            }
        } else if extensions
            .iter()
            .any(|ext| name.ends_with(&format!(".{ext}")))
        {
            out.push(path);
        }
    }
}

fn read_all(dirs: &[&str], extensions: &[&str]) -> String {
    let mut paths = Vec::new();
    for dir in dirs {
        files(&root().join(dir), extensions, &mut paths);
    }
    paths
        .iter()
        .filter_map(|p| fs::read_to_string(p).ok())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn every_fix_has_a_row_and_every_named_test_exists() {
    let text = fs::read_to_string(root().join("docs/rust/bugs.toml")).expect("docs/rust/bugs.toml");
    let rows = parse(&text).unwrap_or_else(|e| panic!("{e}"));
    let mut problems: Vec<String> = rows.iter().flat_map(row_problems).collect();

    let subjects: BTreeSet<&str> = rows
        .iter()
        .filter(|r| !r.get("sha").is_empty())
        .map(|r| r.get("subject"))
        .collect();
    let commits = fix_commits();
    for fix in commits.iter().map(|(_, s)| s).collect::<BTreeSet<_>>() {
        if !subjects.contains(fix.as_str()) {
            problems.push(format!("no row for `{fix}`"));
        }
    }
    // A row's sha (its first characters) is a commit with that subject, when this clone has the history.
    if !commits.is_empty() {
        for row in rows.iter().filter(|r| !r.get("sha").is_empty()) {
            let found = commits
                .iter()
                .any(|(h, s)| h.starts_with(row.get("sha")) && s == row.get("subject"));
            if row.get("sha").len() < 7 || !found {
                problems.push(format!(
                    "{}: no fix commit with this sha and subject",
                    row.label()
                ));
            }
        }
    }
    let mut seen = BTreeSet::new();
    for row in rows.iter().filter(|r| !r.get("sha").is_empty()) {
        if !seen.insert(row.get("subject")) {
            problems.push(format!("{}: the same subject twice", row.label()));
        }
    }

    let rust = read_all(&["crates"], &["rs"]);
    let ts = read_all(&["test", "mobile/test", "mobile/src"], &["ts", "tsx"]);
    for row in rows.iter().filter(|r| !r.get("test").is_empty()) {
        let name = row.get("test");
        let found = match row.get("kind") {
            "proptest" => rust_defines_fn(&rust, name),
            "fast-check" => ts_names_test(&ts, name),
            _ => true,
        };
        if !found {
            problems.push(format!(
                "{}: its test `{name}` isn't in the workspace",
                row.label()
            ));
        }
    }

    let c = counts(&rows);
    println!(
        "ledger: {} rows, {} done, {} todo, {} not-behavior ({} proptest, {} fast-check, {} Rust proptests owed for TS-held rows)",
        c.rows, c.done, c.todo, c.not_behavior, c.proptest, c.fast_check, c.rust_owed
    );
    println!(
        "ledger: {} of {} engine/core rows proven to fail before their fix ({}%)",
        c.engine_core_proven,
        c.engine_core,
        (c.engine_core_proven * 100)
            .checked_div(c.engine_core)
            .unwrap_or(100)
    );
    assert!(
        problems.is_empty(),
        "{} problems:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
