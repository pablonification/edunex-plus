//! What Edunex's source needs from `src/core` that `crates/core` doesn't have yet, copied here privately
//! until the shared helpers move into core: a Task's status at a moment (`core/tasks.ts`), what a lecturer's
//! edit changed (`core/task-edits.ts`), an HTML text's words (`core/course-materials.ts`), the files an
//! answer takes (`core/actions/tasks.ts`), and SHA-256 (`engine/platform/hash.ts`).

use edunex_core::models::{Task, TaskChange, TaskEdit, TaskFile, TaskStatus};
use regex::Regex;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The bits of a Task its status comes from (`StatusFacts`).
pub struct StatusFacts<'a> {
    pub sent: Option<bool>,
    pub reviewed: bool,
    pub handed_back: bool,
    pub closed: bool,
    pub due_at: Option<f64>,
    pub late_allowed: bool,
    pub score: Option<f64>,
    _task: std::marker::PhantomData<&'a ()>,
}

impl<'a> StatusFacts<'a> {
    pub fn of(task: &'a Task) -> Self {
        let answer = task.answer.as_ref();
        Self {
            sent: answer.map(|a| a.sent),
            reviewed: answer.is_some_and(|a| a.reviewed_at.is_some()),
            handed_back: answer.is_some_and(|a| matches!(a.handed_back, Some(Some(_)))),
            closed: task.closed,
            due_at: task.due_at,
            late_allowed: task.late_allowed,
            score: task.score,
            _task: std::marker::PhantomData,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sent: Option<bool>,
        reviewed: bool,
        handed_back: bool,
        closed: bool,
        due_at: Option<f64>,
        late_allowed: bool,
        score: Option<f64>,
    ) -> Self {
        Self {
            sent,
            reviewed,
            handed_back,
            closed,
            due_at,
            late_allowed,
            score,
            _task: std::marker::PhantomData,
        }
    }
}

/// `taskStatus`: only the submit bit means handed in; the dates and Edunex's state say the rest.
pub fn task_status(facts: &StatusFacts, now: f64) -> TaskStatus {
    if facts.sent == Some(true) {
        return if facts.reviewed && facts.score.is_none() {
            TaskStatus::InReview
        } else {
            TaskStatus::Submitted
        };
    }
    let past_due = facts.due_at.is_some_and(|due| now > due);
    if facts.closed || (past_due && !facts.late_allowed) {
        return TaskStatus::Closed;
    }
    if facts.handed_back {
        return TaskStatus::Returned;
    }
    if past_due {
        return TaskStatus::Overdue;
    }
    if facts.sent.is_some() {
        TaskStatus::Draft
    } else {
        TaskStatus::NotStarted
    }
}

/// `isOpenStatus`: still to hand in.
pub fn is_open_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::NotStarted | TaskStatus::Draft | TaskStatus::Overdue | TaskStatus::Returned
    )
}

/// `takesAnswers`: the Student can hand in right now.
pub fn takes_answers(task: &Task, now: f64) -> bool {
    is_open_status(task_status(&StatusFacts::of(task), now))
        && !task.opens_at.is_some_and(|opens| now < opens)
}

/// `byDeadline`: soonest deadline first, Tasks without one last, then by id.
pub fn by_deadline(a: &Task, b: &Task) -> Ordering {
    const LAST: f64 = 9_007_199_254_740_991.0;
    let difference = a.due_at.unwrap_or(LAST) - b.due_at.unwrap_or(LAST);
    let difference = if difference == 0.0 || difference.is_nan() {
        a.id - b.id
    } else {
        difference
    };
    difference.partial_cmp(&0.0).unwrap_or(Ordering::Equal)
}

// ---------------------------------------------------------------- what an edit changed (core/task-edits.ts)

const PER_TASK: usize = 3;
const KEPT: usize = 300;
const TEXT_CAP: usize = 20_000;
const FILES_CAP: usize = 50;

/// `normalText`: runs of spaces are one, blank lines at most one, none at the ends (JavaScript's `\s`).
pub fn normal_text(text: &str) -> String {
    use crate::html::is_js_space;
    // [^\S\n]+ → " ".
    let mut spaced = String::with_capacity(text.len());
    let mut run = false;
    for c in text.chars() {
        if c != '\n' && is_js_space(c) {
            if !run {
                spaced.push(' ');
            }
            run = true;
        } else {
            run = false;
            spaced.push(c);
        }
    }
    // / ?\n ?/ → "\n", then \n{3,} → "\n\n".
    let mut lines = String::with_capacity(spaced.len());
    let chars: Vec<char> = spaced.chars().collect();
    let mut at = 0;
    let mut newlines = 0;
    while at < chars.len() {
        let c = chars[at];
        if c == ' ' && chars.get(at + 1) == Some(&'\n') {
            at += 1;
            continue;
        }
        if c == '\n' {
            newlines += 1;
            if newlines <= 2 {
                lines.push('\n');
            }
            at += 1;
            if chars.get(at) == Some(&' ') {
                at += 1;
            }
            continue;
        }
        newlines = 0;
        lines.push(c);
        at += 1;
    }
    crate::html::js_trim(&lines).to_string()
}

