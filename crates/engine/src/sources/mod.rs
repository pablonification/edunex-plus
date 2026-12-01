//! Where the engine's data comes from (`src/engine/sources`): each [`source::Source`] (Edunex, SIX, ITB's
//! public pages) with its feeds, and how a read leaves out a row it doesn't understand ([`skipped`]).

pub mod edunex;
pub mod six;
pub mod skipped;
pub mod source;

use source::Source;
use std::sync::Arc;

/// Every source the engine runs (Edunex's and ITB's join as they're ported).
pub fn sources() -> Vec<Arc<dyn Source>> {
    vec![Arc::new(six::Six)]
}
