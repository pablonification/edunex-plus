//! JavaScript behaviours the ports lean on: a stable `sort` that never panics on a comparator that isn't a total
//! order, and `localeCompare` as Node (ICU root) orders codes and names. Copied from `rust/itb`'s `crates/core/src/js.rs`
//! until that lands in `crates/core`.

use std::cmp::Ordering;

/// `items.sort(compare)`: stable, as JavaScript's, and never a panic whatever `compare` says (Rust's own
/// sort may stop on a comparison that isn't a total order; a NaN in JavaScript's makes one).
pub fn sort_by<T: Clone>(items: &mut [T], compare: &impl Fn(&T, &T) -> Ordering) {
    if items.len() < 2 {
        return;
    }
    let mid = items.len() / 2;
    sort_by(&mut items[..mid], compare);
    sort_by(&mut items[mid..], compare);
    let (left, right) = (items[..mid].to_vec(), items[mid..].to_vec());
    let (mut i, mut j) = (0, 0);
    for slot in items.iter_mut() {
        // The right one goes first only when it's strictly smaller: equal ones keep their order.
        let take_right =
            i == left.len() || (j < right.len() && compare(&right[j], &left[i]) == Ordering::Less);
        if take_right {
            *slot = right[j].clone();
            j += 1;
        } else {
            *slot = left[i].clone();
            i += 1;
        }
    }
}

// ------------------------------------------------------------------------------------- localeCompare

/// Where a character sorts in ICU's root collation (Node's `localeCompare` with no locale): spaces, then
/// punctuation and symbols in ICU's order, then digits, then letters with case and accents set aside;
/// `secondary` keeps the accent and `tertiary` the case (lower case first) for a tie-break.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
struct Weight {
    primary: u32,
    secondary: u32,
    tertiary: u32,
}

/// ICU root's order of ASCII's spaces, punctuation and symbols.
const PUNCTUATION: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// A Latin letter with an accent, as its base letter and an accent rank (0: none).
fn base_letter(c: char) -> Option<(char, u32)> {
    const ACCENTED: &[(&str, char)] = &[
        ("áàâäãåāăą", 'a'),
        ("çćĉċč", 'c'),
        ("ďđ", 'd'),
        ("éèêëēĕėęě", 'e'),
        ("ĝğġģ", 'g'),
        ("ĥħ", 'h'),
        ("íìîïĩīĭįı", 'i'),
        ("ĵ", 'j'),
        ("ķ", 'k'),
        ("ĺļľŀł", 'l'),
        ("ñńņňŉ", 'n'),
        ("óòôöõōŏőø", 'o'),
        ("ŕŗř", 'r'),
        ("śŝşšș", 's'),
        ("ţťŧț", 't'),
        ("úùûüũūŭůűų", 'u'),
        ("ŵ", 'w'),
        ("ýÿŷ", 'y'),
        ("źżž", 'z'),
    ];
    let lower = c.to_lowercase().next().unwrap_or(c);
    if lower.is_ascii_lowercase() {
        return Some((lower, 0));
    }
    ACCENTED.iter().find_map(|(set, base)| {
        set.chars()
            .position(|a| a == lower)
            .map(|rank| (*base, rank as u32 + 1))
    })
}

fn weight(c: char) -> Weight {
    let upper = c.is_uppercase();
    if let Some(at) = PUNCTUATION.find(c) {
        return Weight {
            primary: 1 + at as u32,
            secondary: 0,
            tertiary: 0,
        };
    }
    if let Some(digit) = c.to_digit(10) {
        return Weight {
            primary: 100 + digit,
            secondary: 0,
            tertiary: 0,
        };
    }
    if let Some((base, accent)) = base_letter(c) {
        return Weight {
            primary: 200 + (base as u32 - 'a' as u32),
            secondary: accent,
            tertiary: u32::from(upper),
        };
    }
    if is_space(c) {
        return Weight {
            primary: 1,
            secondary: 0,
            tertiary: 0,
        };
    }
    // Anything else after the Latin letters, by code point (other scripts, other symbols).
    let folded = c.to_lowercase().next().unwrap_or(c);
    Weight {
        primary: 1_000 + folded as u32,
        secondary: 0,
        tertiary: u32::from(upper),
    }
}

/// `a.localeCompare(b)` as Node (ICU, root locale) orders the text the app sorts: names, titles and codes.
/// Letters compare without case or accents first; the accents, then the case (lower first), break a tie.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let wa: Vec<Weight> = a.chars().map(weight).collect();
    let wb: Vec<Weight> = b.chars().map(weight).collect();
    // Every character has one weight at each level, so a primary tie means equally long sequences below.
    let level = |pick: fn(&Weight) -> u32| wa.iter().map(pick).cmp(wb.iter().map(pick));
    level(|w| w.primary)
        .then_with(|| level(|w| w.secondary))
        .then_with(|| level(|w| w.tertiary))
}

/// JavaScript's `\s`: what `trim` and `\s+` take.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{d}'
            | ' '
            | '\u{a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
            | '\u{feff}'
    )
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `text.replace(/\s+/g, " ")`.
pub fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if is_space(c) {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// The UTF-16 length of `text` (`text.length`).
pub fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(0, n)` by UTF-16 units (a cut surrogate pair keeps its first half's character out).
pub fn js_slice_to(text: &str, n: usize) -> &str {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        units += c.len_utf16();
        if units > n {
            return &text[..i];
        }
    }
    text
}

/// `x.toFixed(digits)`: the nearest decimal, a tie going to the larger one (Rust's own rounds ties to even).
pub fn to_fixed(x: f64, digits: usize) -> String {
    if !x.is_finite() {
        return edunex_core::json::number_to_string(x);
    }
    if x.abs() >= 1e21 {
        return edunex_core::json::number_to_string(x);
    }
    // Exact enough: a double under 1e21 has at most 52 binary places after the point, so 60 decimal
    // places write its value exactly once it's past 2^-8; smaller values round to 0 anyway at 2 places.
    let exact = format!("{:.80}", x.abs());
    let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits_out: Vec<u8> = whole
        .bytes()
        .chain(fraction.bytes().take(digits))
        .map(|b| b - b'0')
        .collect();
    let rest = &fraction.as_bytes()[digits.min(fraction.len())..];
    // Half or more of the next place rounds up (n/10^f − x as close to 0 as can be; on a tie, the larger n).
    if rest.first().is_some_and(|d| *d >= b'5') {
        let mut i = digits_out.len();
        loop {
            if i == 0 {
                digits_out.insert(0, 1);
                break;
            }
            i -= 1;
            if digits_out[i] == 9 {
                digits_out[i] = 0;
            } else {
                digits_out[i] += 1;
                break;
            }
        }
    }
    let point = digits_out.len() - digits;
    let mut out = String::new();
    let negative = x < 0.0;
    if negative {
        out.push('-');
    }
    for (i, d) in digits_out.iter().enumerate() {
        if i == point && digits > 0 {
            out.push('.');
        }
        out.push((b'0' + d) as char);
    }
    out
}
