//! The datasets as the detectors read them: typed, each parsed once per look (a [`Datasets`] lives for one
//! run of the detectors), from whatever holds them (the engine's store, a test's map). A dataset that
//! doesn't parse reads as missing, as a bad file would in TS (the store checks shapes before it keeps one).
//!
//! Records keyed by course code keep the order their feed wrote them in ([`Keyed`]): TS walks them with
//! `Object.entries`, and the order alerts come out in (grouped titles name the first three) depends on it.

use edunex_core::models::*;
use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer, MapAccess, Visitor};
use serde_json::Value;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::marker::PhantomData;

/// Where the datasets come from: their stored values, and when each was last read from its source.
pub trait DataSource {
    fn value(&self, name: &str) -> Option<Value>;
    /// When a dataset was last read from its source, changed or not: a quiet source isn't an unchanged one.
    fn fetched_at(&self, name: &str) -> Option<f64>;
}

/// The engine's store: what the engine hands the alerts and the report.
impl DataSource for crate::store::DatasetStore {
    fn value(&self, name: &str) -> Option<Value> {
        self.get_value(name)
    }
    fn fetched_at(&self, name: &str) -> Option<f64> {
        crate::store::DatasetStore::fetched_at(self, name)
    }
}

/// Datasets in memory: tests, and the center's own replays.
#[derive(Debug, Clone, Default)]
pub struct MemoryData {
    pub values: HashMap<String, Value>,
    pub fetched: HashMap<String, f64>,
}

impl DataSource for MemoryData {
    fn value(&self, name: &str) -> Option<Value> {
        self.values.get(name).cloned()
    }
    fn fetched_at(&self, name: &str) -> Option<f64> {
        self.fetched.get(name).copied()
    }
}

/// A record by key (`Record<string, T>`), in the order it was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Keyed<T>(pub Vec<(String, T)>);

impl<T> Default for Keyed<T> {
    fn default() -> Self {
        Keyed(Vec::new())
    }
}

impl<T> Keyed<T> {
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&String, &T)> {
        self.0.iter().map(|(k, v)| (k, v))
    }
    pub fn keys(&self) -> impl Iterator<Item = &String> {
        self.0.iter().map(|(k, _)| k)
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Keyed<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Keyed<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut out: Vec<(String, T)> = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, T>()? {
                    // A key written twice keeps its first place and its last value, as in JS.
                    match out.iter_mut().find(|(k, _)| *k == key) {
                        Some(slot) => slot.1 = value,
                        None => out.push((key, value)),
                    }
                }
                Ok(Keyed(out))
            }
        }
        deserializer.deserialize_map(V(PhantomData))
    }
}

/// `value` as `T`, or None when it doesn't fit.
pub fn parse<T: DeserializeOwned>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

macro_rules! datasets {
    ($($field:ident: $name:literal => $ty:ty),* $(,)?) => {
        /// The datasets for one look, each parsed the first time it's asked for.
        pub struct Datasets<'a> {
            source: &'a dyn DataSource,
            $($field: OnceCell<Option<$ty>>,)*
        }

        impl<'a> Datasets<'a> {
            pub fn new(source: &'a dyn DataSource) -> Self {
                Self { source, $($field: OnceCell::new(),)* }
            }
            $(
                #[doc = concat!("`", $name, "`")]
                pub fn $field(&self) -> Option<&$ty> {
                    self.$field
                        .get_or_init(|| self.source.value($name).and_then(|v| parse(&v)))
                        .as_ref()
                }
            )*
        }
    };
}

datasets! {
    account: "edunex.account" => Account,
    courses: "edunex.courses" => Vec<Course>,
    tasks: "edunex.tasks" => Vec<Task>,
    task_edits: "edunex.taskEdits" => Vec<TaskEdit>,
    outline: "edunex.outline" => Keyed<CourseOutline>,
    materials: "edunex.materials" => Keyed<Vec<Material>>,
    presence: "edunex.presence" => Keyed<Vec<PresenceSession>>,
    announcements: "edunex.announcements" => Keyed<Vec<Announcement>>,
    exams: "edunex.exams" => Keyed<Vec<EdunexExam>>,
    six_student: "six.student" => SixStudent,
    six_courses: "six.courses" => Vec<SixCourse>,
    schedule: "six.schedule" => Vec<ClassSession>,
    schedule_months: "six.scheduleMonths" => Vec<String>,
    schedule_unread: "six.scheduleUnread" => Vec<UnreadSession>,
    check_in: "six.checkIn" => Keyed<SixCheckIn>,
    count_log: "six.countLog" => Keyed<Vec<SixCount>>,
    class_results: "six.classResults" => Keyed<SixClassResult>,
    transcript: "six.transcript" => Transcript,
    progress: "six.progress" => Progress,
    krs: "six.krs" => KrsPlan,
    bills: "six.bills" => Vec<Bill>,
    calendar: "itb.calendar" => AcademicCalendar,
    done: "local.done" => Vec<DoneEntry>,
    alerts: "app.alerts" => AlertHistory,
}

impl Datasets<'_> {
    pub fn fetched_at(&self, name: &str) -> Option<f64> {
        self.source.fetched_at(name)
    }
    /// Whether a dataset is stored at all (TS: `get(name) !== undefined`).
    pub fn has(&self, name: &str) -> bool {
        self.source.value(name).is_some()
    }
}
