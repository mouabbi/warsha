//! The user's own Git, run as a program. Reading needs Git 2.36 or newer (April 2022).

mod diff;
mod refs;
mod status;

pub use diff::{DiffLine, LineKind, parse_diff, side_by_side};
pub use refs::{Branch, Worktree, parse_branches, parse_worktrees};
pub use status::{Change, File, Lines, Status, Upstream, parse_counts, parse_status};

use std::collections::{BTreeSet, HashMap};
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
            Self::Unreadable { command } => {
                write!(f, "The answer of “git {command}” could not be read.")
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

/// Runs `git` in a folder and returns its output unchanged. Hooks and filters of the repository
/// run, as the user expects of a commit. To look at a repository, use [`Repository`].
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
        RunError::Incomplete(_) => GitError::Incomplete { command: command() },
    })?;
    let message = String::from_utf8_lossy(&finished.errors).trim().to_owned();
    // `git diff --no-index` ends with 1 for differences and also for errors.
    let is_error = finished.code != Some(0) && finished.output.is_empty() && !message.is_empty();
    if finished.code.is_some_and(|code| codes.contains(&code)) && !is_error {
        return Ok(finished.output);
    }
    Err(GitError::Failed {
        code: finished.code,
        message,
    })
}

/// A repository with files. Its functions read only. They run no program that the repository names
/// in its own settings, as it can come from anywhere. Those of the user's settings, such as Git
/// LFS, do run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repository {
    pub root: PathBuf,
    /// The Git folder of this worktree, and the one that all worktrees share. Often the same.
    pub git_folder: PathBuf,
    pub shared_folder: PathBuf,
    /// Stands for the last commit before there is one.
    empty_tree: &'static str,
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
            "--show-object-format",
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
        // A folder with a line break in its name (not on Windows) gives more lines.
        let lines: Vec<_> = output.lines().collect();
        let [root, git_folder, shared_folder, format] = lines[..] else {
            return Err(unreadable("rev-parse"));
        };
        Ok(Some(Self {
            root: root.into(),
            git_folder: git_folder.into(),
            shared_folder: shared_folder.into(),
            empty_tree: match format {
                "sha1" => "4b825dc642cb6eb9a060e54bf8d69288fbee4904",
                "sha256" => "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321",
                _ => return Err(unreadable("rev-parse")),
            },
        }))
    }

    fn read(&self, arguments: &[&str], cancel: &Cancel) -> Result<Vec<u8>, GitError> {
        self.read_allowing(&[0], &[], arguments, cancel)
    }

    fn read_allowing(
        &self,
        codes: &[i32],
        settings: &[(String, String)],
        arguments: &[&str],
        cancel: &Cancel,
    ) -> Result<Vec<u8>, GitError> {
        let mut git = git(&self.root);
        // `git diff` writes the index otherwise, and that starts a hook of the repository.
        git.args(["-c", "diff.autoRefreshIndex=false"])
            .args(["-c", "core.hooksPath=/dev/null"]);
        // Reading a missing file of a partial clone would start the network.
        git.env("GIT_NO_LAZY_FETCH", "1")
            .env("GIT_ALLOW_PROTOCOL", "none");
        // Not with `-c`: the name of a filter can contain `=`.
        git.env("GIT_CONFIG_COUNT", settings.len().to_string());
        for (n, (key, value)) in settings.iter().enumerate() {
            git.env(format!("GIT_CONFIG_KEY_{n}"), key);
            git.env(format!("GIT_CONFIG_VALUE_{n}"), value);
        }
        execute(git.args(arguments), codes, arguments, LOCAL, cancel)
    }

    /// Settings that replace the filters of the repository's own settings. Git runs filters on
    /// changed files even to compare them. One that the user has too gets the user's value.
    fn without_filters(&self, cancel: &Cancel) -> Result<Vec<(String, String)>, GitError> {
        let arguments = [
            "config",
            "--show-scope",
            "-z",
            "--get-regexp",
            r"^(filter|lfs\.extension)\.",
        ];
        let output = self.read_allowing(&[0, 1], &[], &arguments, cancel)?;
        let output = String::from_utf8(output).map_err(|_| unreadable("config"))?;
        replaced_filters(&output).ok_or_else(|| unreadable("config"))
    }
}

/// See [`Repository::without_filters`]. `None` if this is no list of settings with their scopes.
fn replaced_filters(output: &str) -> Option<Vec<(String, String)>> {
    let mut trusted = HashMap::new();
    let mut names = BTreeSet::new();
    let mut has_extension = false;
    let mut values = output.split_terminator('\0');
    while let Some(scope) = values.next() {
        let entry = values.next()?;
        // A name alone means "true".
        let (key, value) = entry.split_once('\n').unwrap_or((entry, "true"));
        let is_filter = key.starts_with("filter.");
        if matches!(scope, "system" | "global") {
            if is_filter {
                trusted.insert(key, value);
            }
        } else if !is_filter {
            has_extension = true;
        } else if let Some((name, _)) = key.rsplit_once('.') {
            names.insert(name);
        }
    }
    // Git LFS runs the programs of its extensions, also those of the repository's settings. No
    // filter of the user runs then: LFS can have any name there.
    if has_extension {
        names.extend(
            trusted
                .keys()
                .filter_map(|key| Some(key.rsplit_once('.')?.0)),
        );
        trusted.clear();
    }
    let parts = [
        ("clean", ""),
        ("smudge", ""),
        ("process", ""),
        ("required", "false"),
    ];
    let setting = |name: &str| {
        parts.map(|(part, none)| {
            let key = format!("{name}.{part}");
            let value = trusted
                .get(key.as_str())
                .copied()
                .unwrap_or(none)
                .to_owned();
            (key, value)
        })
    };
    Some(names.into_iter().flat_map(setting).collect())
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

#[cfg(test)]
mod tests {
    use super::replaced_filters;

    #[test]
    fn filters_of_the_user_stay_unless_lfs_would_run_programs_of_the_repository() {
        let user = "global\0filter.lfs.clean\ngit-lfs clean\0global\0filter.lfs.required\ntrue\0";
        let both = |settings: &str| {
            let settings = replaced_filters(settings).expect("a list");
            settings
                .into_iter()
                .map(|(key, value)| format!("{key}={value}"))
                .collect::<Vec<_>>()
        };
        assert_eq!(both(user), [""; 0]);
        let none = [
            "filter.lfs.clean=",
            "filter.lfs.smudge=",
            "filter.lfs.process=",
            "filter.lfs.required=false",
        ];
        // The repository replaces the program: the one of the user comes back.
        let kept = both(&format!("{user}local\0filter.lfs.clean\nevil\0"));
        assert_eq!(kept[0], "filter.lfs.clean=git-lfs clean");
        for scope in ["local", "worktree"] {
            let extension = format!("{user}{scope}\0lfs.extension.x.clean\nevil\0");
            assert_eq!(both(&extension), none, "{scope}");
        }
        let own = format!("{user}global\0lfs.extension.x.clean\nmine\0");
        assert_eq!(both(&own), [""; 0], "the user's own extension");
        assert_eq!(replaced_filters("local\0"), None);
    }
}
