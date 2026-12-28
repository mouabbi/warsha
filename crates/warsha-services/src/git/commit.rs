//! Commits chosen files. Unlike reading, this runs the hooks, filters and signing program that the
//! repository and the user have set, as `git commit` does.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use super::{Answer, Change, File, GitError, LOCAL, Repository, execute, git, plain_git, text};
use crate::process::{Cancel, Limits};

/// A hook can run all tests, and a signing program can wait for a password.
const COMMIT: Limits = Limits {
    time: Duration::from_secs(600),
    ..LOCAL
};

impl File {
    /// Why this one cannot be in a commit, if it cannot.
    pub fn not_for_commit(&self) -> Option<GitError> {
        let names = [Some(&self.path), self.old_path.as_ref()];
        if self.conflict {
            Some(GitError::Conflict)
        } else if self.untracked && self.path.ends_with('/') {
            // Git would write down only its last commit, and nobody else could get the files.
            Some(GitError::OtherRepository)
        } else if (names.into_iter().flatten())
            .any(|name| name.contains(char::REPLACEMENT_CHARACTER))
        {
            Some(GitError::UnreadableName)
        } else {
            None
        }
    }
}

impl Repository {
    /// Commits these files as they are on the disk, and nothing else: what was already chosen for
    /// the next commit in other files stays chosen. After an error, all is as before, except with
    /// [`GitError::IndexIsOld`].
    ///
    /// The commit is prepared in an index of its own. `git commit --only` would take the file on
    /// the disk also for one that the user took out of the repository, and for the old name of a
    /// renamed one.
    pub fn commit(&self, files: &[&File], message: &str) -> Result<(), GitError> {
        if let Some(error) = files.iter().find_map(|file| file.not_for_commit()) {
            return Err(error);
        }
        if files.is_empty() {
            return Err(GitError::NoFiles);
        }
        let unfinished = ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"];
        if (unfinished.iter()).any(|name| self.git_folder.join(name).exists()) {
            return Err(GitError::Unfinished);
        }
        if !self.change(&["ls-files", "--unmerged"], None)?.is_empty() {
            return Err(GitError::Conflict);
        }
        let (mut gone, mut there) = (Vec::new(), Vec::new());
        for file in files {
            let list = if is_gone(file) { &mut gone } else { &mut there };
            list.push(file.path.as_str());
            gone.extend(moved_from(file));
        }

        let index = self.temporary("index");
        let before = self.head()?;
        if let Some(commit) = &before {
            self.change(&["read-tree", commit], Some(&index))?;
        }
        let remove = ["rm", "--cached", "--force", "--quiet", "--ignore-unmatch"];
        self.change_files(&remove, &gone, Some(&index))?;
        // A file that is ignored was added with that option before.
        self.change_files(&["add", "--force"], &there, Some(&index))?;
        if before.is_some() && !self.has_changes(&index)? {
            return Err(GitError::NoChanges);
        }
        // The index has all files of that commit, so it would undo a newer one.
        if self.head()? != before {
            return Err(GitError::Moved);
        }
        let message = format!("--message={message}");
        let arguments = ["commit", "--quiet", "--cleanup=whitespace", &message];
        let mut commit = plain_git(&self.root);
        // Cleaning up looks at the index to know what is still needed, and this one is not the real
        // one.
        commit.args(["-c", "maintenance.auto=false"]);
        commit.env("GIT_INDEX_FILE", &index.path).args(arguments);
        match execute(&mut commit, &[0], &arguments, COMMIT, &Cancel::default()) {
            // A hook left a program running. Whether Git did its part can be seen.
            Err(GitError::Incomplete { .. }) if self.head()? != before => {}
            result => {
                result?;
            }
        }
        // Another Git command, such as one of an agent, can hold the index for a moment.
        let committed = [gone, there].concat();
        let mut tries = 0;
        loop {
            match self.change_files(&["reset", "--quiet"], &committed, None) {
                Ok(()) => return Ok(()),
                Err(_) if tries < 20 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(150));
                }
                Err(error) => {
                    return Err(GitError::IndexIsOld {
                        message: error.to_string(),
                    });
                }
            }
        }
    }

    /// Runs Git for these files, whose names are no patterns.
    fn change_files(
        &self,
        arguments: &[&str],
        paths: &[&str],
        index: Option<&Temporary>,
    ) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        // Windows takes only 32,767 letters of arguments.
        let file = self.temporary("paths");
        let content: String = paths.iter().flat_map(|path| [path, "\0"]).collect();
        fs::write(&file.path, content).map_err(GitError::Start)?;
        let from = format!("--pathspec-from-file={}", file.path.display());
        let arguments = [arguments, &[&from, "--pathspec-file-nul"]].concat();
        self.change(&arguments, index).map(|_| ())
    }

    /// Runs Git, with an index of our own if one is given.
    fn change(&self, arguments: &[&str], index: Option<&Temporary>) -> Result<Vec<u8>, GitError> {
        self.change_allowing(&[0], arguments, index)
            .map(|answer| answer.output)
    }

    fn change_allowing(
        &self,
        codes: &[i32],
        arguments: &[&str],
        index: Option<&Temporary>,
    ) -> Result<Answer, GitError> {
        let mut git = git(&self.root);
        if let Some(index) = index {
            git.env("GIT_INDEX_FILE", &index.path);
        }
        git.args(arguments);
        execute(&mut git, codes, arguments, COMMIT, &Cancel::default())
    }

    fn head(&self) -> Result<Option<String>, GitError> {
        let arguments = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
        let answer = self.change_allowing(&[0, 1], &arguments, None)?;
        let head = text(&answer.output).trim().to_owned();
        Ok(Some(head).filter(|head| !head.is_empty()))
    }

    fn has_changes(&self, index: &Temporary) -> Result<bool, GitError> {
        let arguments = [
            "diff-index",
            "--cached",
            "--raw",
            "--no-ext-diff",
            "--ignore-submodules=none",
            "HEAD",
            "--",
        ];
        Ok(!self.change(&arguments, Some(index))?.is_empty())
    }

    fn temporary(&self, what: &str) -> Temporary {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("warsha-{what}-{}-{number}", std::process::id());
        Temporary {
            path: self.git_folder.join(name),
        }
    }
}

/// Whether the commit takes the file away. The user can have taken it out of the repository and
/// kept it on the disk.
fn is_gone(file: &File) -> bool {
    let deleted = Some(Change::Deleted);
    file.unstaged == deleted || (file.staged == deleted && file.unstaged.is_none())
}

/// The name that a renamed file had. The original of a copy did not change.
fn moved_from(file: &File) -> Option<&str> {
    let is_copy = [file.staged, file.unstaged].contains(&Some(Change::Copied));
    file.old_path.as_deref().filter(|_| !is_copy)
}

/// A file in the Git folder that is gone after its use.
struct Temporary {
    path: PathBuf,
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
        // Git writes a new index beside the old one. It stays when Git had to be stopped.
        let _ = fs::remove_file(self.path.with_extension("lock"));
    }
}
