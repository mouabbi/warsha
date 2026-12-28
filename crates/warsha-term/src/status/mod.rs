//! Reads what programs say about themselves in terminal output (SPEC.md, section 6.4).
//!
//! [`StatusReader`] looks at the output before the terminal engine does. It only borrows the
//! bytes, so the engine always receives them unchanged.

mod osc;
pub(crate) use osc::folder_url;
mod program;
mod reader;

pub use program::{Kind, ProgramReport, SUPPORT_REPLY, State};
pub use reader::{MAX_SEQUENCE, StatusReader};

/// One fact found in the output. Every text in it comes from an untrusted program. It holds no
/// control characters, but may hold invisible characters or change the text direction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StatusEvent {
    /// The current folder: OSC 7, or OSC 9;9 as Windows shells send it.
    Folder(Folder),
    /// Progress of the running program: OSC 9;4.
    Progress(Progress),
    /// A message for the user: OSC 9 or OSC 777.
    Notification { title: Option<String>, body: String },
    /// A shell integration mark: OSC 133.
    Prompt(PromptMark),
    /// A program status report: OSC 7501.
    Program(ProgramReport),
    /// A program asks if OSC 7501 is supported. Write [`SUPPORT_REPLY`] to it before the engine
    /// handles the same output: programs take a device attributes reply that comes first as "no".
    SupportQuery,
    /// A full reset of the terminal (`ESC c`). It removes all program status records.
    Reset,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// The host named in OSC 7. Compare it with the pane's own host before using the path.
    pub host: Option<String>,
    /// The path as sent. A Windows path from OSC 7 can start with a slash: `/C:/Users`.
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Remove,
    Set(u8),
    Error(Option<u8>),
    Indeterminate,
    Paused(Option<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptMark {
    /// A new prompt begins, so the previous program has ended.
    PromptStart,
    /// The user's input begins.
    InputStart,
    /// The command runs and its output begins.
    OutputStart,
    /// The command ended, with its exit code when the shell gave one.
    CommandEnd { exit: Option<i32> },
}
