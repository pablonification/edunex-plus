//! What the screens make of a lecturer's edits (`src/core/task-edits.ts`, its reading half): several edits as
//! one, the edit that speaks for the Task now, and the view the Task page and the list read. Making the
//! records (`taskChanges`, `nextEdits`) is the engine's and isn't ported here.

use crate::done::task_edited_key;
use crate::models::{DoneEntry, Task, TaskChange, TaskEdit, TaskFile};
use crate::tasks::edited_after_submit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditState {
    /// No record of the newest edit.
    Unknown,
    /// Nothing compared changed since the version last checked.
    None,
    /// Some did.
    Known,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditView {
    pub state: EditState,
    pub record: Option<TaskEdit>,
    pub records: Vec<TaskEdit>,
    pub changes: Vec<TaskChange>,
    pub checked: Option<DoneEntry>,
    pub after_submit: bool,
}

const ORDER: [&str; 9] = [
    "deadline",
    "opens",
    "instructions",
    "files",
    "title",
    "lateAllowed",
    "fileRequired",
    "group",
    "examKind",
];

pub fn change_kind(change: &TaskChange) -> &'static str {
    match change {
        TaskChange::Deadline { .. } => "deadline",
        TaskChange::Opens { .. } => "opens",
        TaskChange::Instructions { .. } => "instructions",
        TaskChange::Files { .. } => "files",
        TaskChange::Title { .. } => "title",
        TaskChange::LateAllowed { .. } => "lateAllowed",
        TaskChange::FileRequired { .. } => "fileRequired",
        TaskChange::Group { .. } => "group",
        TaskChange::ExamKind { .. } => "examKind",
    }
}

/// Two changes of one kind as one: None when it changed back.
fn merge_one(from: &TaskChange, to: &TaskChange) -> Option<TaskChange> {
    use TaskChange as C;
    Some(match (from, to) {
        (
            C::Instructions {
                before, cut: c1, ..
            },
            C::Instructions { after, cut: c2, .. },
        ) => {
            if before == after {
                return None;
            }
            let cut = (c1.unwrap_or(false) || c2.unwrap_or(false)).then_some(true);
            C::Instructions {
                before: before.clone(),
                after: after.clone(),
                cut,
            }
        }
        (C::Deadline { from: a, .. }, C::Deadline { to: b, .. }) if a == b => return None,
        (C::Deadline { from: a, .. }, C::Deadline { to: b, .. }) => {
            C::Deadline { from: *a, to: *b }
        }
        (C::Opens { from: a, .. }, C::Opens { to: b, .. }) if a == b => return None,
        (C::Opens { from: a, .. }, C::Opens { to: b, .. }) => C::Opens { from: *a, to: *b },
        (C::Title { from: a, .. }, C::Title { to: b, .. }) if a == b => return None,
        (C::Title { from: a, .. }, C::Title { to: b, .. }) => C::Title {
            from: a.clone(),
            to: b.clone(),
        },
        (C::LateAllowed { from: a, .. }, C::LateAllowed { to: b, .. }) if a == b => return None,
        (C::LateAllowed { from: a, .. }, C::LateAllowed { to: b, .. }) => {
            C::LateAllowed { from: *a, to: *b }
        }
        (C::FileRequired { from: a, .. }, C::FileRequired { to: b, .. }) if a == b => return None,
        (C::FileRequired { from: a, .. }, C::FileRequired { to: b, .. }) => {
            C::FileRequired { from: *a, to: *b }
        }
        (C::Group { from: a, .. }, C::Group { to: b, .. }) if a == b => return None,
        (C::Group { from: a, .. }, C::Group { to: b, .. }) => C::Group { from: *a, to: *b },
        (C::ExamKind { from: a, .. }, C::ExamKind { to: b, .. }) if a == b => return None,
        (C::ExamKind { from: a, .. }, C::ExamKind { to: b, .. }) => {
            C::ExamKind { from: *a, to: *b }
        }
        _ => to.clone(),
    })
}

