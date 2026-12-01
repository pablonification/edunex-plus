//! Private copies of the `src/core` helpers the alerts and the report reason with, ported as the detectors
//! need them. `crates/core` is another child's right now: these move there (and go from here) once it has
//! them. Each file says where in `src/core` it comes from.

pub mod attendance;
pub mod digest;
pub mod exams;
pub mod js;
pub mod meetings;
pub mod records;
pub mod schedule;
pub mod time;
