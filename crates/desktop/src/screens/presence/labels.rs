//! Attendance in words, the same on every screen that shows it (`src/app/attendance-labels.ts`): what's left
//! before the course's target, the absence bar's words, and the action that counts in an Edunex window.

use crate::screens::schedule::world::{Words, n, s};
use edunex_core::attendance_health::{
    AttendanceHealth, AttendanceState, PresenceAction, PresenceActivity, absence_budget,
    estimated_budget,
};

/// The bar's tone: its used part grey (neutral) or amber (warning, danger); only what's over the limit is red.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarTone {
    Neutral,
    Warning,
    Danger,
}

/// The absence bar to draw: one segment per absence allowed, `used` filled, `over` past the limit line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    pub allowed: f64,
    pub used: f64,
    pub over: f64,
    pub estimate: bool,
}

/// The absence bar and its words (`BudgetWords`).
#[derive(Clone, Debug, PartialEq)]
pub struct BudgetWords {
    pub lead: Option<String>,
    pub bold: String,
    pub tone: BarTone,
    pub bar: Option<Bar>,
    /// The bar's name.
    pub label: String,
}

/// A state's text tone (`STATE_TONE`): red when lost, amber with none left, green while one still is. Jadwal's
/// details and the course page say it too.
pub fn state_tone(state: AttendanceState) -> Tone {
    match state {
        AttendanceState::Out | AttendanceState::Missed => Tone::Danger,
        AttendanceState::None => Tone::Warning,
        AttendanceState::Unknown => Tone::Faint,
        _ => Tone::Success,
    }
}

/// A word's tone as the window draws it (Kit.tone: 0 plain, 1 muted, 2 warning, 3 danger, 4 success, 5 faint).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Muted,
    Warning,
    Danger,
    Success,
    Faint,
}

impl Tone {
    pub fn index(self) -> i32 {
        match self {
            Tone::Plain => 0,
            Tone::Muted => 1,
            Tone::Warning => 2,
            Tone::Danger => 3,
            Tone::Success => 4,
            Tone::Faint => 5,
        }
    }
}

/// "Sisa jatah absen 2×", "Jatah absen habis", "Tak bisa lagi capai 80%"; once lectures are over, the final word.
/// Jadwal's details (`AttendanceFact`) and the course page say it.
pub fn budget_label(w: &Words, health: &AttendanceHealth) -> String {
    let target = || [("target", n(health.target))];
    match health.state {
        AttendanceState::Unknown => w.t("presence.budget.unknown"),
        AttendanceState::Out => w.tv("presence.budget.out", &target()),
        AttendanceState::None => w.t("presence.budget.none"),
        AttendanceState::Met => w.tv("presence.budget.met", &target()),
        AttendanceState::Missed => w.tv("presence.budget.missed", &target()),
        _ => w.tv(
            "presence.budget.safe",
            &[("count", n(health.absences_left.unwrap_or(0.0)))],
        ),
    }
}

/// The absence bar and its words; None where the course has no budget to show.
pub fn budget_words(w: &Words, health: &AttendanceHealth, so_far: bool) -> Option<BudgetWords> {
    let Some(budget) = absence_budget(health) else {
        if health.state != AttendanceState::Unknown
            || matches!(
                health.counted_in,
                edunex_core::attendance_health::CountedIn::Edunex
                    | edunex_core::attendance_health::CountedIn::NoSix
            )
        {
            return None;
        }
        let about = estimated_budget(health)?;
        if about == 0.0 {
            let zero = w.t("presence.bar.zero");
            return Some(BudgetWords {
                lead: None,
                bold: zero.clone(),
                tone: BarTone::Neutral,
                bar: None,
                label: zero,
            });
        }
        return Some(BudgetWords {
            lead: None,
            bold: w.tv("presence.bar.about", &[("count", n(about))]),
            tone: BarTone::Neutral,
            bar: Some(Bar {
                allowed: about,
                used: 0.0,
                over: 0.0,
                estimate: true,
            }),
            label: w.tv("presence.bar.a11yAbout", &[("count", n(about))]),
        });
    };
    let missed = health.held.unwrap_or(0.0) - health.attended.unwrap_or(0.0);
    let bar = Bar {
        allowed: budget.allowed,
        used: budget.used,
        over: budget.over,
        estimate: false,
    };
    let lead = if missed > 0.0 {
        w.tv("presence.bar.used", &[("count", n(missed))])
    } else {
        w.t("presence.bar.noneUsed")
    };
    if budget.over > 0.0 {
        return Some(BudgetWords {
            lead: Some(lead),
            bold: w.tv("presence.bar.over", &[("count", n(budget.over))]),
            tone: BarTone::Danger,
            bar: Some(bar),
            label: w.tv(
                "presence.bar.a11yOver",
                &[
                    ("allowed", n(budget.allowed)),
                    ("used", n(missed)),
                    ("over", n(budget.over)),
                ],
            ),
        });
    }
    if budget.allowed == 0.0 {
        let zero = w.t("presence.bar.zero");
        return Some(BudgetWords {
            lead: None,
            bold: zero.clone(),
            tone: BarTone::Neutral,
            bar: None,
            label: zero,
        });
    }
    if budget.left == 0.0 {
        return Some(BudgetWords {
            lead: Some(lead),
            bold: w.t("presence.bar.noneLeft"),
            tone: BarTone::Warning,
            bar: Some(bar),
            label: w.tv("presence.bar.a11yFull", &[("allowed", n(budget.allowed))]),
        });
    }
    Some(BudgetWords {
        lead: Some(lead),
        bold: w.tv("presence.bar.left", &[("count", n(budget.left))]),
        tone: BarTone::Neutral,
        bar: Some(bar),
        label: w.tv(
            if so_far {
                "presence.bar.a11ySoFar"
            } else {
                "presence.bar.a11y"
            },
            &[
                ("allowed", n(budget.allowed)),
                ("used", n(missed)),
                ("left", n(budget.left)),
            ],
        ),
    })
}

/// The action that counts in a Presence window, as a short instruction (`useActionLabel`).
pub fn action_label(w: &Words, action: &PresenceAction) -> String {
    if action.activity == PresenceActivity::Assignment && action.task.is_none() {
        return w.t("presence.action.assignmentUnknown");
    }
    w.tv(
        &format!("presence.action.{}", action.activity.key()),
        &[(
            "task",
            s(action
                .task
                .as_ref()
                .map(|t| t.title.clone())
                .unwrap_or_default()),
        )],
    )
}
