//! Commits chosen files. Unlike reading, this runs the hooks, filters and signing program that the
//! repository and the user have set, as `git commit` does.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::{Change, File, GitError, LOCAL, Repository, run};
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
    /// the next commit in other files stays chosen. After an error, all is as before, except when Git
    /// had to be stopped after ten minutes.
    ///
    /// It cannot be cancelled, as a stopped Git can leave the repository locked.
    pub fn commit(&self, files: &[&File], message: &str) -> Result<(), GitError> {
        if let Some(error) = files.iter().find_map(|file| file.not_for_commit()) {
            return Err(error);
        }
        // Without a path, Git would commit what was chosen before.
        if files.is_empty() {
            return Err(GitError::NoFiles);
        }
        let new: Vec<_> = files.iter().filter(|file| file.untracked).collect();
        let new = new.into_iter().map(|file| file.path.as_str());
        let new = PathFile::new(&self.git_folder, new).map_err(GitError::Start)?;
        let all = files.iter().flat_map(|file| {
            // The original of a copy did not change.
            let is_copy = [file.staged, file.unstaged].contains(&Some(Change::Copied));
            let old = file.old_path.as_deref().filter(|_| !is_copy);
            [Some(file.path.as_str()), old].into_iter().flatten()
        });
        let all = PathFile::new(&self.git_folder, all).map_err(GitError::Start)?;
        let git = |arguments: &[&str], paths: &PathFile| {
            let from = format!("--pathspec-from-file={}", paths.path.display());
            let mut arguments = arguments.to_vec();
            arguments.extend([from.as_str(), "--pathspec-file-nul"]);
            run(&self.root, &arguments, COMMIT, &Cancel::default())
        };
        // Git does not commit files that it does not know. Only their names are told here.
        let is_told = new.count > 0;
        // Such as a program that a hook left running. Git did its part.
        let done = |result| match result {
            Ok(_) | Err(GitError::Incomplete { .. }) => Ok(()),
            Err(error) => Err(error),
        };
        let told = if is_told {
            done(git(&["add", "--intent-to-add"], &new))
        } else {
            Ok(())
        };
        let message = format!("--message={message}");
        let commit = ["commit", "--quiet", "--only", &message];
        let committed = told.and_then(|()| done(git(&commit, &all)));
        if committed.is_err() && is_told {
            // The first error says more than one of this.
            let _ = git(&["reset", "--quiet"], &new);
        }
        committed
    }
}

/// Paths for Git in a file, as Windows takes only 32,767 letters of arguments.
struct PathFile {
    path: PathBuf,
    count: usize,
}

impl PathFile {
    fn new<'a>(folder: &Path, paths: impl Iterator<Item = &'a str>) -> io::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("warsha-paths-{}-{number}", std::process::id());
        let mut file = Self {
            path: folder.join(name),
            count: 0,
        };
        let mut content = Vec::new();
        for path in paths {
            content.extend_from_slice(path.as_bytes());
            content.push(0);
            file.count += 1;
        }
        fs::File::create(&file.path)?.write_all(&content)?;
        Ok(file)
    }
}

impl Drop for PathFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
