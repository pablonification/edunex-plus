//! Settings (src/app/shell/settings.tsx), as groups of rows in the order people look for things: updates, the
//! accounts, notifications and what closing the window does, the phone, appearance, each course's color, the
//! rest, then what the app is (with Slint's mark, ADR 0019) and "Laporkan masalah". Each control says what it
//! does as an [`Action`]; `shell::mod` carries it out (a settings patch, a sign-in, a dialog).

use super::status::{Live, SignInStep, sign_in_note};
use super::world::{ShellWorld, Words, asks_is, display_name, facts};
use edunex_core::models::{SourceAsks, SourceId, SourceState, Theme};
use edunex_core::strings::Var;
use serde_json::{Value, json};

/// What a control does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A settings patch (`settings.update`).
    Patch(Value),
    SignIn(SourceId),
    SignOut(SourceId),
    /// Asks first.
    SignOutAll,
    CheckUpdate,
    TestAlert,
    ShowFirstScan,
    ShowGuide,
    OpenReport,
    ShowLicences,
    PhoneConnect,
    PhoneCopy,
    PhoneTest,
    PhoneDisconnect,
    /// Opens the color picker for a course.
    PickColor(String),
    ResetColors,
    None,
}

/// How a row draws its control.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    None,
    Switch {
        on: bool,
    },
    /// The options' words, the one picked.
    Segmented {
        options: Vec<String>,
        picked: usize,
        actions: Vec<Action>,
    },
    Button {
        label: String,
        said: String,
        variant: Variant,
        busy: bool,
    },
    /// Chips under a row (deadline reminder times): label, on.
    Chips {
        chips: Vec<(String, bool)>,
        actions: Vec<Action>,
    },
    /// "80%" with − and +.
    Stepper {
        value: String,
        lower: Action,
        raise: Action,
        can_lower: bool,
        can_raise: bool,
    },
    /// A course's color: its dot (light and dark color ids) and its name.
    Color {
        light: &'static str,
        name: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Secondary,
    Primary,
    Danger,
}

/// One row: what it is, when it applies, and its control. An account row has its logo and state line; a status
/// row is a tinted line (`tone`: 4 success, 2 warning).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub hint: String,
    pub control: Control,
    pub action: Action,
    pub stacked: bool,
    pub account: Option<AccountLine>,
    /// A status line instead of a setting (the test was sent): its tone.
    pub status_tone: Option<i32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AccountLine {
    pub source: SourceId,
    pub who: String,
    pub state: String,
    /// 1 muted, 2 warning, 4 success.
    pub tone: i32,
    pub live: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub primary: String,
    pub secondary: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub id: &'static str,
    pub title: String,
    pub note: String,
    pub notice: Option<Notice>,
    pub rows: Vec<Row>,
    /// The term in both themes above the course color rows.
    pub preview: bool,
    /// The app's own mark and Slint's, above the About rows.
    pub about: Option<(String, String)>,
}

/// What Settings knows beyond the snapshot: the answer to "Periksa pembaruan", a test sent, the phone's link.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SettingsState {
    /// "latest", "newer", "off", "unknown" once asked.
    pub update_answer: Option<String>,
    pub checking: bool,
    pub test_sent: bool,
    /// The phone's ntfy code, when one is connected.
    pub phone_topic: Option<String>,
    pub phone_busy: bool,
}

fn row(label: String, hint: String, control: Control, action: Action) -> Row {
    Row {
        label,
        hint,
        control,
        action,
        stacked: false,
        account: None,
        status_tone: None,
    }
}

fn button(label: String, variant: Variant) -> Control {
    Control::Button {
        said: String::new(),
        label,
        variant,
        busy: false,
    }
}

const ALERT_ROWS: [(&str, bool); 12] = [
    ("presence", false),
    ("attendanceRisk", true),
    ("changes", false),
    ("feedback", false),
    ("exams", false),
    ("deadline", false),
    ("newTask", false),
    ("newMaterial", false),
    ("grade", false),
    ("krs", true),
    ("bill", true),
    ("academic", false),
];

const DEADLINES: [(i64, &str); 4] = [
    (48, "settings.alerts.due48"),
    (24, "settings.alerts.due24"),
    (3, "settings.alerts.due3"),
    (1, "settings.alerts.due1"),
];

