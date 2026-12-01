//! The problem report (`src/engine/report`, ADRs 0007 and 0014): the pages behind a read that went wrong
//! ([`kept`]), scrubbed of everything personal ([`scrub`]) into a report ([`build`]) that still fails the
//! same check ([`reread`]), with the markup of the rows left out ([`cells`]) and the shape of an Edunex item
//! that didn't fit ([`json_shape`]); and the reports on their way to the maintainer's relay ([`outbox`],
//! [`relay`]).

pub mod build;
pub mod cells;
pub mod json_shape;
pub mod kept;
pub mod outbox;
pub mod relay;
pub mod reread;
pub mod scrub;

pub use build::{ReportInput, build_report};
pub use kept::{FeedHistory, FeedNotes, Kept, KeptEvent, KeptKind, KeptPages};
