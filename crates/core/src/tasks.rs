//! What a Task's facts mean at a moment (`src/core/tasks.ts`): its true status, whether Edunex still takes
//! an answer, what Edunex itself doesn't say (edited after the Student handed in, a short window), its history,
//! and the attendance window a hand-in counts for. Status comes only from the answer's submit bit and the
//! Task's own dates and state, never from a draft's timestamps.

use crate::models::{PresenceSession, Task, TaskEdit, TaskModule, TaskStatus};
use regex::Regex;
use std::sync::LazyLock;

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;

/// Open for answers less than this long: a short window, often posted during class.
pub const SHORT_WINDOW_MS: f64 = 6.0 * HOUR;

pub fn task_status(task: &Task, now: f64) -> TaskStatus {
    let answer = task.answer.as_ref();
    // Only the submit bit means handed in. In review: the lecturer took it up and no score shows yet.
    if let Some(a) = answer
        && a.sent
    {
        return if a.reviewed_at.is_some() && task.score.is_none() {
            TaskStatus::InReview
        } else {
            TaskStatus::Submitted
        };
    }
    let past_due = task.due_at.is_some_and(|due| now > due);
    if task.closed || (past_due && !task.late_allowed) {
        return TaskStatus::Closed;
    }
    // Handed back says more than late: the Student is to work on it again.
    if answer.is_some_and(|a| matches!(a.handed_back, Some(Some(_)))) {
        return TaskStatus::Returned;
    }
    if past_due {
        return TaskStatus::Overdue;
    }
    if answer.is_some() {
        TaskStatus::Draft
    } else {
        TaskStatus::NotStarted
    }
}

/// Still to hand in: not started, a draft, handed back, or late but still taken.
pub fn is_open_status(status: TaskStatus) -> bool {
    matches!(
        status,
        TaskStatus::NotStarted | TaskStatus::Draft | TaskStatus::Overdue | TaskStatus::Returned
    )
}

/// Past its deadline while still taking answers: whatever goes in now is late.
pub fn is_late(task: &Task, now: f64) -> bool {
    match task_status(task, now) {
        TaskStatus::Overdue => true,
        TaskStatus::Returned => task.due_at.is_some_and(|due| now > due),
        _ => false,
    }
}

/// Not open for answers yet: Edunex takes them from `opensAt` on.
pub fn not_open_yet(task: &Task, now: f64) -> bool {
    task.opens_at.is_some_and(|at| now < at)
}

/// Whether the Student can hand in right now.
pub fn takes_answers(task: &Task, now: f64) -> bool {
    is_open_status(task_status(task, now)) && !not_open_yet(task, now)
}

/// How long the Task is open for answers, when that's a short window.
pub fn short_window(task: &Task) -> Option<f64> {
    let window = task.due_at? - task.opens_at?;
    (window > 0.0 && window < SHORT_WINDOW_MS).then_some(window)
}

/// When Edunex says the answer was handed in; None for a draft, whatever its timestamps say.
pub fn submitted_at(task: &Task) -> Option<f64> {
    task.answer
        .as_ref()
        .filter(|a| a.sent)
        .and_then(|a| a.sent_at)
}

/// The lecturer changed the Task after the Student handed it in.
pub fn edited_after_submit(task: &Task) -> bool {
    match (task.edited_at, submitted_at(task)) {
        (Some(edited), Some(sent)) => edited > sent,
        _ => false,
    }
}

/// When a lecturer handed the answer back; None unless it's back with the Student now.
pub fn handed_back_at(task: &Task) -> Option<f64> {
    let answer = task.answer.as_ref().filter(|a| !a.sent)?;
    match &answer.handed_back {
        Some(Some(back)) => Some(back.at),
        _ => None,
    }
}

/// The Task's page on Edunex's website, as Edunex's own notifications link it.
pub fn edunex_task_url(task_id: f64) -> String {
    format!(
        "{}/assignment/take/{}",
        crate::links::EDUNEX_WEB,
        crate::json::number_to_string(task_id)
    )
}

static NUMBERED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^modul(?:e)?\s*0*(\d+)$").unwrap());

/// The module's own name, unless it only repeats its number ("Module 06" for module 6).
pub fn module_name(module: &TaskModule) -> Option<&str> {
    if module.name.is_empty() {
        return None;
    }
    if let Some(c) = NUMBERED.captures(&module.name)
        && c[1].parse::<f64>().ok() == Some(module.index)
    {
        return None;
    }
    Some(&module.name)
}

// ---------------------------------------------------------------- history

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryKind {
    Posted,
    Opens,
    Edited,
    Draft,
    Submitted,
    HandedBack,
    Deadline,
}

