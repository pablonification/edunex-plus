//! A Task's page (`TaskScreen` / `TaskPage` in src/app/screens/tasks.tsx): where it sits, when it's due, what
//! Edunex doesn't say (attendance taken by handing it in, a short window, a lecturer's edit), the instructions
//! and the lecturer's files, its history, the hand-in card and the comments. Writing the answer, attaching
//! files and viewing them open in a webview window later: for now their buttons log what they'd do.

pub mod html;
mod slint_task;

pub use slint_task::file as slint_file;

use crate::screens::tasks::rows::{
    Mark, Note, Tone, exam_kind_word, format_score, module_label, status_key,
};
use crate::screens::tasks::world::{Connection, Words, World, facts_label};
use crate::vm::{self, Lang};
use crate::{AppWindow, Route, TaskPage};
use edunex_core::exams::{TakeHomeBy, take_home_of};
use edunex_core::models::{DoneHow, Task, TaskFile, TaskMessageFrom, TaskStatus};
use edunex_core::strings::Var;
use edunex_core::task_edits::{EditState, edit_view, title_only};
use edunex_core::tasks::{
    AttendanceOutcome, HistoryKind, attendance_result, attendance_session, handed_back_at, is_late,
    is_open_status, not_open_yet, required_file_type, short_window, submitted_at, takes_answers,
    task_history, task_status,
};
use html::{Block, blocks, has_words};
use slint::ComponentHandle;
use std::cell::{Cell, RefCell};

const MINUTE: f64 = 60_000.0;
const HOUR: f64 = 60.0 * MINUTE;
const DAY: f64 = 24.0 * HOUR;
/// Before hand-in, a change's notice stays this long unless checked; the quiet "nothing changed" line, a week.
const BEFORE_FOR: f64 = 14.0 * DAY;
const NONE_FOR: f64 = 7.0 * DAY;

/// One fact of the line under the title: "Tenggat Jum, 16 Okt, 23:59 · dalam 8 hari · Boleh terlambat".
#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub text: String,
    pub tone: Tone,
    pub strong: bool,
    /// The clock in front of the deadline.
    pub clock: bool,
}

/// The exam this Task is the take-home of, and how the app knows.
#[derive(Clone, Debug, PartialEq)]
pub struct ExamLink {
    pub label: String,
    pub exam_id: String,
    pub why: String,
}

