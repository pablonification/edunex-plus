//! The network: one door ([`transport`]), the write wall's list of reads ([`reads`]), and each site's
//! line ([`pace`]).

pub mod pace;
pub mod reads;
pub mod transport;
