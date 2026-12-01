//! The network: one door ([`transport`]), the write wall's list of reads ([`reads`]), each site's line
//! ([`pace`]), and the network's own sign-in answering for a site ([`network_sign_in`]).

pub mod network_sign_in;
pub mod pace;
pub mod reads;
pub mod transport;
