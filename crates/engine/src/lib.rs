//! The engine (ADR 0019), ported from `src/engine`: its seams (a [`clock::Clock`], a
//! [`http::transport::Transport`]), each site's line ([`http::pace`]), the saved datasets ([`store`]), and
//! its errors.

pub mod clock;
pub mod errors;
pub mod http;
pub mod store;
pub mod sync;

pub use clock::{Clock, FakeClock, Millis, SystemClock};
pub use errors::{EngineError, ErrorKind};