pub fn groups(world: &ShellWorld, live: &Live, state: &SettingsState, w: &Words) -> Vec<Group> {
    let settings = &world.settings;
    let mut out = Vec::new();

    // Updates: a newer release first, then "Perbarui otomatis" and the check.
    let notice = world.update.as_ref().map(|u| Notice {
        title: w.t("update.available"),
        body: w.ts("update.version", "version", &u.version),
        primary: w.t("update.install"),
        secondary: w.t("update.whatsNew"),
    });
    let answer = match state.update_answer.as_deref() {
        Some("newer") => world
            .update
            .as_ref()
            .map(|u| w.ts("update.checked.newer", "version", &u.version)),
        Some(found) if found != "newer" => Some(w.t(&format!("update.checked.{found}"))),
        _ => None,
    };
    out.push(Group {
        id: "updates",
        title: w.t("settings.updates"),
        note: String::new(),
        notice,
        rows: vec![
            row(
                w.t("update.auto"),
                w.t("update.autoHint"),
                Control::Switch {
                    on: settings.auto_update,
                },
                Action::Patch(json!({ "autoUpdate": !settings.auto_update })),
            ),
            row(
                w.ts("settings.version", "version", &world.version),
                answer.unwrap_or_else(|| w.t("update.checkHint")),
                Control::Button {
                    label: w.t("update.check"),
                    said: String::new(),
                    variant: Variant::Secondary,
                    busy: state.checking,
                },
                Action::CheckUpdate,
            ),
        ],
        preview: false,
        about: None,
    });

    // The accounts.
    let mut accounts = vec![
        account_row(world, live, w, SourceId::Edunex),
        account_row(world, live, w, SourceId::Six),
    ];
    let mut first_scan = row(
        w.t("settings.firstScan"),
        w.t("settings.firstScan.hint"),
        button(w.t("settings.firstScan.show"), Variant::Secondary),
        Action::ShowFirstScan,
    );
    if let Control::Button { said, .. } = &mut first_scan.control {
        *said = format!(
            "{}: {}",
            w.t("settings.firstScan.show"),
            w.t("settings.firstScan")
        );
    }
    accounts.push(first_scan);
    accounts.push(row(
        w.t("settings.signOutAll.label"),
        w.t("settings.signOutAllHint"),
        button(w.t("settings.signOutAll"), Variant::Danger),
        Action::SignOutAll,
    ));
    out.push(Group {
        id: "accounts",
        title: w.t("settings.accounts"),
        note: w.t("settings.accounts.note"),
        notice: None,
        rows: accounts,
        preview: false,
        about: None,
    });

    // Notifications.
    let six_out = world.status(SourceId::Six).state == SourceState::SignedOut;
    let mut alerts = Vec::new();
    for (group, six) in ALERT_ROWS {
        let on = !settings.muted_alerts.iter().any(|g| g == group);
        let hint_key = format!("settings.alerts.{group}Hint");
        let hint = if six && six_out {
            facts(&[&w.t(&hint_key), &w.t("settings.alerts.needsSix")])
        } else if group == "deadline" && settings.deadline_reminders.is_empty() {
            w.t("settings.alerts.deadlineNone")
        } else {
            w.t(&hint_key)
        };
        let muted: Vec<String> = if on {
            settings
                .muted_alerts
                .iter()
                .cloned()
                .chain(std::iter::once(group.to_string()))
                .collect()
        } else {
            settings
                .muted_alerts
                .iter()
                .filter(|g| *g != group)
                .cloned()
                .collect()
        };
        alerts.push(row(
            w.t(&format!("settings.alerts.{group}")),
            hint,
            Control::Switch { on },
            Action::Patch(json!({ "mutedAlerts": muted })),
        ));
        if group == "deadline" {
            let chosen = &settings.deadline_reminders;
            let chips = DEADLINES
                .iter()
                .map(|(hours, key)| (w.t(key), chosen.contains(hours)))
                .collect();
            let actions = DEADLINES
                .iter()
                .map(|(hours, _)| {
                    let next: Vec<i64> = DEADLINES
                        .iter()
                        .map(|(h, _)| *h)
                        .filter(|h| {
                            if h == hours {
                                !chosen.contains(h)
                            } else {
                                chosen.contains(h)
                            }
                        })
                        .collect();
                    Action::Patch(json!({ "deadlineReminders": next }))
                })
                .collect();
            alerts.push(row(
                w.t("settings.alerts.deadlineTimes"),
                String::new(),
                Control::Chips { chips, actions },
                Action::None,
            ));
        }
    }
    let class_hint = if six_out {
        facts(&[
            &w.t("settings.alerts.classSoonHint"),
            &w.t("settings.alerts.needsSix"),
        ])
    } else {
        w.t("settings.alerts.classSoonHint")
    };
    alerts.push(row(
        w.t("settings.alerts.classSoon"),
        class_hint,
        Control::Switch {
            on: settings.class_soon_alerts,
        },
        Action::Patch(json!({ "classSoonAlerts": !settings.class_soon_alerts })),
    ));
    alerts.push(row(
        w.t("settings.alerts.test"),
        w.t("settings.alerts.testHint"),
        button(w.t("settings.alerts.testAction"), Variant::Secondary),
        Action::TestAlert,
    ));
    if state.test_sent {
        let mut sent = row(
            w.t("settings.alerts.testSent"),
            String::new(),
            Control::None,
            Action::None,
        );
        sent.status_tone = Some(4);
        alerts.push(sent);
    }
    let mut close = row(
        w.t("settings.closeWindow"),
        w.t("settings.closeWindow.hint"),
        Control::Segmented {
            options: vec![
                w.t("settings.closeWindow.tray"),
                w.t("settings.closeWindow.quit"),
            ],
            picked: if settings.close_to_tray { 0 } else { 1 },
            actions: vec![
                Action::Patch(json!({ "closeToTray": true })),
                Action::Patch(json!({ "closeToTray": false })),
            ],
        },
        Action::None,
    );
    close.stacked = true;
    alerts.push(close);
    out.push(Group {
        id: "alerts",
        title: w.t("settings.alerts"),
        note: String::new(),
        notice: None,
        rows: alerts,
        preview: false,
        about: None,
    });

    // The phone (ntfy): off until connected; then its code, a test, and the way out.
    let phone = match &state.phone_topic {
        None => vec![row(
            w.t("phone.off"),
            w.t("phone.offHint"),
            Control::Button {
                label: w.t("phone.connect"),
                said: String::new(),
                variant: Variant::Secondary,
                busy: state.phone_busy,
            },
            Action::PhoneConnect,
        )],
        Some(topic) => vec![
            row(
                w.t("phone.topic"),
                topic.clone(),
                Control::Button {
                    label: w.t("phone.copy"),
                    said: w.t("phone.copyCode"),
                    variant: Variant::Secondary,
                    busy: false,
                },
                Action::PhoneCopy,
            ),
            row(
                w.t("phone.test"),
                w.t("phone.testHint"),
                button(w.t("phone.testAction"), Variant::Secondary),
                Action::PhoneTest,
            ),
            row(
                w.t("phone.disconnect"),
                w.t("phone.disconnectHint"),
                button(w.t("phone.disconnectAction"), Variant::Danger),
                Action::PhoneDisconnect,
            ),
        ],
    };
    out.push(Group {
        id: "phone",
        title: w.t("phone.title"),
        note: w.t("phone.privacy"),
        notice: None,
        rows: phone,
        preview: false,
        about: None,
    });

    // Appearance.
    let theme = match settings.theme {
        Theme::System => 0,
        Theme::Light => 1,
        Theme::Dark => 2,
    };
    let hidden = settings.hide_grades == Some(true);
    out.push(Group {
        id: "appearance",
        title: w.t("settings.appearance"),
        note: String::new(),
        notice: None,
        rows: vec![
            row(
                w.t("settings.theme"),
                String::new(),
                Control::Segmented {
                    options: vec![
                        w.t("settings.theme.system"),
                        w.t("settings.theme.light"),
                        w.t("settings.theme.dark"),
                    ],
                    picked: theme,
                    actions: ["system", "light", "dark"]
                        .iter()
                        .map(|t| Action::Patch(json!({ "theme": t })))
                        .collect(),
                },
                Action::None,
            ),
            row(
                w.t("settings.language"),
                String::new(),
                Control::Segmented {
                    options: vec!["Indonesia".into(), "English".into()],
                    picked: usize::from(w.lang == edunex_core::Lang::En),
                    actions: vec![
                        Action::Patch(json!({ "lang": "id" })),
                        Action::Patch(json!({ "lang": "en" })),
                    ],
                },
                Action::None,
            ),
            row(
                w.t("mobile.hideGrades"),
                w.t("mobile.hideGrades.hint"),
                Control::Switch { on: hidden },
                Action::Patch(json!({ "hideGrades": !hidden })),
            ),
        ],
        preview: false,
        about: None,
    });

    // Each course's color: picked or automatic, and which share one.
    if !world.courses.is_empty() {
        let mut rows = Vec::new();
        let picked: Vec<&str> = Vec::new();
        for course in &world.courses {
            let same: Vec<&str> = world
                .courses
                .iter()
                .filter(|o| o.code != course.code && o.color == course.color)
                .map(|o| o.code.as_str())
                .collect();
            let mine = picked.contains(&course.code.as_str());
            let name = w.t(&format!("courseColor.name.{}", course.color));
            let same_as = if same.is_empty() {
                String::new()
            } else {
                w.ts("courseColor.sameAs", "codes", &w.f.list(&same))
            };
            let mut r = row(
                course.name.clone(),
                facts(&[
                    &course.code,
                    &w.t(if mine {
                        "courseColor.yours"
                    } else {
                        "courseColor.automatic"
                    }),
                    &same_as,
                ]),
                Control::Color {
                    light: course.color,
                    name: name.clone(),
                },
                Action::PickColor(course.code.clone()),
            );
            r.account = None;
            rows.push(r);
        }
        rows.push(row(
            w.t("settings.courseColors.all"),
            if picked.is_empty() {
                w.t("settings.courseColors.allAuto")
            } else {
                w.tv(
                    "settings.courseColors.allHint",
                    &[("count", Var::Num(picked.len() as f64))],
                )
            },
            if picked.is_empty() {
                Control::None
            } else {
                button(w.t("settings.courseColors.reset"), Variant::Secondary)
            },
            Action::ResetColors,
        ));
        out.push(Group {
            id: "courseColors",
            title: w.t("settings.courseColors"),
            note: w.t("settings.courseColors.note"),
            notice: None,
            rows,
            preview: true,
            about: None,
        });
    }

    // The rest: how far ahead "Perlu perhatianmu" looks, the attendance target.
    let ahead = [3, 7, 14];
    let target = settings.attendance_target;
    let own: Vec<(&String, &i64)> = settings.attendance_targets.iter().collect();
    let mut other = vec![row(
        w.t("settings.needsAhead"),
        w.t("settings.needsAhead.hint"),
        Control::Segmented {
            options: ahead
                .iter()
                .map(|d| w.t(&format!("settings.needsAhead.{d}")))
                .collect(),
            picked: ahead
                .iter()
                .position(|d| *d == settings.needs_ahead)
                .unwrap_or(1),
            actions: ahead
                .iter()
                .map(|d| Action::Patch(json!({ "needsAhead": d })))
                .collect(),
        },
        Action::None,
    )];
    other.push(row(
        w.t("settings.attendance.target"),
        w.t(if own.is_empty() {
            "settings.attendance.targetHint"
        } else {
            "settings.attendance.targetHintOwn"
        }),
        stepper(target, |v| json!({ "attendanceTarget": v })),
        Action::None,
    ));
    for (code, value) in own {
        let name = world
            .courses
            .iter()
            .find(|c| &c.code == code)
            .map_or(code.clone(), |c| c.name.clone());
        let code = code.clone();
        let targets = settings.attendance_targets.clone();
        other.push(row(
            name,
            w.ts("settings.attendance.own", "code", &code),
            stepper(*value, move |v| {
                let mut next = targets.clone();
                next.insert(code.clone(), v);
                json!({ "attendanceTargets": next })
            }),
            Action::None,
        ));
    }
    out.push(Group {
        id: "other",
        title: w.t("settings.other"),
        note: String::new(),
        notice: None,
        rows: other,
        preview: false,
        about: None,
    });

    // What the app is.
    let mut guide = row(
        w.t("settings.guide"),
        w.t("settings.guide.hint"),
        button(w.t("settings.guide.start"), Variant::Secondary),
        Action::ShowGuide,
    );
    if let Control::Button { said, .. } = &mut guide.control {
        *said = format!("{}: {}", w.t("settings.guide.start"), w.t("settings.guide"));
    }
    let mut report = row(
        w.t("report.title"),
        w.t(if world.relay {
            "report.settingsHintRelay"
        } else {
            "report.settingsHint"
        }),
        button(w.t("report.open"), Variant::Secondary),
        Action::OpenReport,
    );
    if let Control::Button { said, .. } = &mut report.control {
        *said = w.t("report.title");
    }
    let mut licences = row(
        w.t("licences.title"),
        w.t("licences.hint"),
        button(w.t("licences.view"), Variant::Secondary),
        Action::ShowLicences,
    );
    if let Control::Button { said, .. } = &mut licences.control {
        *said = w.t("licences.viewAll");
    }
    out.push(Group {
        id: "about",
        title: w.t("settings.about"),
        note: w.t("settings.unofficial"),
        notice: None,
        rows: vec![guide, report, licences],
        preview: false,
        about: Some(("Edunex Plus".into(), w.t("settings.openSource"))),
    });
    out
}

