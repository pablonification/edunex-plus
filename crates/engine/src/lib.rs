//! The engine (ADR 0019), ported from `src/engine`: its seams (a [`clock::Clock`], a
//! [`http::transport::Transport`]), each site's line ([`http::pace`]), the saved datasets ([`store`]), and
//! its errors.

pub mod alerts;
pub mod clock;
pub mod engine;
pub mod errors;
pub mod html;
pub mod http;
pub mod report;
pub mod sources;
pub mod store;
pub mod sync;

pub use clock::{Clock, FakeClock, Millis, SystemClock};
pub use engine::{Engine, EngineDeps, Event, Snapshot};
pub use errors::{EngineError, ErrorKind};
