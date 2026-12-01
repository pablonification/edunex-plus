//! Where the engine's data comes from (`src/engine/sources`): each [`source::Source`] (Edunex, SIX, ITB's
//! public pages) with its feeds, and how a read leaves out a row it doesn't understand ([`skipped`]).

pub mod differential;
pub mod edunex;
pub mod itb;
pub mod six;
pub mod skipped;
pub mod source;

use source::Source;
use std::sync::Arc;

/// Every source the engine runs, in `src/engine/sources/index.ts`' order.
pub fn sources() -> Vec<Arc<dyn Source>> {
    vec![
        Arc::new(edunex::Edunex),
        Arc::new(six::Six),
        Arc::new(itb::Itb),
    ]
}