fn stepper(value: i64, patch: impl Fn(i64) -> Value) -> Control {
    Control::Stepper {
        value: format!("{value}%"),
        lower: Action::Patch(patch((value - 5).max(50))),
        raise: Action::Patch(patch((value + 5).min(100))),
        can_lower: value > 50,
        can_raise: value < 100,
    }
}

/// One system's account (`AccountRow`): who, its state and last check, and Sign in (again) or Sign out.
fn account_row(world: &ShellWorld, live: &Live, w: &Words, source: SourceId) -> Row {
    let status = world.status(source);
    let name = w.source(source);
    let who = match source {
        SourceId::Edunex => world
            .account
            .as_ref()
            .map(|a| facts(&[&display_name(&a.name), &a.nim])),
        _ => world.student.as_ref().map(|s| {
            facts(&[
                &display_name(&s.name),
                s.program.as_deref().unwrap_or(&s.nim),
            ])
        }),
    }
    .unwrap_or_default();
    let needs_sign_in = matches!(status.state, SourceState::SignedOut | SourceState::Expired);
    let label = if needs_sign_in {
        w.ts(
            if status.state == SourceState::Expired {
                "settings.signInAgainTo"
            } else {
                "settings.signInTo"
            },
            "source",
            &name,
        )
    } else {
        w.ts("settings.signOutOf", "source", &name)
    };
    let checked = status.updated_at.map(|at| w.f.from_now(at));
    let note = sign_in_note(source, live, w);
    let (text, tone) = match (&note, needs_sign_in) {
        (Some((step, text)), true) => (text.clone(), if *step == SignInStep::Slow { 2 } else { 1 }),
        _ => match status.state {
            SourceState::SignedOut => (w.t("settings.notConnected"), 1),
            SourceState::Expired => (w.t("settings.account.expired"), 2),
            SourceState::ActionNeeded => (
                if asks_is(&status, SourceAsks::Datainduk) {
                    w.t("settings.account.dataInduk")
                } else if asks_is(&status, SourceAsks::Student) {
                    w.t("settings.account.notStudent")
                } else {
                    w.ts("settings.account.actionNeeded", "source", &name)
                },
                2,
            ),
            SourceState::Connecting => (w.t("status.connecting"), 1),
            SourceState::Live => (
                checked.map_or_else(
                    || w.t("status.live"),
                    |when| w.ts("settings.account.live", "when", &when),
                ),
                4,
            ),
            other => (
                checked.map_or_else(
                    || {
                        w.ts(
                            &format!("status.{}", super::world::state_id(other)),
                            "source",
                            &name,
                        )
                    },
                    |when| w.ts("settings.account.stale", "when", &when),
                ),
                2,
            ),
        },
    };
    let busy = needs_sign_in && live.signing_in.contains(&source);
    Row {
        label: name,
        hint: String::new(),
        control: Control::Button {
            label,
            said: String::new(),
            variant: if needs_sign_in {
                Variant::Primary
            } else {
                Variant::Secondary
            },
            busy,
        },
        action: if needs_sign_in {
            Action::SignIn(source)
        } else {
            Action::SignOut(source)
        },
        stacked: false,
        account: Some(AccountLine {
            source,
            who,
            state: text,
            tone,
            live: status.state == SourceState::Live,
        }),
        status_tone: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vm::Lang;

    fn find<'a>(groups: &'a [Group], id: &str) -> &'a Group {
        groups.iter().find(|g| g.id == id).expect(id)
    }

    #[test]
    fn the_groups_come_in_electrons_order() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let ids: Vec<&str> = groups(&world, &Live::default(), &SettingsState::default(), &w)
            .iter()
            .map(|g| g.id)
            .collect();
        assert_eq!(
            ids,
            [
                "updates",
                "accounts",
                "alerts",
                "phone",
                "appearance",
                "courseColors",
                "other",
                "about"
            ]
        );
    }

    #[test]
    fn accounts_say_who_and_when_and_sign_out_of_one() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let g = groups(&world, &Live::default(), &SettingsState::default(), &w);
        let edunex = &find(&g, "accounts").rows[0];
        let line = edunex.account.as_ref().unwrap();
        assert!(line.live && line.tone == 4);
        assert!(
            line.state.starts_with("Terhubung · diperiksa"),
            "{}",
            line.state
        );
        assert!(line.who.contains(" · "));
        assert_eq!(edunex.action, Action::SignOut(SourceId::Edunex));
        let all = find(&g, "accounts").rows.last().unwrap();
        assert_eq!(all.action, Action::SignOutAll);
        assert!(matches!(
            all.control,
            Control::Button {
                variant: Variant::Danger,
                ..
            }
        ));
    }

    #[test]
    fn signed_out_of_six_asks_to_sign_in_and_six_only_alerts_say_so() {
        let world = ShellWorld::demo().with_state(SourceId::Six, SourceState::SignedOut);
        let w = Words::new(Lang::Id, world.now);
        let g = groups(&world, &Live::default(), &SettingsState::default(), &w);
        let six = &find(&g, "accounts").rows[1];
        assert_eq!(six.action, Action::SignIn(SourceId::Six));
        assert_eq!(
            six.account.as_ref().unwrap().state,
            w.t("settings.notConnected")
        );
        let krs = find(&g, "alerts")
            .rows
            .iter()
            .find(|r| r.label == w.t("settings.alerts.krs"))
            .unwrap();
        assert!(
            krs.hint.ends_with(&w.t("settings.alerts.needsSix")),
            "{}",
            krs.hint
        );
    }

    #[test]
    fn a_switch_turned_off_mutes_its_group() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::En, world.now);
        let g = groups(&world, &Live::default(), &SettingsState::default(), &w);
        let presence = &find(&g, "alerts").rows[0];
        assert_eq!(presence.control, Control::Switch { on: true });
        assert_eq!(
            presence.action,
            Action::Patch(json!({ "mutedAlerts": ["presence"] }))
        );
    }

    #[test]
    fn deadline_chips_toggle_one_time_each() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let g = groups(&world, &Live::default(), &SettingsState::default(), &w);
        let chips = find(&g, "alerts")
            .rows
            .iter()
            .find_map(|r| match &r.control {
                Control::Chips { chips, actions } => Some((chips.clone(), actions.clone())),
                _ => None,
            });
        let (chips, actions) = chips.expect("the reminder times");
        assert_eq!(chips.iter().filter(|c| c.1).count(), 3);
        assert_eq!(
            actions[3],
            Action::Patch(json!({ "deadlineReminders": [48, 24, 3, 1] }))
        );
        assert_eq!(
            actions[0],
            Action::Patch(json!({ "deadlineReminders": [24, 3] }))
        );
    }

    #[test]
    fn language_and_theme_are_segmented_on_what_is_picked() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::En, world.now);
        let g = groups(&world, &Live::default(), &SettingsState::default(), &w);
        let appearance = find(&g, "appearance");
        assert!(matches!(
            &appearance.rows[0].control,
            Control::Segmented { picked: 0, .. }
        ));
        assert!(matches!(
            &appearance.rows[1].control,
            Control::Segmented { picked: 1, .. }
        ));
    }

    #[test]
    fn about_carries_the_app_and_slints_mark_and_the_licences() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let g = groups(&world, &Live::default(), &SettingsState::default(), &w);
        let about = find(&g, "about");
        assert!(about.about.is_some());
        assert!(about.rows.iter().any(|r| r.action == Action::ShowLicences));
        assert!(about.rows.iter().any(|r| r.action == Action::OpenReport));
    }

    #[test]
    fn the_check_answers_where_it_was_asked() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let state = SettingsState {
            update_answer: Some("latest".into()),
            ..SettingsState::default()
        };
        let g = groups(&world, &Live::default(), &state, &w);
        assert_eq!(
            find(&g, "updates").rows[1].hint,
            w.t("update.checked.latest")
        );
    }

    #[test]
    fn a_connected_phone_shows_its_code_and_the_way_out() {
        let world = ShellWorld::demo();
        let w = Words::new(Lang::Id, world.now);
        let state = SettingsState {
            phone_topic: Some("edunexplus-abc".into()),
            ..SettingsState::default()
        };
        let g = groups(&world, &Live::default(), &state, &w);
        let phone = find(&g, "phone");
        assert_eq!(phone.rows[0].hint, "edunexplus-abc");
        assert_eq!(phone.rows.last().unwrap().action, Action::PhoneDisconnect);
    }
}
