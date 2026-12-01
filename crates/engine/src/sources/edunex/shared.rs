//! What Edunex's source needs from `src/core` that `crates/core` doesn't have yet, copied here privately
//! until the shared helpers move into core: a Task's status at a moment (`core/tasks.ts`), what a lecturer's
//! edit changed (`core/task-edits.ts`) and the files an answer takes (`core/actions/tasks.ts`). An HTML
//! text's words, SHA-256 and JavaScript's `Number` are `crates/core`'s.

use edunex_core::models::{Task, TaskChange, TaskEdit, TaskFile, TaskStatus};
use std::cmp::Ordering;
use std::collections::HashMap;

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

#[cfg(test)]
mod tests {
    use super::*;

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
