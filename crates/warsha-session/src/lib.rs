//! Session backends: ConPTY for quick local shells, hc for sessions that survive.

pub mod hc;
#[cfg(windows)]
pub mod local;
pub mod program;
pub mod shells;
