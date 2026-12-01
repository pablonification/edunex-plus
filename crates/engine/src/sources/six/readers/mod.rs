//! SIX's record pages (`six/readers/*`): the transcript, graduation progress, curricula, study plan (KRS),
//! UKT bills, registered schemes and a course's syllabus, each read the same way the TypeScript readers do.

pub mod bills;
pub mod common;
pub mod curriculum;
pub mod grades;
pub mod krs;
pub mod progress;
pub mod syllabus;
pub mod transcript;
