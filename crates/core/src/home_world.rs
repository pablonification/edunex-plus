//! Everything Beranda reasons from ([`HomeWorld`]), from the engine's datasets at a moment
//! (`src/core/home-world.ts`): the window and the tray build it here, so the two never reason from different facts.
//! Also the sidebar's counts (`src/app/shell/badges.ts`), which read the same datasets.

use crate::academic::{
    DeadlineFacts, When, academic_deadlines, bill_needs_student, current_term, krs_needs_student,
    krs_overlaps,
};
use crate::attendance::{ClassResults, CountLog, class_results, result_needs_student};
use crate::attendance_health::open_windows;
use crate::check_in::checking_in;
use crate::dates::Zone;
use crate::exams::{ExamSources, merge_exams};
use crate::models::{
    AcademicCalendar, Bill, CalendarKind, ClassSession, Course, CourseCatalog, DoneEntry, ExamMark,
    KrsPlan, PresenceSession, SixCheckIn, SixCheckInState, SixCourse, SixStudent, SkippedRow,
    SourceState, SourceStatus, Task,
};
use crate::needs::{HomeWorld, TermCourseFacts};
use crate::term_courses::{TermCourse, six_list, term_courses, term_of};
use crate::todo::{TodoInput, todo_count, todo_list, todo_urgent};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::BTreeMap;

/// The engine's datasets and statuses as the window holds them.
pub struct Datasets<'a> {
    /// A dataset's value by name; None until it has been read.
    pub value: &'a dyn Fn(&str) -> Option<&'a Value>,
    pub statuses: &'a [SourceStatus],
    /// The Student's settings as JSON (only the attendance targets and `needsAhead` are read).
    pub settings: &'a Value,
    /// When SIX's courses (and their counts) were read; 0 when unknown.
    pub six_courses_read_at: f64,
}

impl Datasets<'_> {
    /// A dataset as its model; None when missing or not of that shape.
    pub fn get<T: DeserializeOwned>(&self, name: &str) -> Option<T> {
        (self.value)(name).and_then(|v| serde_json::from_value(v.clone()).ok())
    }

    pub fn status(&self, source: &str) -> Option<&SourceStatus> {
        self.statuses.iter().find(|s| {
            serde_json::to_value(s.source)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .as_deref()
                == Some(source)
        })
    }
}

/// This term's courses from the engine's datasets, as the window joins them (`snapshotTermCourses`).
pub fn snapshot_term_courses(data: &Datasets<'_>) -> Option<Vec<TermCourse>> {
    let student: Option<SixStudent> = data.get("six.student");
    let courses: Option<Vec<SixCourse>> = data.get("six.courses");
    let skipped: Option<BTreeMap<String, Vec<SkippedRow>>> = data.get("six.skipped");
    let edunex: Option<Vec<Course>> = data.get("edunex.courses");
    let catalog: Option<CourseCatalog> = data.get("itb.catalog");
    let six = six_list(
        student.as_ref(),
        courses.as_deref(),
        skipped.as_ref(),
        data.status("six"),
    );
    term_courses(edunex.as_deref(), catalog.as_ref(), six.as_ref())
}

/// The course's target: its own when the Student set one, else the default (`targetFor`).
pub fn target_for(settings: &Value, code: &str) -> f64 {
    settings["attendanceTargets"][code]
        .as_f64()
        .or_else(|| settings["attendanceTarget"].as_f64())
        .unwrap_or(80.0)
}

/// Beranda's world from the engine's datasets (`snapshotHomeWorld`); None until the term's courses are known.
pub fn snapshot_home_world(data: &Datasets<'_>, now: f64, zone: Zone) -> Option<HomeWorld> {
    let courses = snapshot_term_courses(data)?;
    let student: Option<SixStudent> = data.get("six.student");
    let edunex: Option<Vec<Course>> = data.get("edunex.courses");
    let schedule: Option<Vec<ClassSession>> = data.get("six.schedule");
    let count_log: CountLog = data.get("six.countLog").unwrap_or_default();
    let saved: ClassResults = data.get("six.classResults").unwrap_or_default();
    let six_state = data.status("six").map(|s| s.state);
    let six_connected = six_state.is_some_and(|s| s != SourceState::SignedOut)
        || (data.value)("six.courses").is_some();
    let class_results = class_results(
        &saved,
        &count_log,
        schedule.as_deref().unwrap_or(&[]),
        now,
        data.six_courses_read_at,
    );
    Some(HomeWorld {
        now,
        term: term_of(student.as_ref(), edunex.as_deref()),
        courses: courses
            .iter()
            .map(|c| TermCourseFacts {
                code: c.code.clone(),
                six: c.attendance.clone(),
                edunex_id: c.edunex.as_ref().map(|e| e.course_id),
                target: target_for(data.settings, &c.code),
            })
            .collect(),
        tasks: data.get("edunex.tasks").unwrap_or_default(),
        presence: data.get("edunex.presence").unwrap_or_default(),
        materials: data.get("edunex.materials").unwrap_or_default(),
        announcements: data.get("edunex.announcements").unwrap_or_default(),
        schedule,
        schedule_months: data.get("six.scheduleMonths"),
        schedule_unread: Some(data.get("six.scheduleUnread").unwrap_or_default()),
        exams: data.get("edunex.exams"),
        exam_marks: data.get("local.examMarks"),
        calendar: data.get("itb.calendar"),
        krs: data.get("six.krs"),
        bills: data.get("six.bills"),
        six_connected: Some(six_connected),
        count_log: Some(count_log),
        class_results: Some(class_results),
        task_edits: data.get("edunex.taskEdits"),
        needs_ahead: data.settings["needsAhead"].as_i64(),
        zone,
    })
}