fn capped(text: String) -> (String, bool) {
    // `text.slice(0, TEXT_CAP)` counts UTF-16 code units.
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() > TEXT_CAP {
        (String::from_utf16_lossy(&units[..TEXT_CAP]), true)
    } else {
        (text, false)
    }
}

fn file_change(before: &[TaskFile], after: &[TaskFile]) -> Option<TaskChange> {
    let added: Vec<TaskFile> = after
        .iter()
        .filter(|file| !before.iter().any(|had| had.url == file.url))
        .cloned()
        .collect();
    let removed: Vec<TaskFile> = before
        .iter()
        .filter(|file| !after.iter().any(|has| has.url == file.url))
        .cloned()
        .collect();
    if added.is_empty() && removed.is_empty() {
        return None;
    }
    Some(TaskChange::Files {
        added: added.into_iter().take(FILES_CAP).collect(),
        removed: removed.into_iter().take(FILES_CAP).collect(),
    })
}

/// `taskChanges`: what differs between two copies of a Task, in the order a reader wants it.
pub fn task_changes(old: &Task, next: &Task, text_of: &dyn Fn(&str) -> String) -> Vec<TaskChange> {
    let mut changes = Vec::new();
    if old.due_at != next.due_at {
        changes.push(TaskChange::Deadline {
            from: old.due_at,
            to: next.due_at,
        });
    }
    if old.opens_at != next.opens_at {
        changes.push(TaskChange::Opens {
            from: old.opens_at,
            to: next.opens_at,
        });
    }
    let before = normal_text(&text_of(&old.instructions));
    let after = normal_text(&text_of(&next.instructions));
    if before != after {
        let (was, was_cut) = capped(before);
        let (now, now_cut) = capped(after);
        changes.push(TaskChange::Instructions {
            before: was,
            after: now,
            cut: (was_cut || now_cut).then_some(true),
        });
    }
    if let Some(files) = file_change(&old.files, &next.files) {
        changes.push(files);
    }
    if old.title != next.title {
        changes.push(TaskChange::Title {
            from: old.title.clone(),
            to: next.title.clone(),
        });
    }
    if old.late_allowed != next.late_allowed {
        changes.push(TaskChange::LateAllowed {
            from: old.late_allowed,
            to: next.late_allowed,
        });
    }
    if old.file_required != next.file_required {
        changes.push(TaskChange::FileRequired {
            from: old.file_required,
            to: next.file_required,
        });
    }
    if let (Some(from), Some(to)) = (old.group, next.group)
        && from != to
    {
        changes.push(TaskChange::Group { from, to });
    }
    if old.kind != next.kind {
        changes.push(TaskChange::ExamKind {
            from: old.kind,
            to: next.kind,
        });
    }
    changes
}

/// `nextEdits`: one more record for each Task whose edit time moved, against the copy kept until now; newest
/// first, 3 per Task, 300 at most, none for a Task that's gone.
pub fn next_edits(
    edits: &[TaskEdit],
    stored: &[Task],
    tasks: &[Task],
    now: f64,
    text_of: &dyn Fn(&str) -> String,
) -> Vec<TaskEdit> {
    let before: HashMap<u64, &Task> = stored.iter().map(|t| (t.id.to_bits(), t)).collect();
    let mut fresh = Vec::new();
    for task in tasks {
        let Some(old) = before.get(&task.id.to_bits()) else {
            continue;
        };
        let Some(edited) = task.edited_at else {
            continue;
        };
        if Some(edited) == old.edited_at {
            continue;
        }
        fresh.push(TaskEdit {
            task_id: task.id,
            at: edited,
            since: old.edited_at.or(old.posted_at),
            seen_at: now,
            changes: task_changes(old, task, text_of),
        });
    }
    let mut all: Vec<TaskEdit> = fresh.clone();
    all.extend(
        edits
            .iter()
            .filter(|edit| {
                tasks.iter().any(|t| t.id == edit.task_id)
                    && !fresh
                        .iter()
                        .any(|f| f.task_id == edit.task_id && f.at == edit.at)
            })
            .cloned(),
    );
    all.sort_by(|a, b| {
        let d = b.at - a.at;
        let d = if d == 0.0 { a.task_id - b.task_id } else { d };
        d.partial_cmp(&0.0).unwrap_or(Ordering::Equal)
    });
    let mut per_task: HashMap<u64, usize> = HashMap::new();
    let mut kept = Vec::new();
    for edit in all {
        let count = per_task.entry(edit.task_id.to_bits()).or_default();
        if *count >= PER_TASK || kept.len() >= KEPT {
            continue;
        }
        *count += 1;
        kept.push(edit);
    }
    kept
}

