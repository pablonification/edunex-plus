//! Every alert detector the engine runs (`alerts/detectors.ts`), in TS's order: the center runs them in
//! this order, and the order alerts come out in follows it. To add an alert: write a detector that watches
//! the datasets it needs, give its kind text in `src/core/strings/alerts.ts`, and add it here.

use super::{
    Detector, academic, attendance, changes, check_in, edunex_feed, feedback, grades, presence,
    schedule, tasks,
};

pub static DETECTORS: &[Detector] = &[
    Detector {
        name: "tasks.new",
        watches: &["edunex.tasks"],
        changed: Some(tasks::new_tasks),
        plan: None,
    },
    Detector {
        name: "tasks.deadline",
        watches: &["edunex.tasks", "local.done"],
        changed: None,
        plan: Some(tasks::deadline_reminders),
    },
    Detector {
        name: "edunex.notifications",
        watches: &["edunex.notifications"],
        changed: Some(edunex_feed::edunex_notifications),
        plan: None,
    },
    Detector {
        name: "tasks.edited",
        watches: &["edunex.tasks"],
        changed: Some(changes::task_edits),
        plan: None,
    },
    Detector {
        name: "tasks.handedBack",
        watches: &["edunex.tasks"],
        changed: Some(feedback::handed_back),
        plan: None,
    },
    Detector {
        name: "tasks.comments",
        watches: &["edunex.taskThreads"],
        changed: Some(feedback::lecturer_messages),
        plan: None,
    },
    Detector {
        name: "materials.today",
        watches: &["edunex.materials"],
        changed: Some(changes::material_for_today),
        plan: None,
    },
    Detector {
        name: "six.checkIn",
        watches: &["six.checkIn", "six.schedule", "six.student"],
        changed: None,
        plan: Some(check_in::six_check_in),
    },
    Detector {
        name: "presence.open",
        // The Tasks too: what counts in a window can be one of them.
        watches: &["edunex.presence", "edunex.tasks"],
        changed: None,
        plan: Some(presence::presence_opening),
    },
    Detector {
        name: "presence.closing",
        watches: &["edunex.presence", "edunex.tasks"],
        changed: None,
        plan: Some(presence::presence_closing),
    },
    Detector {
        name: "attendance.sixNotCounting",
        watches: &[
            "six.courses",
            "six.schedule",
            "six.countLog",
            "six.classResults",
        ],
        changed: None,
        plan: Some(attendance::six_not_counting),
    },
    Detector {
        name: "attendance.budget",
        watches: &["six.courses"],
        changed: Some(attendance::attendance_budget),
        plan: None,
    },
    Detector {
        name: "schedule.moved",
        watches: &["six.schedule"],
        changed: Some(schedule::schedule_moves),
        plan: None,
    },
    Detector {
        name: "schedule.overlaps",
        watches: &["six.schedule", "edunex.presence", "edunex.tasks"],
        changed: None,
        plan: Some(schedule::schedule_overlaps),
    },
    Detector {
        name: "schedule.meetingsOutside",
        watches: &[
            "six.schedule",
            "six.scheduleMonths",
            "six.scheduleUnread",
            "edunex.materials",
            "edunex.announcements",
            "edunex.presence",
        ],
        changed: Some(schedule::meetings_outside),
        plan: None,
    },
    Detector {
        name: "exams",
        watches: &["six.schedule", "edunex.exams"],
        changed: Some(schedule::exam_scheduled),
        plan: Some(schedule::exam_reminders),
    },
    Detector {
        name: "schedule.classSoon",
        watches: &[
            "six.schedule",
            "six.scheduleMonths",
            "six.scheduleUnread",
            "edunex.materials",
            "edunex.announcements",
            "edunex.presence",
        ],
        changed: None,
        plan: Some(schedule::class_soon),
    },
    Detector {
        name: "grades.new",
        watches: &["six.transcript"],
        changed: Some(grades::new_grades),
        plan: None,
    },
    Detector {
        name: "grades.questionnaire",
        watches: &["six.transcript", "six.krs", "itb.calendar", "six.student"],
        changed: None,
        plan: Some(grades::questionnaire_reminder),
    },
    Detector {
        name: "academic.krs",
        watches: &["six.krs"],
        changed: Some(academic::krs_changed),
        plan: None,
    },
    Detector {
        name: "academic.billNew",
        watches: &["six.bills"],
        changed: Some(academic::new_bill),
        plan: None,
    },
    Detector {
        name: "academic.billDue",
        watches: &["six.bills"],
        changed: None,
        plan: Some(academic::bill_reminders),
    },
    Detector {
        name: "academic.calendar",
        watches: &["itb.calendar", "six.krs", "six.bills"],
        changed: None,
        plan: Some(academic::academic_calendar),
    },
];

/// The phone's reminder at the start of every class SIX counts (`sixClassStart`): opt-in, the phone's engine
/// adds it to [`DETECTORS`] (`EngineDeps.checkInReminders`).
pub static SIX_CLASS_START: Detector = Detector {
    name: "six.classStart",
    watches: &[
        "six.schedule",
        "six.student",
        "six.courses",
        "six.checkIn",
        "edunex.presence",
        "edunex.tasks",
    ],
    changed: None,
    plan: Some(check_in::six_class_start),
};