/// Several edits as one (`mergeEdits`): A → B → C reads as A → C; changed and changed back drops out;
/// files added then removed cancel out.
pub fn merge_edits(edits: &[TaskEdit]) -> Vec<TaskChange> {
    let mut ordered: Vec<&TaskEdit> = edits.iter().collect();
    ordered.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut first: Vec<(&'static str, TaskChange)> = Vec::new();
    let mut last: Vec<(&'static str, TaskChange)> = Vec::new();
    // Insertion-ordered, as JS Maps are.
    let mut added: Vec<TaskFile> = Vec::new();
    let mut removed: Vec<TaskFile> = Vec::new();
    for edit in ordered {
        for change in &edit.changes {
            if let TaskChange::Files {
                added: plus,
                removed: minus,
            } = change
            {
                for file in plus {
                    if let Some(i) = removed.iter().position(|f| f.url == file.url) {
                        removed.remove(i);
                    } else if let Some(i) = added.iter().position(|f| f.url == file.url) {
                        added[i] = file.clone();
                    } else {
                        added.push(file.clone());
                    }
                }
                for file in minus {
                    if let Some(i) = added.iter().position(|f| f.url == file.url) {
                        added.remove(i);
                    } else if let Some(i) = removed.iter().position(|f| f.url == file.url) {
                        removed[i] = file.clone();
                    } else {
                        removed.push(file.clone());
                    }
                }
                continue;
            }
            let kind = change_kind(change);
            if !first.iter().any(|(k, _)| *k == kind) {
                first.push((kind, change.clone()));
            }
            match last.iter_mut().find(|(k, _)| *k == kind) {
                Some(slot) => slot.1 = change.clone(),
                None => last.push((kind, change.clone())),
            }
        }
    }
    let mut out = Vec::new();
    for kind in ORDER {
        if kind == "files" {
            if !added.is_empty() || !removed.is_empty() {
                out.push(TaskChange::Files {
                    added: added.clone(),
                    removed: removed.clone(),
                });
            }
            continue;
        }
        let from = first.iter().find(|(k, _)| *k == kind);
        let to = last.iter().find(|(k, _)| *k == kind);
        if let (Some((_, from)), Some((_, to))) = (from, to)
            && let Some(merged) = merge_one(from, to)
        {
            out.push(merged);
        }
    }
    out
}

/// The edit that speaks for a Task now: its newest, or the newest before a re-save that changed nothing.
pub fn speaking_edit(task: &Task, edits: &[TaskEdit]) -> Option<TaskEdit> {
    let edited = task.edited_at?;
    let mut records: Vec<&TaskEdit> = edits
        .iter()
        .filter(|e| e.task_id == task.id && e.at <= edited)
        .collect();
    records.sort_by(|a, b| b.at.total_cmp(&a.at));
    let newest = records.iter().find(|e| e.at == edited)?;
    if !newest.changes.is_empty() {
        return Some((*newest).clone());
    }
    Some(
        records
            .iter()
            .find(|e| !e.changes.is_empty())
            .copied()
            .unwrap_or(newest)
            .clone(),
    )
}

/// A Task's edit as the screens tell it; None while it was never edited (`editView`).
pub fn edit_view(task: &Task, edits: &[TaskEdit], done: &[DoneEntry]) -> Option<EditView> {
    task.edited_at?;
    let mut records: Vec<TaskEdit> = edits
        .iter()
        .filter(|e| e.task_id == task.id)
        .cloned()
        .collect();
    records.sort_by(|a, b| b.at.total_cmp(&a.at));
    let record = speaking_edit(task, edits);
    let key = task_edited_key(task, record.as_ref().map(|r| r.at).or(task.edited_at));
    let checked = done
        .iter()
        .find(|e| e.id == key.id && e.facts == key.facts)
        .cloned();
    let older = done.iter().find(|e| e.id == key.id && e.facts != key.facts);
    let since = older
        .and_then(|e| e.facts.split('|').nth(1))
        .and_then(|n| n.parse::<f64>().ok())
        .filter(|n| n.is_finite())
        .unwrap_or(f64::NEG_INFINITY);
    let newer: Vec<TaskEdit> = records.iter().filter(|e| e.at > since).cloned().collect();
    let changes = merge_edits(&newer);
    Some(EditView {
        state: match (&record, changes.is_empty()) {
            (None, _) => EditState::Unknown,
            (Some(_), true) => EditState::None,
            (Some(_), false) => EditState::Known,
        },
        record,
        records,
        changes,
        checked,
        after_submit: edited_after_submit(task),
    })
}

/// A change only to the title: before hand-in, History alone tells it.
pub fn title_only(changes: &[TaskChange]) -> bool {
    !changes.is_empty()
        && changes
            .iter()
            .all(|c| matches!(c, TaskChange::Title { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::exams::tests::wib;
    use crate::models::DoneHow;
    use crate::tasks::tests::a_task;

    fn edit(iso: &str, changes: Vec<TaskChange>) -> TaskEdit {
        TaskEdit {
            task_id: 117001.0,
            at: wib(iso),
            since: None,
            seen_at: 0.0,
            changes,
        }
    }

    #[test]
    fn several_edits_read_as_one() {
        let (d1, d2, d3) = (
            wib("2026-10-09T23:59:00"),
            wib("2026-10-12T23:59:00"),
            wib("2026-10-14T23:59:00"),
        );
        let file = TaskFile {
            name: "brief.pdf".into(),
            url: "u".into(),
        };
        let merged = merge_edits(&[
            edit(
                "2026-10-07T10:00:00",
                vec![
                    TaskChange::Deadline {
                        from: Some(d1),
                        to: Some(d2),
                    },
                    TaskChange::Instructions {
                        before: "A".into(),
                        after: "B".into(),
                        cut: None,
                    },
                    TaskChange::Files {
                        added: vec![file.clone()],
                        removed: vec![],
                    },
                ],
            ),
            edit(
                "2026-10-08T10:00:00",
                vec![
                    TaskChange::Deadline {
                        from: Some(d2),
                        to: Some(d3),
                    },
                    TaskChange::Instructions {
                        before: "B".into(),
                        after: "C".into(),
                        cut: None,
                    },
                    TaskChange::LateAllowed {
                        from: false,
                        to: true,
                    },
                    TaskChange::Files {
                        added: vec![],
                        removed: vec![file],
                    },
                ],
            ),
            edit(
                "2026-10-09T10:00:00",
                vec![TaskChange::LateAllowed {
                    from: true,
                    to: false,
                }],
            ),
        ]);
        assert_eq!(
            merged,
            vec![
                TaskChange::Deadline {
                    from: Some(d1),
                    to: Some(d3)
                },
                TaskChange::Instructions {
                    before: "A".into(),
                    after: "C".into(),
                    cut: None
                },
            ]
        );
    }

    #[test]
    fn a_view_unknown_none_known_and_checked() {
        let mut t = a_task(117001.0, "II4091", "Tugas 01 Bab I");
        assert_eq!(edit_view(&t, &[], &[]), None);
        t.edited_at = Some(wib("2026-10-08T10:00:00"));
        assert_eq!(edit_view(&t, &[], &[]).unwrap().state, EditState::Unknown);
        let none = [edit("2026-10-08T10:00:00", vec![])];
        assert_eq!(edit_view(&t, &none, &[]).unwrap().state, EditState::None);
        let records = [
            edit(
                "2026-10-07T10:00:00",
                vec![TaskChange::Deadline {
                    from: Some(1.0),
                    to: Some(2.0),
                }],
            ),
            edit(
                "2026-10-08T10:00:00",
                vec![TaskChange::Title {
                    from: "A".into(),
                    to: "B".into(),
                }],
            ),
        ];
        let kinds: Vec<&str> = edit_view(&t, &records, &[])
            .unwrap()
            .changes
            .iter()
            .map(change_kind)
            .collect();
        assert_eq!(kinds, ["deadline", "title"]);
        // The first edit was checked: only the second is news.
        let key = task_edited_key(&t, Some(wib("2026-10-07T10:00:00")));
        let first = [DoneEntry {
            id: key.id,
            facts: key.facts,
            at: 0.0,
            how: DoneHow::Checked,
        }];
        let view = edit_view(&t, &records, &first).unwrap();
        assert_eq!(view.state, EditState::Known);
        assert!(view.checked.is_none());
        assert!(title_only(&view.changes));
        // A re-save that changed nothing doesn't hide the change before it.
        t.edited_at = Some(wib("2026-10-09T10:00:00"));
        let mut resaved = records.to_vec();
        resaved.push(edit("2026-10-09T10:00:00", vec![]));
        let view = edit_view(&t, &resaved, &[]).unwrap();
        assert_eq!(view.state, EditState::Known);
        assert_eq!(view.record.map(|r| r.at), Some(wib("2026-10-08T10:00:00")));
    }
}
