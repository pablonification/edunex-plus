//! The desktop app's parts that aren't the window: its data (the engine on this computer's saved data, or
//! the demo's) and the OS's notifications. The window (`main.rs`) draws what these hand it; tests run them
//! without one.

pub mod data;
pub mod launcher;
pub mod notify;
pub mod os;