impl HistoryKind {
    /// Its word's key (`history.<kind>`).
    pub fn key(self) -> &'static str {
        match self {
            HistoryKind::Posted => "history.posted",
            HistoryKind::Opens => "history.opens",
            HistoryKind::Edited => "history.edited",
            HistoryKind::Draft => "history.draft",
            HistoryKind::Submitted => "history.submitted",
            HistoryKind::HandedBack => "history.handedBack",
            HistoryKind::Deadline => "history.deadline",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryStep {
    pub kind: HistoryKind,
    pub at: f64,
    /// An edit's record; `Some(None)`: an edit the app didn't see happen, so what changed isn't known.
    pub edit: Option<Option<TaskEdit>>,
}

/// The Task's own timeline from Edunex's timestamps (`taskHistory`): posted, opens, each edit, draft saved,
/// submitted, handed back, deadline. Steps that repeat another are left out.
pub fn task_history(task: &Task, edits: &[TaskEdit]) -> Vec<HistoryStep> {
    let mut steps = Vec::new();
    let step = |kind, at| HistoryStep {
        kind,
        at,
        edit: None,
    };
    let back_at = handed_back_at(task);
    let sent_at = submitted_at(task).or_else(|| {
        back_at.and_then(|_| match task.answer.as_ref().map(|a| &a.handed_back) {
            Some(Some(Some(back))) => back.sent_at,
            _ => None,
        })
    });
    if let Some(at) = task.posted_at {
        steps.push(step(HistoryKind::Posted, at));
    }
    if let Some(at) = task.opens_at
        && task
            .posted_at
            .is_none_or(|posted| (at - posted).abs() > HOUR)
    {
        steps.push(step(HistoryKind::Opens, at));
    }
    let seen: Vec<&TaskEdit> = edits.iter().filter(|e| e.task_id == task.id).collect();
    for edit in &seen {
        steps.push(HistoryStep {
            kind: HistoryKind::Edited,
            at: edit.at,
            edit: Some(Some((*edit).clone())),
        });
    }
    if let Some(at) = task.edited_at
        && !seen.iter().any(|e| e.at == at)
    {
        steps.push(HistoryStep {
            kind: HistoryKind::Edited,
            at,
            edit: Some(None),
        });
    }
    if let Some(draft) = task.answer.as_ref().and_then(|a| a.created_at)
        && sent_at.is_none_or(|sent| sent - draft > 5.0 * MINUTE)
    {
        steps.push(step(HistoryKind::Draft, draft));
    }
    if let Some(at) = sent_at {
        steps.push(step(HistoryKind::Submitted, at));
    }
    if let Some(at) = back_at {
        steps.push(step(HistoryKind::HandedBack, at));
    }
    if let Some(at) = task.due_at {
        steps.push(step(HistoryKind::Deadline, at));
    }
    // A stable sort, as Array.prototype.sort is.
    steps.sort_by(|a, b| a.at.total_cmp(&b.at));
    steps
}

// ---------------------------------------------------------------- attendance

/// The Presence session links this Task: handing it in is the attendance (Answer Assignment).
fn counts_task(session: &PresenceSession, task: &Task) -> bool {
    let id = crate::json::number_to_string(task.id);
    session
        .counts_by
        .iter()
        .any(|link| link.kind == "assignment" && link.id == id)
}

/// The window, not closed yet, that a Task's hand-in counts as attendance for; the soonest (`attendanceWindow`).
pub fn attendance_window<'a>(
    task: &Task,
    sessions: &'a [PresenceSession],
    now: f64,
) -> Option<&'a PresenceSession> {
    sessions
        .iter()
        .filter(|s| s.closes_at > now && counts_task(s, task))
        .min_by(|a, b| a.opens_at.total_cmp(&b.opens_at))
}

/// The session a Task's hand-in counts for, open, closed or to come: the soonest still open, else the latest.
pub fn attendance_session<'a>(
    task: &Task,
    sessions: &'a [PresenceSession],
    now: f64,
) -> Option<&'a PresenceSession> {
    let mut mine: Vec<&PresenceSession> =
        sessions.iter().filter(|s| counts_task(s, task)).collect();
    mine.sort_by(|a, b| a.opens_at.total_cmp(&b.opens_at));
    mine.iter()
        .find(|s| s.closes_at > now)
        .or(mine.last())
        .copied()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttendanceOutcome {
    Counted,
    Outside,
}