/// A lecturer's edit, in one line with the way to what changed (`EditNotice`).
#[derive(Clone, Debug, PartialEq)]
pub enum EditNotice {
    /// A box: warning after hand-in (or a deadline pulled in), info before.
    Box {
        warning: bool,
        title: String,
        body: Option<String>,
        see: Option<String>,
        check: String,
        check_said: String,
        open: Option<String>,
    },
    /// Nothing compared changed: a quiet grey line for a week.
    Nothing { text: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileItem {
    pub name: String,
    pub url: String,
    /// "PDF": its kind, on its badge.
    pub badge: String,
    /// Reads in the app's viewer; else it downloads.
    pub viewable: bool,
    pub said: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Done,
    Submitted,
    Warning,
    Ahead,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub title: String,
    pub when: String,
    /// "Apa yang berubah tidak diketahui" under an edit the app didn't see.
    pub note: Option<String>,
    pub dot: Dot,
    /// An edit the app saw: what changed, one plain line each (`ChangeList`), and after hand-in what to do.
    pub changes: Vec<ChangeLine>,
    pub changes_said: Option<String>,
    pub what_to_do: Option<String>,
}

/// One change of an edit: its line on screen, and what a screen reader hears ("→" read as "from … to …").
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeLine {
    pub text: String,
    pub said: String,
    /// "Lihat isinya": the instructions before and after (the compare window isn't drawn yet).
    pub show: Option<String>,
}

/// A date the way History says it: "Jum, 9 Okt, 23:59".
fn stamp(w: &Words, at: f64) -> String {
    format!(
        "{}, {}, {}",
        w.f.weekday_short(at),
        w.f.day_month(at),
        w.f.time(at)
    )
}

/// One edit's changes, one plain line each (`ChangeList`).
pub fn change_lines(w: &Words, changes: &[edunex_core::models::TaskChange]) -> Vec<ChangeLine> {
    use edunex_core::models::{TaskChange as C, TaskKind};
    let from_to = |label: String, from: String, to: String| ChangeLine {
        text: format!("{label}: {from} → {to}"),
        said: format!(
            "{label} {}",
            w.tv(
                "change.fromTo",
                &[("from", Var::Str(from)), ("to", Var::Str(to))]
            )
        ),
        show: None,
    };
    let plain = |text: String| ChangeLine {
        said: text.clone(),
        text,
        show: None,
    };
    let kind = |k: TaskKind| match k {
        TaskKind::Task => String::new(),
        TaskKind::Uts => "UTS".into(),
        TaskKind::Uas => "UAS".into(),
    };
    let names = |files: &[&TaskFile]| {
        let list: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
        w.f.list(&list)
    };
    let mut out = Vec::new();
    for change in changes {
        match change {
            C::Deadline { from, to } => {
                let v =
                    |at: &Option<f64>| at.map_or_else(|| w.t("change.none.value"), |a| stamp(w, a));
                out.push(from_to(w.t("change.deadline"), v(from), v(to)));
            }
            C::Opens { from, to } => {
                let v =
                    |at: &Option<f64>| at.map_or_else(|| w.t("change.rightAway"), |a| stamp(w, a));
                out.push(from_to(w.t("change.opens"), v(from), v(to)));
            }
            C::Title { from, to } => {
                out.push(from_to(w.t("change.title"), from.clone(), to.clone()))
            }
            C::Instructions { .. } => out.push(ChangeLine {
                text: w.t("change.instructions"),
                said: w.t("change.instructions"),
                show: Some(w.t("change.instructions.show")),
            }),
            C::Files { added, removed } => {
                // The same name at a new link: the file was replaced.
                let replaced: Vec<&TaskFile> = added
                    .iter()
                    .filter(|f| removed.iter().any(|old| old.name == f.name))
                    .collect();
                let new: Vec<&TaskFile> = added.iter().filter(|f| !replaced.contains(f)).collect();
                let gone: Vec<&TaskFile> = removed
                    .iter()
                    .filter(|f| !replaced.iter().any(|r| r.name == f.name))
                    .collect();
                for (key, files) in [
                    ("change.fileReplaced", &replaced),
                    ("change.filesAdded", &new),
                    ("change.filesRemoved", &gone),
                ] {
                    if !files.is_empty() {
                        out.push(plain(w.tv(
                            key,
                            &[
                                ("files", Var::Str(names(files))),
                                ("count", Var::from(files.len())),
                            ],
                        )));
                    }
                }
            }
            C::LateAllowed { to, .. } => out.push(plain(w.t(if *to {
                "change.lateOn"
            } else {
                "change.lateOff"
            }))),
            C::FileRequired { to, .. } => out.push(plain(w.t(if *to {
                "change.fileRequiredOn"
            } else {
                "change.fileRequiredOff"
            }))),
            C::Group { to, .. } => out.push(plain(w.t(if *to {
                "change.groupOn"
            } else {
                "change.groupOff"
            }))),
            C::ExamKind { from, to } => out.push(plain(if *to == TaskKind::Task {
                w.tv("change.examKindOff", &[("kind", Var::Str(kind(*from)))])
            } else {
                w.tv("change.examKind", &[("kind", Var::Str(kind(*to)))])
            })),
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct History {
    pub title: String,
    pub shown: bool,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnswerFile {
    pub file: FileItem,
    pub can_preview: bool,
    pub can_download: bool,
    pub can_remove: bool,
    pub preview_said: String,
    pub download_said: String,
    pub remove_said: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Buttons {
    pub draft: String,
    pub submit: String,
    pub draft_primary: bool,
    pub can_save: bool,
    pub can_submit: bool,
    pub explainer: String,
}

/// "Tidak mengumpulkan lewat Edunex? Tandai", or what was marked with Undo.
#[derive(Clone, Debug, PartialEq)]
pub enum MarkLine {
    Ask {
        ask: String,
        menu: String,
        menu_said: String,
        options: Vec<(String, String)>,
    },
    Group {
        ask: String,
        button: String,
    },
    Marked {
        text: String,
        undo: String,
    },
}

/// The hand-in card (`HandIn`).
#[derive(Clone, Debug, PartialEq)]
pub struct HandIn {
    pub status: TaskStatus,
    pub status_label: String,
    pub subtitle: String,
    pub score: Option<(String, String)>,
    pub note: Option<(String, Vec<Block>)>,
    pub answer_label: Option<String>,
    /// The writing box's placeholder, when the answer can be written here.
    pub editor: Option<String>,
    pub saved: Vec<Block>,
    pub files: Vec<AnswerFile>,
    /// "Lampirkan berkas", "Lepas berkas di sini", and the rules ("Wajib unggah berkas · Berkas PDF").
    pub attach: Option<(String, String, Vec<String>)>,
    pub group: Option<(String, String)>,
    pub info: Option<String>,
    pub buttons: Option<Buttons>,
    pub why: Option<(String, Tone)>,
    /// The fix beside the why: "Coba lagi" offline, "Masuk lagi" signed out.
    pub why_fix: Option<String>,
    pub returned: Option<String>,
    pub mark: Option<MarkLine>,
    pub sent: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub initials: String,
    pub name: String,
    pub lecturer: Option<String>,
    pub when: String,
    pub text: Vec<Block>,
    pub mine: bool,
    pub files: Vec<FileItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thread {
    /// The comment box's name, and why it can't send now (offline, signed out).
    pub label: String,
    pub hint: Option<String>,
    pub title: String,
    pub count: Option<usize>,
    pub messages: Vec<Message>,
    pub empty: Option<String>,
    pub placeholder: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskView {
    pub code: String,
    pub color: vm::ColorId,
    pub module: Option<String>,
    pub title: String,
    pub facts: Vec<Fact>,
    pub exam: Option<ExamLink>,
    pub notes: Vec<(Note, Option<String>)>,
    pub edit: Option<EditNotice>,
    pub instructions_title: String,
    pub instructions: Vec<Block>,
    pub no_instructions: Option<String>,
    pub files_title: String,
    pub files: Vec<FileItem>,
    pub history: Option<History>,
    pub open_in_edunex: String,
    pub hand_in: HandIn,
    pub thread: Option<Thread>,
}

/// The page, or why there's none: no such Task (with the way back), or the Tasks still on their way.
#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Task(Box<TaskView>),
    NotFound { title: String, back: String },
    Loading,
}

/// Picks on the page, kept while the app runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaskState {
    pub history_shown: bool,
}

fn file_badge(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| {
            (1..=4).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        .map(str::to_uppercase)
        .unwrap_or_default()
}

/// The kinds the app's viewer reads (`canView`): PDFs, Office files, text, pictures.
fn viewable(name: &str) -> bool {
    const KINDS: [&str; 16] = [
        "pdf", "doc", "docx", "xls", "xlsx", "csv", "ppt", "pptx", "txt", "md", "png", "jpg",
        "jpeg", "gif", "webp", "svg",
    ];
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| KINDS.contains(&ext.to_lowercase().as_str()))
}

fn file_item(w: &Words, file: &TaskFile) -> FileItem {
    let view = viewable(&file.name);
    FileItem {
        name: file.name.clone(),
        url: file.url.clone(),
        badge: file_badge(&file.name),
        viewable: view,
        said: w.tv(
            if view {
                "pdf.viewFile"
            } else {
                "task.download"
            },
            &[("name", Var::Str(file.name.clone()))],
        ),
    }
}

/// A file as the screens show it (the exam page's study files too).
pub fn file_item_for(w: &Words, file: &TaskFile) -> FileItem {
    file_item(w, file)
}

/// `bareName`: a name without its titles ("Dr. Fajar Yuliana, S.T., M.T." → "Fajar Yuliana").
pub fn bare_name(name: &str) -> String {
    static TITLES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)^((prof|dr|ir|drs|dra|hj?)\.?\s+)+").unwrap()
    });
    let first = name.split(',').next().unwrap_or("");
    TITLES.replace(first, "").into_owned()
}

/// `initials`: two letters of the bare name.
pub fn initials(name: &str) -> String {
    bare_name(name)
        .split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// The page for a Task id (`TaskScreen`).
pub fn view(world: &World, lang: Lang, task_id: &str, state: &TaskState) -> Page {
    let w = Words::new(lang, world.now);
    let Some(tasks) = &world.tasks else {
        return Page::Loading;
    };
    let id: f64 = task_id.parse().unwrap_or(f64::NAN);
    match tasks.iter().find(|t| t.id == id) {
        Some(task) => Page::Task(Box::new(task_view(world, &w, task, state))),
        None => Page::NotFound {
            title: w.t("task.notFound"),
            back: w.t("task.backToTasks"),
        },
    }
}

fn task_view(world: &World, w: &Words, task: &Task, state: &TaskState) -> TaskView {
    let now = world.now;
    let status = task_status(task, now);
    let late = is_late(task, now) || status == TaskStatus::Closed;
    let open = is_open_status(status);
    let soon = !late && open && task.due_at.is_some_and(|due| due - now < DAY);
    let due_tone = if late {
        Tone::Danger
    } else if soon {
        Tone::Warning
    } else {
        Tone::Plain
    };

    // One line of facts; once the Task is open, when it opened is history.
    let mut facts = Vec::new();
    match task.due_at {
        Some(due) => {
            facts.push(Fact {
                text: w.tv("task.due", &[("when", Var::Str(w.f.due_label(due)))]),
                tone: due_tone,
                strong: true,
                clock: true,
            });
            facts.push(Fact {
                text: w.f.from_now(due),
                tone: if late {
                    Tone::Danger
                } else if soon {
                    Tone::Warning
                } else {
                    Tone::Muted
                },
                strong: false,
                clock: false,
            });
            if open {
                facts.push(Fact {
                    text: w.t(if task.late_allowed {
                        "handIn.lateAllowed"
                    } else {
                        "handIn.lateNotAllowed"
                    }),
                    tone: if !task.late_allowed && soon {
                        Tone::Warning
                    } else {
                        Tone::Muted
                    },
                    strong: false,
                    clock: false,
                });
            }
        }
        None => facts.push(Fact {
            text: w.t("task.noDeadline"),
            tone: Tone::Muted,
            strong: false,
            clock: false,
        }),
    }
    if let Some(opens) = task.opens_at
        && not_open_yet(task, now)
    {
        facts.push(Fact {
            text: w.tv("task.opens", &[("when", Var::Str(w.f.due_label(opens)))]),
            tone: Tone::Warning,
            strong: true,
            clock: false,
        });
    }

    // The exam it's part of, and how the app knows.
    let exam = world
        .exams()
        .unwrap_or_default()
        .into_iter()
        .find(|e| e.tasks.iter().any(|t| t.id == task.id))
        .map(|e| ExamLink {
            label: w.tv(
                "task.partOfExam",
                &[
                    ("kind", Var::Str(exam_kind_word(w, e.kind))),
                    ("code", Var::Str(e.course_code.clone())),
                ],
            ),
            why: match take_home_of(task) {
                Some(th) => match th.by {
                    TakeHomeBy::Edunex => w.tv(
                        "exam.takeHomeBy.edunex",
                        &[("kind", Var::Str(th.kind.name().into()))],
                    ),
                    TakeHomeBy::Name(start) => {
                        w.tv("exam.takeHomeBy.name", &[("start", Var::Str(start))])
                    }
                },
                None => String::new(),
            },
            exam_id: e.id,
        });

    let instructions = blocks(&task.instructions);
    let steps = task_history(task, &world.edits);
    let sent_at = submitted_at(task);
    let history = (steps.len() >= 2).then(|| History {
        title: w.t("history.title"),
        shown: state.history_shown,
        steps: steps
            .iter()
            .map(|s| {
                let after_submit =
                    s.kind == HistoryKind::Edited && sent_at.is_some_and(|sent| s.at > sent);
                let known = match &s.edit {
                    Some(Some(edit)) if !edit.changes.is_empty() => Some(edit),
                    _ => None,
                };
                Step {
                    title: w.t(s.kind.key()),
                    when: w.f.due_label(s.at),
                    note: (s.kind == HistoryKind::Edited && known.is_none()).then(|| {
                        w.t(if matches!(s.edit, Some(Some(_))) {
                            "change.none"
                        } else {
                            "change.unknown"
                        })
                    }),
                    changes: known
                        .map(|e| change_lines(w, &e.changes))
                        .unwrap_or_default(),
                    changes_said: known.map(|_| w.t("history.editedChanges")),
                    what_to_do: (known.is_some() && after_submit)
                        .then(|| w.t("task.change.whatToDo")),
                    dot: match s.kind {
                        HistoryKind::Submitted => Dot::Submitted,
                        HistoryKind::HandedBack => Dot::Warning,
                        _ if after_submit => Dot::Warning,
                        _ if s.at > now && s.kind != HistoryKind::Draft => Dot::Ahead,
                        _ => Dot::Done,
                    },
                }
            })
            .collect(),
    });

    TaskView {
        code: task.course_code.clone(),
        color: world.color(&task.course_code),
        module: module_label(w, task),
        title: crate::screens::tasks::rows::shown(&task.title),
        facts,
        exam,
        notes: notes(world, w, task, status),
        edit: edit_notice(world, w, task),
        instructions_title: w.t("task.instructions"),
        no_instructions: (!has_words(&task.instructions)).then(|| w.t("task.noInstructions")),
        instructions,
        files_title: w.t("task.lecturerFiles"),
        files: task.files.iter().map(|f| file_item(w, f)).collect(),
        history,
        open_in_edunex: w.t("action.openInEdunex"),
        hand_in: hand_in(world, w, task, status),
        thread: thread(world, w, task),
    }
}

/// What Edunex doesn't say on its Task page, as one line of statuses under the facts (`Notes`).
fn notes(world: &World, w: &Words, task: &Task, status: TaskStatus) -> Vec<(Note, Option<String>)> {
    let now = world.now;
    let sessions = world
        .presence
        .get(&task.course_code)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let range = |opens: f64, closes: f64| {
        format!(
            "{}, {}",
            w.f.relative_day(opens),
            w.f.time_range(opens, closes)
        )
    };
    let note = |text, mark, tone, strong| Note {
        text,
        mark: Some(mark),
        tone,
        strong,
    };
    let mut out = Vec::new();
    let session = is_open_status(status)
        .then(|| attendance_session(task, sessions, now))
        .flatten();
    if let Some((outcome, s)) = attendance_result(task, sessions, now) {
        let when = Var::Str(range(s.opens_at, s.closes_at));
        out.push(match outcome {
            AttendanceOutcome::Counted => (
                note(
                    w.t("task.attendanceCounted"),
                    Mark::CheckCircle,
                    Tone::Success,
                    true,
                ),
                Some(w.tv("task.note.attendanceCounted", &[("when", when)])),
            ),
            AttendanceOutcome::Outside => (
                note(
                    w.t("task.attendanceOutside"),
                    Mark::Hand,
                    Tone::Danger,
                    true,
                ),
                Some(w.tv("task.note.attendanceOutside", &[("when", when)])),
            ),
        });
    } else if let Some(s) = session.filter(|s| s.closes_at > now) {
        let text = w.tv(
            "task.attendanceLine",
            &[(
                "when",
                Var::Str(crate::screens::tasks::rows::attendance_when(
                    w,
                    s.opens_at,
                    s.closes_at,
                    task.due_at,
                )),
            )],
        );
        let why = w.tv(
            "task.note.attendance",
            &[
                ("date", Var::Str(w.f.relative_day(s.opens_at))),
                ("time", Var::Str(w.f.time_range(s.opens_at, s.closes_at))),
            ],
        );
        out.push((note(text, Mark::Hand, Tone::Warning, true), Some(why)));
    } else if let Some(s) = session.filter(|s| !s.recorded.as_ref().is_some_and(|r| r.present)) {
        out.push((
            note(w.t("task.attendanceMissed"), Mark::Hand, Tone::Muted, false),
            Some(w.tv(
                "task.note.attendanceMissed",
                &[("when", Var::Str(range(s.opens_at, s.closes_at)))],
            )),
        ));
    }
    if let (Some(window), Some(opens), Some(due)) = (short_window(task), task.opens_at, task.due_at)
    {
        let duration = if window >= HOUR {
            w.tv(
                "task.duration.hours",
                &[("count", Var::from(((window / HOUR) + 0.5).floor()))],
            )
        } else {
            w.tv(
                "task.duration.minutes",
                &[("count", Var::from(((window / MINUTE) + 0.5).floor()))],
            )
        };
        out.push((
            note(
                w.tv(
                    "task.note.shortWindow",
                    &[
                        ("duration", Var::Str(duration)),
                        ("range", Var::Str(w.f.time_range(opens, due))),
                    ],
                ),
                Mark::Zap,
                Tone::Muted,
                false,
            ),
            None,
        ));
    }
    out
}

/// A lecturer's edit (`EditNotice`).
fn edit_notice(world: &World, w: &Words, task: &Task) -> Option<EditNotice> {
    let now = world.now;
    let view = edit_view(task, &world.edits, &world.done)?;
    let edited_at = task.edited_at?;
    let sent_at = submitted_at(task);
    let at = view.record.as_ref().map_or(edited_at, |r| r.at);
    let age = now - at;
    let edited = Var::Str(w.f.day_month(at));
    let name = facts_label(&[&task.title, &task.course_code]);
    // Checked: Electron says so only right after checking here, until the page is left (not drawn yet).
    if view.checked.is_some() {
        return None;
    }
    let check = w.t("done.checked");
    let check_said = w.tv("done.checkedFor", &[("title", Var::Str(name))]);
    match view.state {
        EditState::Unknown => {
            // Before hand-in an edit nobody can describe is History's alone.
            let sent = sent_at.filter(|_| view.after_submit)?;
            Some(EditNotice::Box {
                warning: true,
                title: w.tv(
                    "task.note.editedAfterSubmit",
                    &[("edited", edited), ("sent", Var::Str(w.f.day_month(sent)))],
                ),
                body: Some(w.t("task.change.unknown")),
                see: None,
                check,
                check_said,
                open: Some(w.t("action.openInEdunex")),
            })
        }
        EditState::None => (age < NONE_FOR).then(|| EditNotice::Nothing {
            text: w.tv("task.change.none", &[("edited", edited)]),
        }),
        EditState::Known => {
            if !view.after_submit && (title_only(&view.changes) || age >= BEFORE_FOR) {
                return None;
            }
            let pulled_in = view.changes.iter().any(|c| {
                matches!(c, edunex_core::models::TaskChange::Deadline { from: Some(f), to: Some(t) } if t < f && t - now <= DAY)
            });
            let title = match sent_at.filter(|_| view.after_submit) {
                Some(sent) => w.tv(
                    "task.change.afterSubmit",
                    &[("edited", edited), ("sent", Var::Str(w.f.day_month(sent)))],
                ),
                None => w.tv("task.change.before", &[("edited", edited)]),
            };
            Some(EditNotice::Box {
                warning: view.after_submit || pulled_in,
                title,
                body: None,
                see: Some(w.t("task.change.see")),
                check,
                check_said,
                open: None,
            })
        }
    }
}

fn marked_key(how: DoneHow) -> &'static str {
    match how {
        DoneHow::NotHandingIn => "task.marked.notHandingIn",
        DoneHow::GroupDone => "task.marked.groupDone",
        _ => "task.marked.handedElsewhere",
    }
}

/// "Tidak mengumpulkan lewat Edunex? Tandai" (`MarkHandedIn`).
fn mark_line(world: &World, w: &Words, task: &Task) -> MarkLine {
    if let Some(entry) = edunex_core::done::task_put_away(task, &world.done) {
        let what = w.t(marked_key(entry.how));
        return MarkLine::Marked {
            text: facts_label(&[&what, &w.f.day_time_word(entry.at)]),
            undo: w.t("action.undo"),
        };
    }
    if task.group == Some(true) {
        return MarkLine::Group {
            ask: w.t("done.groupAsk"),
            button: w.t("done.groupDone"),
        };
    }
    MarkLine::Ask {
        ask: w.t("done.otherWay"),
        menu: w.t("done.otherWay.menu"),
        menu_said: w.t("done.otherWay.menuFor"),
        options: ["handedElsewhere", "notHandingIn"]
            .iter()
            .map(|how| {
                (
                    w.t(&format!("done.{how}")),
                    w.t(&format!("done.{how}.hint")),
                )
            })
            .collect(),
    }
}

/// The hand-in card (`HandIn`), as it is before the Student does anything on it.
fn hand_in(world: &World, w: &Words, task: &Task, status: TaskStatus) -> HandIn {
    let now = world.now;
    let sent = matches!(status, TaskStatus::Submitted | TaskStatus::InReview);
    let group = task.group == Some(true);
    let editable = !group && takes_answers(task, now);
    let saved_text = task
        .answer
        .as_ref()
        .and_then(|a| a.text.clone())
        .unwrap_or_default();
    let saved_files: Vec<&TaskFile> = task.answer.iter().flat_map(|a| a.files.iter()).collect();
    let has_text = has_words(&saved_text);
    let has_answer = has_text && (!saved_files.is_empty() || !task.file_required);
    let sent_at = submitted_at(task);
    let draft_at = task
        .answer
        .as_ref()
        .and_then(|a| a.updated_at.or(a.created_at));
    let subtitle = match status {
        TaskStatus::NotStarted => String::new(),
        TaskStatus::Draft => match draft_at {
            Some(at) => facts_label(&[
                &w.tv(
                    "handIn.draftSaved",
                    &[("when", Var::Str(w.f.due_label(at)))],
                ),
                &w.t("handIn.draftStatus").to_lowercase(),
            ]),
            None => w.t("handIn.draftStatus"),
        },
        TaskStatus::Returned => facts_label(&[
            &w.t("handIn.returnedStatus"),
            &w.f.due_label(handed_back_at(task).unwrap_or(now)),
        ]),
        TaskStatus::Overdue => w.t("handIn.lateStill"),
        TaskStatus::Closed => w.t("handIn.closedStatus"),
        _ => sent_at
            .map(|at| w.tv("handIn.recorded", &[("when", Var::Str(w.f.due_label(at)))]))
            .unwrap_or_default(),
    };
    let submit = match status {
        TaskStatus::Returned => w.t("handIn.submitAgain"),
        TaskStatus::Overdue => w.t("handIn.submitLate"),
        _ => w.t("handIn.submit"),
    };
    let edunex = world.edunex;
    let why = if !editable {
        None
    } else if edunex == Connection::Offline {
        Some((w.t("handIn.why.offline"), Tone::Danger))
    } else if matches!(edunex, Connection::Expired | Connection::SignedOut) {
        Some((w.t("handIn.why.expired"), Tone::Warning))
    } else if !has_text {
        Some((w.t("handIn.why.noText"), Tone::Muted))
    } else if !has_answer {
        Some((w.t("handIn.why.noFile"), Tone::Muted))
    } else {
        None
    };
    let blocked = matches!(
        edunex,
        Connection::Offline | Connection::Expired | Connection::SignedOut
    );
    let file_type = required_file_type(&task.instructions);
    let mut rules = Vec::new();
    if task.file_required {
        rules.push(w.t("handIn.fileRequired"));
    }
    if let Some(t) = &file_type {
        rules.push(w.tv("handIn.ruleType", &[("type", Var::Str(t.to_uppercase()))]));
    }
    let note = task
        .answer
        .as_ref()
        .and_then(|a| a.note.clone().flatten())
        .filter(|n| has_words(n))
        .map(|n| (w.t("task.note.title"), blocks(&n)));
    HandIn {
        status,
        status_label: w.t(status_key(status)),
        subtitle,
        score: (task.score.is_some() || status == TaskStatus::InReview).then(|| {
            (
                w.t("task.score"),
                task.score
                    .map_or_else(|| "-".to_string(), |s| format_score(w, s)),
            )
        }),
        note,
        answer_label: (!group || !saved_files.is_empty()).then(|| w.t("handIn.yourAnswer")),
        editor: editable.then(|| w.t("handIn.textPlaceholder")),
        saved: if editable || group {
            vec![]
        } else {
            blocks(&saved_text)
        },
        files: saved_files
            .iter()
            .map(|f| AnswerFile {
                file: file_item(w, f),
                can_preview: viewable(&f.name),
                can_download: !editable,
                can_remove: editable,
                preview_said: w.tv("handIn.preview", &[("name", Var::Str(f.name.clone()))]),
                download_said: w.tv("task.download", &[("name", Var::Str(f.name.clone()))]),
                remove_said: w.tv("handIn.remove", &[("name", Var::Str(f.name.clone()))]),
            })
            .collect(),
        attach: editable.then(|| (w.t("handIn.attach"), w.t("handIn.drop"), rules)),
        group: (group && !sent && status != TaskStatus::Closed)
            .then(|| (w.t("handIn.group"), w.t("action.openInEdunex"))),
        info: if status == TaskStatus::Closed {
            Some(w.t(if task.answer.is_some() {
                "handIn.draftNeverSent"
            } else {
                "handIn.nothingHandedIn"
            }))
        } else if !group && !editable && !sent {
            task.opens_at.map(|at| {
                w.tv(
                    "handIn.notOpenYet",
                    &[("when", Var::Str(w.f.due_label(at)))],
                )
            })
        } else {
            None
        },
        buttons: editable.then(|| Buttons {
            draft: w.t("handIn.saveDraft"),
            submit,
            draft_primary: false,
            // Nothing new to keep yet: the writing box and attaching are the webview's.
            can_save: false,
            can_submit: has_answer && !blocked,
            explainer: w.t("handIn.explainer"),
        }),
        why_fix: if !editable {
            None
        } else if edunex == Connection::Offline {
            Some(w.t("action.tryAgain"))
        } else if matches!(edunex, Connection::Expired | Connection::SignedOut) {
            Some(w.t("action.signInAgain"))
        } else {
            None
        },
        why,
        returned: (editable && status == TaskStatus::Returned).then(|| w.t("handIn.returned")),
        mark: ((editable || (group && !sent && is_open_status(status)))
            && status != TaskStatus::Closed)
            .then(|| mark_line(world, w, task)),
        sent: sent.then(|| {
            w.t(if status == TaskStatus::InReview {
                "handIn.inReview"
            } else {
                "handIn.final"
            })
        }),
    }
}

/// The comments under the Student's answer (`Thread`): any personal Task with an answer has one.
fn thread(world: &World, w: &Words, task: &Task) -> Option<Thread> {
    let answer = task.answer.as_ref()?;
    if task.group == Some(true) {
        return None;
    }
    let kept = world.threads.iter().find(|t| t.answer_id == answer.id);
    let messages: Vec<Message> = kept
        .map(|t| {
            t.messages
                .iter()
                .map(|m| {
                    let mine = m.from == TaskMessageFrom::Me;
                    let who = if mine && !world.account_name.is_empty() {
                        &world.account_name
                    } else {
                        &m.name
                    };
                    let letters = initials(who);
                    Message {
                        initials: if letters.is_empty() {
                            "?".into()
                        } else {
                            letters
                        },
                        name: if mine {
                            w.t("task.thread.me")
                        } else {
                            bare_name(&m.name)
                        },
                        lecturer: (m.from == TaskMessageFrom::Lecturer)
                            .then(|| w.t("task.thread.lecturer")),
                        when: m.at.map(|at| w.f.due_label(at)).unwrap_or_default(),
                        text: blocks(&m.html),
                        mine,
                        files: m.files.iter().map(|f| file_item(w, f)).collect(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Thread {
        label: w.t("task.thread.label"),
        hint: match world.edunex {
            Connection::Offline => Some(w.t("task.thread.offline")),
            Connection::Expired | Connection::SignedOut => Some(w.t("task.thread.signIn")),
            _ => None,
        },
        title: w.t("task.thread.title"),
        count: (!messages.is_empty()).then_some(messages.len()),
        empty: messages.is_empty().then(|| w.t("task.thread.empty")),
        messages,
        placeholder: w.t("task.thread.placeholder"),
    })
}

thread_local! {
    static STATE: RefCell<TaskState> = RefCell::default();
    static LANG: Cell<Lang> = const { Cell::new(Lang::Id) };
    static WIRED: Cell<bool> = const { Cell::new(false) };
    static SHOWN: RefCell<String> = RefCell::default();
}

/// Puts the Task the route names on its page, in `lang`.
pub fn show(window: &AppWindow, data: &vm::Data, lang: Lang) {
    let _ = data;
    LANG.with(|l| l.set(lang));
    wire(window);
    let route = window.global::<Route>();
    if route.get_screen() != "task" {
        return;
    }
    // Another Task: History starts closed again.
    let key = route.get_key().to_string();
    if SHOWN.with(|s| s.replace(key.clone())) != key {
        // EDUNEX_TASK_HISTORY=1: History open (for pictures).
        let history_shown = std::env::var_os("EDUNEX_TASK_HISTORY").is_some();
        STATE.with(|s| *s.borrow_mut() = TaskState { history_shown });
    }
    render(window);
}

fn render(window: &AppWindow) {
    let key = window.global::<Route>().get_key().to_string();
    let state = STATE.with(|s| s.borrow().clone());
    let page = view(&World::current(), LANG.with(Cell::get), &key, &state);
    slint_task::put(&window.global::<TaskPage>(), &page);
}

fn wire(window: &AppWindow) {
    if WIRED.with(|w| w.replace(true)) {
        return;
    }
    let page = window.global::<TaskPage>();
    let weak = window.as_weak();
    page.on_toggle_history(move || {
        if let Some(w) = weak.upgrade() {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.history_shown = !s.history_shown;
            });
            render(&w);
        }
    });
    let weak = window.as_weak();
    page.on_go(move |screen, key| {
        if let Some(w) = weak.upgrade() {
            w.global::<Route>().invoke_go(screen, key, "".into());
        }
    });
    let weak = window.as_weak();
    page.on_act(move |what, arg| {
        let task = weak
            .upgrade()
            .map(|w| w.global::<Route>().get_key().to_string())
            .unwrap_or_default();
        let link = edunex_core::tasks::edunex_task_url(task.parse().unwrap_or(0.0));
        match what.as_str() {
            "write" => eprintln!("task {task}: would open the answer editor (Tiptap) in a webview window"),
            "attach" => eprintln!("task {task}: would open the file picker and upload to Edunex"),
            "draft" => eprintln!("task {task}: would save the answer as a draft on Edunex"),
            "submit" => eprintln!("task {task}: would ask to confirm, then hand it in on Edunex"),
            "view" => eprintln!("task {task}: would open {arg} in the file viewer window"),
            "download" => eprintln!("task {task}: would download {arg} into Downloads"),
            "remove" => eprintln!("task {task}: would take {arg} out of the answer"),
            "edunex" => eprintln!("task {task}: would open {link} in the browser"),
            "check" => eprintln!("task {task}: would mark the lecturer's edit checked (local.done)"),
            "see" => eprintln!("task {task}: would open History on the newest edit"),
            "mark" => eprintln!("task {task}: would open the menu: handed in elsewhere / not handing in (local.done)"),
            "group" => eprintln!("task {task}: would mark it handed in by the group (local.done)"),
            "undo" => eprintln!("task {task}: would undo the mark (local.done)"),
            "comment" => eprintln!("task {task}: would open the comment box (a webview editor)"),
            _ => eprintln!("task {task}: {what} {arg}"),
        }
    });
}

#[cfg(test)]
mod tests;