// ---------------------------------------------------------------- an HTML text's words (core/course-materials.ts)

static SCRIPTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<script(?-u:\b).*?</script>|<style(?-u:\b).*?</style>").unwrap()
});
static AMP: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)&amp;").unwrap());
static LT: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)&lt;").unwrap());
static GT: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)&gt;").unwrap());
static QUOT: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?i)&quot;").unwrap());
static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
static NBSP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)&nbsp;|&#160;").unwrap());
static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#([0-9]+);").unwrap());

/// `htmlText`: an HTML text's words, its markup gone, its spaces collapsed.
pub fn html_text(html: &str) -> String {
    let text = SCRIPTS.replace_all(html, " ");
    let text = TAGS.replace_all(&text, " ");
    let text = NBSP.replace_all(&text, " ");
    let text = AMP.replace_all(&text, "&");
    let text = LT.replace_all(&text, "<");
    let text = GT.replace_all(&text, ">");
    let text = QUOT.replace_all(&text, "\"");
    let text = CODE.replace_all(&text, |caps: &regex::Captures| {
        let code: f64 = caps[1].parse().unwrap_or(0.0);
        if code > 0.0 && code <= 1_114_111.0 {
            let code = code as u32;
            match char::from_u32(code) {
                Some(c) => c.to_string(),
                // A lone surrogate: JavaScript keeps it; it is no word anyway.
                None => "\u{fffd}".to_string(),
            }
        } else {
            " ".to_string()
        }
    });
    crate::html::clean(&text)
}

// ---------------------------------------------------------------- the files an answer takes (core/actions/tasks.ts)

/// The biggest file the app hands in: 100 MB, as Edunex's uploader says.
pub const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;
const ANSWER_FILE_TYPES: [&str; 12] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "zip", "rar", "jpg", "jpeg", "png",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileProblem {
    Type,
    Size,
}

/// `answerFileProblem`: why Edunex wouldn't take a file in an answer.
pub fn answer_file_problem(name: &str, size: usize) -> Option<FileProblem> {
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_alphanumeric()))
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if !ANSWER_FILE_TYPES.contains(&ext.as_str()) {
        return Some(FileProblem::Type);
    }
    (size > MAX_UPLOAD_BYTES).then_some(FileProblem::Size)
}

// ---------------------------------------------------------------- SHA-256 (engine/platform/hash.ts)

/// SHA-256 of `data`, in hex.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut message = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bits.to_be_bytes());
    for block in message.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

// ---------------------------------------------------------------- JavaScript's Number()

/// `Number(text)`: spaces around are fine, nothing is 0, "0x…" is hex; anything else unreadable is NaN.
pub fn js_number_of_str(text: &str) -> f64 {
    let text = crate::html::js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    let radix = |digits: &str, radix: u32| -> f64 {
        if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
            return f64::NAN;
        }
        digits.chars().fold(0.0, |acc, c| {
            acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
        })
    };
    match text.get(..2) {
        Some("0x" | "0X") => return radix(&text[2..], 16),
        Some("0o" | "0O") => return radix(&text[2..], 8),
        Some("0b" | "0B") => return radix(&text[2..], 2),
        _ => {}
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned == "Infinity" {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    // What Rust reads beyond JavaScript's numerals ("inf", "nan") isn't a number here.
    if !unsigned
        .bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return f64::NAN;
    }
    text.parse().unwrap_or(f64::NAN)
}

/// `Number(value)` for a JSON value: null is 0, true 1, a string as [`js_number_of_str`].
pub fn js_number(value: &serde_json::Value) -> f64 {
    use serde_json::Value;
    match value {
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js_number_of_str(s),
        _ => f64::NAN,
    }
}

/// JavaScript's `String(n)`.
pub fn js_string(n: f64) -> String {
    edunex_core::json::number_to_string(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_as_node_writes_it() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn words_of_html() {
        assert_eq!(html_text("<p>&nbsp;</p><p><br></p>"), "");
        assert_eq!(
            html_text("<p>Lihat <strong>lampiran</strong></p>"),
            "Lihat lampiran"
        );
        assert_eq!(html_text("a<script>x</script>b &AMP; &#65;"), "a b & A");
    }

    #[test]
    fn normal_text_as_a_reader_sees_it() {
        assert_eq!(normal_text("  a  \t b \n\n\n\n c \n"), "a b\n\nc");
    }

    #[test]
    fn answer_files() {
        assert_eq!(answer_file_problem("a.PDF", 1), None);
        assert_eq!(answer_file_problem("a.mp4", 1), Some(FileProblem::Type));
        assert_eq!(answer_file_problem("pdf", 1), Some(FileProblem::Type));
        assert_eq!(
            answer_file_problem("a.zip", MAX_UPLOAD_BYTES + 1),
            Some(FileProblem::Size)
        );
    }
}
