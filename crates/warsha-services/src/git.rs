//! The user's own Git, run as a program. Reading needs Git 2.36 or newer (April 2022).

mod diff;
mod refs;
mod status;

pub use diff::{DiffLine, LineKind, parse_diff, side_by_side};
pub use refs::{Branch, Worktree, parse_branches, parse_worktrees};
pub use status::{Change, File, Lines, Status, Upstream, parse_counts, parse_status};

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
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
    /// The output is not what Git documents.
    Unreadable {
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
            Self::Unreadable { command } => {
                write!(f, "The answer of “git {command}” could not be read.")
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
    execute(
        git(folder).args(arguments),
        codes,
        arguments,
        limits,
        cancel,
    )
}

fn execute(
    git: &mut Command,
    codes: &[i32],
    arguments: &[&str],
    limits: Limits,
    cancel: &Cancel,
) -> Result<Vec<u8>, GitError> {
    let command = || arguments.first().copied().unwrap_or_default().to_owned();
    let finished = process::run(git, limits, cancel).map_err(|error| match error {
        RunError::Start(error) if error.kind() == io::ErrorKind::NotFound => GitError::NotInstalled,
        RunError::Start(error) => GitError::Start(error),
        RunError::Cancelled => GitError::Cancelled,
        RunError::TimedOut => GitError::TimedOut {
            command: command(),
            limit: limits.time,
        },
        RunError::TooMuch(_) => GitError::TooMuchOutput { command: command() },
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

/// A repository with files. Its functions read only, and never run a program that the repository
/// names for showing differences.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub root: PathBuf,
    /// The Git folder of this worktree, and the one that all worktrees share. Often the same.
    pub git_folder: PathBuf,
    pub shared_folder: PathBuf,
}

impl Repository {
    /// The repository that a folder is in. `None` if there is none, or one without files.
    pub fn find(folder: &Path, cancel: &Cancel) -> Result<Option<Self>, GitError> {
        let arguments = [
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ];
        // The messages are compared below.
        let output = execute(
            git(folder).env("LC_ALL", "C").args(arguments),
            &[0],
            &arguments,
            LOCAL,
            cancel,
        );
        let output = match output {
            Err(GitError::Failed { message, .. })
                if ["not a git repository", "must be run in a work tree"]
                    .iter()
                    .any(|none| message.contains(none)) =>
            {
                return Ok(None);
            }
            output => text(&output?),
        };
        let mut paths = output.lines().map(PathBuf::from);
        match (paths.next(), paths.next(), paths.next()) {
            (Some(root), Some(git_folder), Some(shared_folder)) => Ok(Some(Self {
                root,
                git_folder,
                shared_folder,
            })),
            _ => Err(unreadable("rev-parse")),
        }
    }

    fn read(&self, arguments: &[&str], cancel: &Cancel) -> Result<Vec<u8>, GitError> {
        run(&self.root, arguments, LOCAL, cancel)
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn unreadable(command: &str) -> GitError {
    GitError::Unreadable {
        command: command.to_owned(),
    }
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
    // Set when a hook or another Git program started the app. They would beat the folder.
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_PREFIX",
        "GIT_NAMESPACE",
    ] {
        git.env_remove(name);
    }
    git
}