/// A sidebar count: the number, and amber when something needs the Student today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Badge {
    pub value: usize,
    pub warning: bool,
}

fn badge(value: usize, warning: bool) -> Option<Badge> {
    (value > 0).then_some(Badge { value, warning })
}

/// The sidebar's counts (`src/app/shell/badges.ts`): Tugas & Ujian, Presensi, Rencana studi.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Badges {
    pub tasks: Option<Badge>,
    pub presence: Option<Badge>,
    pub plan: Option<Badge>,
}

pub fn badges(data: &Datasets<'_>, now: f64) -> Badges {
    let schedule: Vec<ClassSession> = data.get("six.schedule").unwrap_or_default();
    let tasks: Vec<Task> = data.get("edunex.tasks").unwrap_or_default();
    let calendar: Option<AcademicCalendar> = data.get("itb.calendar");
    let student: Option<SixStudent> = data.get("six.student");
    let term_courses = snapshot_term_courses(data);
    let codes: Vec<String> = term_courses
        .iter()
        .flatten()
        .map(|c| c.code.clone())
        .collect();
    let edunex_exams = data.get("edunex.exams");
    let outline = data.get("edunex.outline");
    let marks: Vec<ExamMark> = data.get("local.examMarks").unwrap_or_default();
    let handled: Vec<DoneEntry> = data.get("local.done").unwrap_or_default();
    // Tugas & Ujian: its "Belum selesai"; amber when one is late or runs out within a day.
    let exams = merge_exams(&ExamSources {
        schedule: Some(&schedule),
        edunex_exams: edunex_exams.as_ref(),
        tasks: Some(&tasks),
        outline: outline.as_ref(),
        calendar: calendar.as_ref(),
        term: student.as_ref().map(|s| s.term.as_str()),
        courses: term_courses.is_some().then_some(codes.as_slice()),
        now,
    });
    let todo = todo_list(&TodoInput {
        tasks: &tasks,
        exams: &exams,
        marks: &marks,
        handled: &handled,
        now,
    });
    let tasks_badge = badge(todo_count(&todo), todo_urgent(&todo, now));
    // Presensi: Tandai Hadir open in SIX, an Edunex window open, a class SIX's count didn't go up after.
    let check_ins: BTreeMap<String, SixCheckIn> = data.get("six.checkIn").unwrap_or_default();
    let open = if student.is_some() {
        schedule
            .iter()
            .filter(|s| {
                check_ins
                    .get(&s.id)
                    .is_some_and(|c| c.state == SixCheckInState::Open)
                    && checking_in(s, now)
            })
            .count()
    } else {
        0
    };
    let presence: BTreeMap<String, Vec<PresenceSession>> =
        data.get("edunex.presence").unwrap_or_default();
    let windows = open_windows(&presence, now).len();
    let count_log: CountLog = data.get("six.countLog").unwrap_or_default();
    let saved: ClassResults = data.get("six.classResults").unwrap_or_default();
    let results = class_results(&saved, &count_log, &schedule, now, data.six_courses_read_at)
        .values()
        .filter(|r| codes.contains(&r.course_code) && result_needs_student(r, &count_log, now))
        .count();
    let presence_badge = term_courses
        .as_ref()
        .and_then(|_| badge(open + windows + results, true));
    // Rencana studi: its tabs' counts together, what needs the Student first.
    let krs: Option<KrsPlan> = data.get("six.krs");
    let bills = data
        .get::<Vec<Bill>>("six.bills")
        .unwrap_or_default()
        .iter()
        .filter(|b| bill_needs_student(b, now))
        .count();
    let krs_badge = krs.as_ref().and_then(|krs| {
        if krs_needs_student(Some(krs), calendar.as_ref(), now) {
            return badge(1, true);
        }
        let codes: Vec<String> = krs.courses.iter().map(|c| c.code.clone()).collect();
        badge(
            krs_overlaps(&codes, &schedule, now)
                .iter()
                .filter(|o| o.upcoming)
                .count(),
            false,
        )
    });
    let term = current_term(
        student.as_ref().map(|s| s.term.as_str()),
        calendar.as_ref(),
        now,
    );
    let progress = data.get("six.progress");
    let (upcoming, _) = academic_deadlines(&DeadlineFacts {
        calendar: calendar.as_ref(),
        term: term.as_deref(),
        now,
        krs: krs.as_ref(),
        progress: progress.as_ref(),
        ..DeadlineFacts::default()
    });
    let questionnaire = upcoming
        .iter()
        .filter(|d| d.when == When::Now && d.event.kind == CalendarKind::Questionnaire)
        .count();
    let tabs: Vec<Badge> = [krs_badge, badge(bills, true), badge(questionnaire, true)]
        .into_iter()
        .flatten()
        .collect();
    let warnings: Vec<&Badge> = tabs.iter().filter(|b| b.warning).collect();
    let pick: Vec<&Badge> = if warnings.is_empty() {
        tabs.iter().collect()
    } else {
        warnings.clone()
    };
    let plan = (!pick.is_empty()).then(|| Badge {
        value: pick.iter().map(|b| b.value).sum(),
        warning: !warnings.is_empty(),
    });
    Badges {
        tasks: tasks_badge,
        presence: presence_badge,
        plan,
    }
}