/// What handing in did for attendance, once it's handed in (`attendanceResult`).
pub fn attendance_result<'a>(
    task: &Task,
    sessions: &'a [PresenceSession],
    now: f64,
) -> Option<(AttendanceOutcome, &'a PresenceSession)> {
    let sent = submitted_at(task)?;
    let session = attendance_session(task, sessions, now)?;
    if session.recorded.as_ref().is_some_and(|r| r.present) {
        return Some((AttendanceOutcome::Counted, session));
    }
    let inside = sent >= session.opens_at && sent <= session.closes_at;
    Some((
        if inside {
            AttendanceOutcome::Counted
        } else {
            AttendanceOutcome::Outside
        },
        session,
    ))
}

// ---------------------------------------------------------------- the file asked for

/// Edunex's HTML as plain text (`htmlText` in course-materials.ts).
pub fn html_text(html: &str) -> String {
    static SCRIPT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<script\b.*?</script>|<style\b.*?</style>").unwrap());
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    static CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"&#(\d+);").unwrap());
    static SPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    let text = SCRIPT.replace_all(html, " ");
    let text = TAG.replace_all(&text, " ");
    let text = Regex::new(r"(?i)&nbsp;|&#160;")
        .unwrap()
        .replace_all(&text, " ")
        .into_owned();
    let text = Regex::new(r"(?i)&amp;").unwrap().replace_all(&text, "&");
    let text = Regex::new(r"(?i)&lt;").unwrap().replace_all(&text, "<");
    let text = Regex::new(r"(?i)&gt;").unwrap().replace_all(&text, ">");
    let text = Regex::new(r"(?i)&quot;").unwrap().replace_all(&text, "\"");
    let text = CODE.replace_all(&text, |c: &regex::Captures| {
        c[1].parse::<u32>()
            .ok()
            .filter(|n| *n > 0)
            .and_then(char::from_u32)
            .map_or(" ".to_string(), String::from)
    });
    SPACE.replace_all(&text, " ").trim().to_string()
}

/// The file type the instructions ask for ("format .pdf", "dalam bentuk PDF"): "pdf", or None.
pub fn required_file_type(instructions: &str) -> Option<String> {
    static HIT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:format|bentuk|berupa|tipe|jenis|type|ekstensi|as an?|as)\s+(?:file\s+|berkas\s+)?\.?(pdf|docx?|zip|pptx?|xlsx?|ipynb)\b").unwrap()
    });
    HIT.captures(&html_text(instructions))
        .map(|c| c[1].to_lowercase())
}

