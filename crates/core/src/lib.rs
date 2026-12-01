//! What both the desktop and the phone share, ported from `src/core` (ADR 0019): the datasets' shapes,
//! their content hash, JSON written as JavaScript writes it, and the words on screen.

pub mod attendance;
pub mod check_in;
pub mod curriculum_slots;
pub mod done;
pub mod exams;
pub mod fingerprint;
pub mod format;
pub mod grades;
pub mod hash;
pub mod honors;
pub mod intl;
pub mod js;
pub mod json;
pub mod links;
pub mod model_support;
pub mod models;
pub mod planner;
pub mod schedule;
pub mod strings;
pub mod task_edits;
pub mod tasks;
pub mod todo;
pub mod wib;

pub use hash::{hash_of, hash_of_serialize};
pub use models::datasets::Dataset;
pub use strings::{Lang, Var, Wording, translate, translate_with};
