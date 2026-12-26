//! Terminal engine, status reader, text drawing and input encoding.

pub mod status;

// Keeps the pinned engine in the build until task T10 wraps it.
use alacritty_terminal as _;
