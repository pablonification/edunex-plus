//! "Sudah beres" for a Task (`src/core/done.ts`): what the Student put away themselves, kept on this computer
//! (`local.done`) under a key whose facts bring it back when they change (another edit, a moved deadline).
//! Only the Task's two keys are ported; Beranda's other items come with Beranda's own port.

use crate::json::number_to_string;
use crate::models::{DoneEntry, DoneHow, Task};

/// What an entry is kept under: an id, and the facts it holds for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoneKey {
    pub id: String,
    pub facts: String,
}

fn part(v: Option<f64>) -> String {
    v.map(number_to_string).unwrap_or_default()
}

/// The lecturer's edit ("edited"; `edit_at` the edit it's about, else the newest).
pub fn task_edited_key(task: &Task, edit_at: Option<f64>) -> DoneKey {
    DoneKey {
        id: format!("task:{}:edited", number_to_string(task.id)),
        facts: format!("edited|{}", part(edit_at)),
    }
}

/// The Task itself ("due"): handed in another way, not handed in, or handed in by the group.
pub fn task_due_key(task: &Task) -> DoneKey {
    DoneKey {
        id: format!("task:{}", number_to_string(task.id)),
        facts: format!(
            "{}|{}|{}|{}",
            part(task.due_at),
            task.late_allowed,
            task.closed,
            part(task.edited_at)
        ),
    }
}

/// The entry putting this item away now, if any: same id, same facts.
pub fn active_done<'a>(key: &DoneKey, entries: &'a [DoneEntry]) -> Option<&'a DoneEntry> {
    entries
        .iter()
        .find(|e| e.id == key.id && e.facts == key.facts)
}

/// Whether the Student put this Task away themselves, with its facts unchanged.
pub fn task_put_away<'a>(task: &Task, entries: &'a [DoneEntry]) -> Option<&'a DoneEntry> {
    active_done(&task_due_key(task), entries)
}

/// A Task the Student said they won't hand in: filed under Done.
pub fn not_handing_in(task: &Task, entries: &[DoneEntry]) -> bool {
    task_put_away(task, entries).is_some_and(|e| e.how == DoneHow::NotHandingIn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::tests::a_task;

    #[test]
    fn a_tasks_keys_carry_the_facts_that_bring_it_back() {
        let mut t = a_task(95001.0, "PL3032", "Esai");
        t.due_at = Some(1000.0);
        assert_eq!(task_due_key(&t).facts, "1000|false|false|");
        assert_eq!(task_edited_key(&t, Some(5.0)).id, "task:95001:edited");
        let entry = DoneEntry {
            id: "task:95001".into(),
            facts: "1000|false|false|".into(),
            at: 0.0,
            how: DoneHow::NotHandingIn,
        };
        assert!(not_handing_in(&t, std::slice::from_ref(&entry)));
        t.due_at = Some(2000.0);
        assert!(!not_handing_in(&t, &[entry]));
    }
}
