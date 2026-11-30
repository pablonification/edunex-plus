//! Where the engine's data comes from (`src/engine/sources`): each [`source::Source`] (Edunex, SIX, ITB's
//! public pages) with its feeds, and how a read leaves out a row it doesn't understand ([`skipped`]).

pub mod six;
pub mod skipped;
pub mod source;