/// The file name the lecturer asks for, when the instructions quote one.
pub fn naming_pattern(instructions: &str) -> Option<String> {
    static ASKS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(nama|penamaan|name|naming|format)\b").unwrap());
    static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new("(?i)[\"'‘’“”`]([^\"'‘’“”`\\n]{3,80}?\\.(?:pdf|docx?|zip|rar|pptx?|xlsx?|ipynb|py))[\"'‘’“”`]").unwrap()
    });
    let text = html_text(instructions);
    if !ASKS.is_match(&text) {
        return None;
    }
    QUOTED.captures(&text).map(|c| c[1].trim().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::models::{TaskAnswer, TaskAnswerHandedBack, TaskKind};

    pub(crate) fn a_task(id: f64, code: &str, title: &str) -> Task {
        Task {
            id,
            course_code: code.into(),
            course_id: 1.0,
            module_id: None,
            title: title.into(),
            status: TaskStatus::NotStarted,
            opens_at: None,
            due_at: None,
            score: None,
            module: None,
            kind: TaskKind::Task,
            instructions: String::new(),
            files: vec![],
            file_required: false,
            late_allowed: false,
            closed: false,
            answer: None,
            posted_at: None,
            edited_at: None,
            group: None,
        }
    }

    fn answer(sent: bool, at: f64) -> TaskAnswer {
        TaskAnswer {
            id: 1.0,
            sent,
            text: None,
            files: vec![],
            created_at: Some(at),
            updated_at: Some(at),
            sent_at: sent.then_some(at),
            reviewed_at: None,
            note: None,
            handed_back: None,
        }
    }

    #[test]
    fn past_its_deadline_overdue_while_late_is_allowed_closed_when_not() {
        let mut t = a_task(1.0, "II4091", "Bab II");
        t.due_at = Some(1000.0);
        assert_eq!(task_status(&t, 500.0), TaskStatus::NotStarted);
        assert_eq!(task_status(&t, 2000.0), TaskStatus::Closed);
        t.late_allowed = true;
        assert_eq!(task_status(&t, 2000.0), TaskStatus::Overdue);
        assert!(is_late(&t, 2000.0));
        t.closed = true;
        assert_eq!(task_status(&t, 500.0), TaskStatus::Closed);
    }

    #[test]
    fn a_draft_is_never_a_submission_whatever_its_timestamps_say() {
        let mut t = a_task(1.0, "II4091", "Bab II");
        t.answer = Some(answer(false, 100.0));
        assert_eq!(task_status(&t, 500.0), TaskStatus::Draft);
        assert_eq!(submitted_at(&t), None);
        t.answer = Some(answer(true, 100.0));
        assert_eq!(task_status(&t, 500.0), TaskStatus::Submitted);
        assert_eq!(submitted_at(&t), Some(100.0));
    }

    #[test]
    fn an_answer_in_review_then_the_score() {
        let mut t = a_task(1.0, "II4091", "Bab II");
        let mut a = answer(true, 100.0);
        a.reviewed_at = Some(200.0);
        t.answer = Some(a);
        assert_eq!(task_status(&t, 500.0), TaskStatus::InReview);
        t.score = Some(90.0);
        assert_eq!(task_status(&t, 500.0), TaskStatus::Submitted);
    }

    #[test]
    fn handed_back_is_back_with_the_student_late_or_not() {
        let mut t = a_task(1.0, "II4091", "Bab II");
        t.due_at = Some(1000.0);
        t.late_allowed = true;
        let mut a = answer(false, 100.0);
        a.handed_back = Some(Some(TaskAnswerHandedBack {
            at: 300.0,
            sent_at: Some(100.0),
        }));
        t.answer = Some(a);
        assert_eq!(task_status(&t, 500.0), TaskStatus::Returned);
        assert!(!is_late(&t, 500.0));
        assert!(is_late(&t, 2000.0));
        assert_eq!(handed_back_at(&t), Some(300.0));
        let kinds: Vec<HistoryKind> = task_history(&t, &[]).iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            [
                HistoryKind::Submitted,
                HistoryKind::HandedBack,
                HistoryKind::Deadline
            ]
        );
    }

    #[test]
    fn history_leaves_out_steps_that_repeat_another() {
        let mut t = a_task(1.0, "II4091", "Bab II");
        t.posted_at = Some(0.0);
        t.opens_at = Some(30.0 * MINUTE);
        t.due_at = Some(100.0 * HOUR);
        t.edited_at = Some(2.0 * HOUR);
        t.answer = Some(answer(true, 3.0 * HOUR));
        let steps = task_history(&t, &[]);
        let kinds: Vec<HistoryKind> = steps.iter().map(|s| s.kind).collect();
        // Opening as it's posted and a draft on the way to submitting aren't steps of their own.
        assert_eq!(
            kinds,
            [
                HistoryKind::Posted,
                HistoryKind::Edited,
                HistoryKind::Submitted,
                HistoryKind::Deadline
            ]
        );
        assert_eq!(steps[1].edit, Some(None));
        assert!(edited_after_submit(&t) == false);
    }

    #[test]
    fn a_short_window_and_not_open_yet() {
        let mut t = a_task(1.0, "KU5014", "Problem Solving");
        t.opens_at = Some(0.0);
        t.due_at = Some(3.0 * HOUR);
        assert_eq!(short_window(&t), Some(3.0 * HOUR));
        t.due_at = Some(7.0 * HOUR);
        assert_eq!(short_window(&t), None);
        assert!(not_open_yet(&t, -1.0));
        assert!(!takes_answers(&t, -1.0));
        assert!(takes_answers(&t, 1.0));
    }

    #[test]
    fn a_module_named_only_by_its_number_has_no_name() {
        let m = |index: f64, name: &str| TaskModule {
            index,
            name: name.into(),
        };
        assert_eq!(module_name(&m(6.0, "Module 06")), None);
        assert_eq!(module_name(&m(6.0, "Modul 6")), None);
        assert_eq!(module_name(&m(5.0, "Module 06")), Some("Module 06"));
        assert_eq!(module_name(&m(5.0, "Tugas")), Some("Tugas"));
        assert_eq!(module_name(&m(5.0, "")), None);
    }

    #[test]
    fn the_file_asked_for() {
        assert_eq!(
            required_file_type("<p>Kumpulkan dalam bentuk PDF.</p>"),
            Some("pdf".into())
        );
        assert_eq!(required_file_type("<p>Kerjakan.</p>"), None);
        assert_eq!(
            naming_pattern("<p>Penamaan file 'NIM Nama - Tugas 02.pdf'</p>"),
            Some("NIM Nama - Tugas 02.pdf".into())
        );
        assert_eq!(html_text("<p>a&nbsp;&amp;<b>b</b></p>"), "a & b");
    }

    #[test]
    fn the_edunex_page_of_a_task() {
        assert_eq!(
            edunex_task_url(117003.0),
            "https://edunex.itb.ac.id/assignment/take/117003"
        );
    }
}
