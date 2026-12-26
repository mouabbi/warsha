//! The user's own Git, run as a program.

use std::fmt;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::process::{self, Cancel, Limits, RunError};

/// For commands that only read this computer's disk.
pub const LOCAL: Limits = Limits {
    time: Duration::from_secs(15),
    output: 16 * 1024 * 1024,
};
/// For commands that use the network or write many files.
pub const LONG: Limits = Limits {
    time: Duration::from_secs(120),
    ..LOCAL
};

#[derive(Debug)]
pub enum GitError {
    NotInstalled,
    Start(io::Error),
    Cancelled,
    TimedOut {
        command: String,
        limit: Duration,
    },
    TooMuchOutput {
        command: String,
    },
    /// Git ended, but what it left running, such as a program of a hook, holds its output open.
    /// A command that changes something did so.
    Incomplete {
        command: String,
    },
    /// Git's own message, in the user's language.
    Failed {
        code: Option<i32>,
        message: String,
    },
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInstalled => f.write_str("Git is not installed, or not in PATH."),
            Self::Start(error) => write!(f, "Git did not start: {error}"),
            Self::Cancelled => f.write_str("Cancelled."),
            Self::TimedOut { command, limit } => {
                write!(
                    f,
                    "“git {command}” did not finish within {} seconds and was stopped.",
                    limit.as_secs()
                )
            }
            Self::TooMuchOutput { command } => {
                write!(f, "“git {command}” has too many results to show.")
            }
            Self::Incomplete { command } => {
                write!(f, "“git {command}” ended without all of its output.")
            }
            Self::Failed { code, message } if message.is_empty() => match code {
                Some(code) => write!(f, "Git ended with code {code}."),
                None => f.write_str("Git was stopped."),
            },
            Self::Failed { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for GitError {}

/// Runs `git` in a folder and returns its output unchanged.
///
/// Paths among the arguments are taken as they are, without patterns. Put them after `--`.
pub fn run(
    folder: &Path,
    arguments: &[&str],
    limits: Limits,
    cancel: &Cancel,
) -> Result<Vec<u8>, GitError> {
    run_allowing(&[0], folder, arguments, limits, cancel)
}

/// Like [`run`], for commands where other exit codes are no error either.
pub fn run_allowing(
    codes: &[i32],
    folder: &Path,
    arguments: &[&str],
    limits: Limits,
    cancel: &Cancel,
) -> Result<Vec<u8>, GitError> {
    let command = || arguments.first().copied().unwrap_or_default().to_owned();
    let finished =
        process::run(git(folder).args(arguments), limits, cancel).map_err(|error| match error {
            RunError::Start(error) if error.kind() == io::ErrorKind::NotFound => {
                GitError::NotInstalled
            }
            RunError::Start(error) => GitError::Start(error),
            RunError::Cancelled => GitError::Cancelled,
            RunError::TimedOut => GitError::TimedOut {
                command: command(),
                limit: limits.time,
            },
            RunError::TooMuch(_) => GitError::TooMuchOutput { command: command() },
            RunError::Incomplete(_) => GitError::Incomplete { command: command() },
        })?;
    if finished.code.is_some_and(|code| codes.contains(&code)) {
        return Ok(finished.output);
    }
    let message = String::from_utf8_lossy(&finished.errors).trim().to_owned();
    Err(GitError::Failed {
        code: finished.code,
        message,
    })
}

fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.arg("-C").arg(folder).arg("--literal-pathspecs");
    for setting in [
        "core.quotePath=false",
        // Windows stops at 260 characters otherwise.
        "core.longPaths=true",
        // A repository can name any program here, and we read it without a click.
        "core.fsmonitor=false",
    ] {
        git.args(["-c", setting]);
    }
    // Nobody could answer a question in a terminal, and reading must not disturb Git commands
    // that the user or an agent runs at the same time.
    git.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0");
    // Set when a hook or another Git program started the app: `git rev-parse --local-env-vars`,
    // and what would change the meaning of our arguments.
    for name in [
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
        "GIT_DIFF_OPTS",
        "GIT_DIR",
        "GIT_EXTERNAL_DIFF",
        "GIT_GLOB_PATHSPECS",
        "GIT_GRAFT_FILE",
        "GIT_ICASE_PATHSPECS",
        "GIT_IMPLICIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_NAMESPACE",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_NO_REPLACE_OBJECTS",
        "GIT_OBJECT_DIRECTORY",
        "GIT_PREFIX",
        "GIT_REPLACE_REF_BASE",
        "GIT_SHALLOW_FILE",
        "GIT_WORK_TREE",
    ] {
        git.env_remove(name);
    }
    git
}
