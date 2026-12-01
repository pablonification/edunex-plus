//! Each course's identity color (`src/core/course-colors.ts`): the Student's pick, else an automatic one remembered
//! so it never jumps, from a palette of ten; and, with nothing saved yet, the colors the version before the palette
//! showed ([`legacy_automatic`]), as the window starts from (`withLegacy` in `src/app/course-colors.ts`).

use crate::models::CourseColors;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// In the automatic order: the most distinct first.
pub const PALETTE: [&str; 10] = [
    "cyan", "indigo", "berry", "blue", "orchid", "magenta", "purple", "pink", "plum", "lavender",
];

pub fn is_course_color(id: &str) -> bool {
    PALETTE.contains(&id)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseColor {
    pub id: &'static str,
    pub picked: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResolvedColors {
    /// Every code of the term, once.
    pub colors: BTreeMap<String, CourseColor>,
    /// Automatic colors handed out that aren't remembered yet: to save.
    pub remember: BTreeMap<String, &'static str>,
    /// Automatic courses that had to leave their remembered color, because a pick took it.
    pub moved: Vec<(String, &'static str, &'static str)>,
}

fn palette_id(id: Option<&str>) -> Option<&'static str> {
    id.and_then(|id| PALETTE.iter().copied().find(|c| *c == id))
}

/// The term's colors, from what's saved. `codes` may repeat.
pub fn resolve_course_colors(codes: &[String], saved: Option<&CourseColors>) -> ResolvedColors {
    let mut out = ResolvedColors::default();
    let mut used: HashMap<&'static str, usize> = HashMap::new();
    let sorted: BTreeSet<&str> = codes.iter().map(String::as_str).collect();
    fn give(
        out: &mut ResolvedColors,
        used: &mut HashMap<&'static str, usize>,
        code: &str,
        id: &'static str,
        picked: bool,
    ) {
        out.colors
            .insert(code.to_string(), CourseColor { id, picked });
        *used.entry(id).or_default() += 1;
    }
    for code in &sorted {
        if let Some(pick) = palette_id(
            saved
                .and_then(|s| s.picks.get(*code))
                .map(|p| p.color.as_str()),
        ) {
            give(&mut out, &mut used, code, pick, true);
        }
    }
    let kept = |code: &str| {
        palette_id(
            saved
                .and_then(|s| s.automatic.as_ref())
                .and_then(|a| a.get(code))
                .map(String::as_str),
        )
    };
    let mut left = Vec::new();
    for code in &sorted {
        if out.colors.contains_key(*code) {
            continue;
        }
        match kept(code) {
            Some(id) if !used.contains_key(id) => give(&mut out, &mut used, code, id, false),
            _ => left.push(*code),
        }
    }
    for code in left {
        let id = PALETTE
            .iter()
            .copied()
            .find(|c| !used.contains_key(c))
            .unwrap_or_else(|| {
                PALETTE.iter().copied().fold(PALETTE[0], |a, b| {
                    if used.get(b).copied().unwrap_or(0) < used.get(a).copied().unwrap_or(0) {
                        b
                    } else {
                        a
                    }
                })
            });
        let was = kept(code);
        if let Some(was) = was.filter(|w| *w != id) {
            out.moved.push((code.to_string(), was, id));
        }
        if was != Some(id) {
            out.remember.insert(code.to_string(), id);
        }
        give(&mut out, &mut used, code, id, false);
    }
    out
}

const LEGACY_TO_PALETTE: [Option<&str>; 8] = [
    Some("indigo"),
    Some("lavender"),
    Some("cyan"),
    Some("pink"),
    None,
    Some("purple"),
    Some("blue"),
    None,
];

/// FNV-1a over UTF-16 code units, as the TS does with `charCodeAt`.
fn hash(text: &str) -> u32 {
    let mut h: u32 = 0x811c9dc5;
    for unit in text.encode_utf16() {
        h ^= u32::from(unit);
        h = h.wrapping_mul(0x01000193);
    }
    h
}

/// The colors the version before the palette showed for these codes, as the nearest palette colors.
pub fn legacy_automatic(codes: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut taken = [false; 8];
    let sorted: BTreeSet<&str> = codes.iter().map(String::as_str).collect();
    for code in sorted {
        let mut index = (hash(code) % 8) as usize;
        let mut step = 0;
        while step < 8 && taken[index] {
            index = (index + 1) % 8;
            step += 1;
        }
        taken[index] = true;
        if let Some(id) = LEGACY_TO_PALETTE[index] {
            out.insert(code.to_string(), id.to_string());
        }
    }
    out
}

/// Nothing saved yet: the colors the version before this one showed (`withLegacy`).
pub fn with_legacy(codes: &[String], saved: Option<&CourseColors>) -> CourseColors {
    saved.cloned().unwrap_or_else(|| CourseColors {
        picks: BTreeMap::new(),
        automatic: Some(legacy_automatic(codes)),
    })
}

/// The Student's pick for a course outside the term.
pub fn picked_color(code: &str, saved: Option<&CourseColors>) -> Option<&'static str> {
    palette_id(
        saved
            .and_then(|s| s.picks.get(code))
            .map(|p| p.color.as_str()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(list: &[&str]) -> Vec<String> {
        list.iter().map(|c| c.to_string()).collect()
    }

    #[test]
    fn the_demo_term_gets_the_colors_electron_shows() {
        let term = codes(&["DK4073", "II4091", "KU5014", "PL3002", "PL3032"]);
        let saved = with_legacy(&term, None);
        let resolved = resolve_course_colors(&term, Some(&saved));
        let ids: Vec<_> = resolved
            .colors
            .iter()
            .map(|(c, v)| (c.as_str(), v.id))
            .collect();
        assert_eq!(
            ids,
            [
                ("DK4073", "blue"),
                ("II4091", "purple"),
                ("KU5014", "cyan"),
                ("PL3002", "indigo"),
                ("PL3032", "pink")
            ]
        );
    }

    #[test]
    fn a_pick_wins_and_the_course_it_displaced_moves() {
        let term = codes(&["AA1000", "BB2000"]);
        let mut saved = CourseColors {
            picks: BTreeMap::new(),
            automatic: Some(BTreeMap::from([("BB2000".to_string(), "cyan".to_string())])),
        };
        saved.picks.insert(
            "AA1000".into(),
            crate::models::CourseColorsPicksValue {
                color: "cyan".into(),
                at: 1.0,
            },
        );
        let resolved = resolve_course_colors(&term, Some(&saved));
        assert_eq!(
            resolved.colors["AA1000"],
            CourseColor {
                id: "cyan",
                picked: true
            }
        );
        assert_eq!(resolved.colors["BB2000"].id, "indigo");
        assert_eq!(resolved.moved, [("BB2000".to_string(), "cyan", "indigo")]);
    }
}
