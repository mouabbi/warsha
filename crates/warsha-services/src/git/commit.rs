//! Commits chosen files. Unlike reading, this runs the hooks, filters and signing program that the
//! repository and the user have set, as `git commit` does.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::Duration;

use super::{
    Change, File, GitError, LOCAL, Repository, execute, execute_with, git, plain_git, text,
    unreadable,
};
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
    /// The commit is prepared in a copy of the index. `git commit --only` would take the file on
    /// the disk also for one that the user took out of the repository, and for the old name of a
    /// renamed one.
    pub fn commit(&self, files: &[&File], message: &str) -> Result<(), GitError> {
        if let Some(error) = files.iter().find_map(|file| file.not_for_commit()) {
            return Err(error);
        }
        if files.is_empty() {
            return Err(GitError::NoFiles);
        }
        self.must_be_finished()?;
        let (mut gone, mut there) = (Vec::new(), Vec::new());
        for file in files {
            let on_disk = self.root.join(&file.path);
            if is_gone(file, &on_disk) {
                gone.push(file.path.as_str());
            } else if is_folder(&on_disk) && !on_disk.join(".git").exists() {
                // It became a folder, and Git would take everything in it.
                return Err(GitError::Moved);
            } else {
                there.push(file.path.as_str());
            }
            gone.extend(moved_from(file));
        }
        let chosen: BTreeSet<_> = gone
            .iter()
            .chain(&there)
            .map(|path| path.as_bytes())
            .collect();

        let before = self.head()?;
        let base = before.as_deref().unwrap_or(self.empty_tree);
        let index = self.copy_index().map_err(GitError::Start)?;
        if !self
            .change(&["ls-files", "--unmerged"], Some(&index))?
            .is_empty()
        {
            return Err(GitError::Conflict);
        }
        // The other files are in the copy as they are in the last commit.
        let staged = self.differences(base, &index)?;
        let others = staged
            .iter()
            .filter(|entry| !chosen.contains(&entry.path[..]));
        let mut entries: Vec<_> = others
            .map(|entry| (&entry.path[..], &entry.old[..]))
            .collect();
        let nothing = format!("0 {}", "0".repeat(self.empty_tree.len()));
        entries.extend(
            gone.iter()
                .map(|path| (path.as_bytes(), nothing.as_bytes())),
        );
        self.set_entries(&entries, Some(&index))?;
        self.add(&there, &index)?;
        let changes = self.differences(base, &index)?;
        if changes.is_empty() {
            return Err(GitError::NoChanges);
        }
        // Whatever the reason is, such as a file that became a link to a folder: nothing else gets
        // in. Git can write a name with other capitals when the disk does not tell them apart.
        let small: BTreeSet<_> = chosen
            .iter()
            .map(|path| path.to_ascii_lowercase())
            .collect();
        let is_chosen = |entry: &Entry| small.contains(&entry.path.to_ascii_lowercase());
        if (changes.iter()).any(|entry| !entry.new.starts_with(b"000000 ") && !is_chosen(entry)) {
            return Err(GitError::Moved);
        }

        // The copy has all files of that commit, so it would undo a newer one.
        self.must_be_finished()?;
        if self.head()? != before {
            return Err(GitError::Moved);
        }
        // First the real index, as Warsha can be closed while a hook runs. If the commit is refused
        // then, its files are staged, and nothing is lost. Another program that commits meanwhile
        // can take them along, as they can be with files that the user staged.
        let entries: Vec<_> = changes
            .iter()
            .map(|entry| (&entry.path[..], &entry.new[..]))
            .collect();
        self.set_entries_soon(&entries)?;
        if let Err(error) = self.commit_index(&index, message, before.as_deref()) {
            // After a commit of another program, which took the staged files along, the old
            // entries would undo them.
            if self.head().is_ok_and(|now| now == before) {
                self.take_back(&changes, &staged);
            }
            return Err(error);
        }

        // A hook can add files, or change them.
        let arguments = ["diff-tree", "-r", base, "HEAD"];
        let by_hook = self
            .change(&[&arguments[..], &RAW].concat(), None)
            .and_then(|output| {
                let committed = parse_entries(&output).ok_or_else(|| unreadable("diff-tree"))?;
                let is_other = |entry: &&Entry| {
                    !changes.contains(entry)
                        && !staged.iter().any(|staged| {
                            staged.path == entry.path && !chosen.contains(&entry.path[..])
                        })
                };
                let entries = committed.iter().filter(is_other);
                let entries: Vec<_> = entries
                    .map(|entry| (&entry.path[..], &entry.new[..]))
                    .collect();
                self.set_entries_soon(&entries)
            });
        by_hook.map_err(|error| GitError::IndexIsOld {
            message: error.to_string(),
        })
    }

    /// Puts the entries of the real index back that `changes` replaced. `staged` is what it had
    /// otherwise than the last commit.
    fn take_back(&self, changes: &[Entry], staged: &[Entry]) {
        let was = |entry: &Entry| {
            staged
                .iter()
                .find(|staged| staged.path == entry.path)
                .cloned()
        };
        let mut entries: Vec<_> = changes
            .iter()
            .map(|entry| {
                (
                    &entry.path[..],
                    was(entry).map_or(entry.old.clone(), |was| was.new),
                )
            })
            .collect();
        // A file takes the place of a folder with the same name, and the other way round.
        let is_in = |path: &[u8], folder: &[u8]| {
            path.strip_prefix(folder)
                .is_some_and(|rest| rest.first() == Some(&b'/'))
        };
        let replaced = staged.iter().filter(|staged| {
            changes
                .iter()
                .any(|entry| is_in(&staged.path, &entry.path) || is_in(&entry.path, &staged.path))
        });
        entries.extend(replaced.map(|entry| (&entry.path[..], entry.new.clone())));
        // What goes makes room first.
        entries.sort_by_key(|(_, entry)| !entry.starts_with(b"000000 "));
        let entries: Vec<_> = entries
            .iter()
            .map(|(path, entry)| (*path, &entry[..]))
            .collect();
        // The first error says more than one of this.
        let _ = self.set_entries_soon(&entries);
    }

    fn commit_index(
        &self,
        index: &Temporary,
        message: &str,
        before: Option<&str>,
    ) -> Result<(), GitError> {
        let message = format!("--message={message}");
        let arguments = ["commit", "--quiet", "--cleanup=whitespace", &message];
        let mut commit = plain_git(&self.root);
        // Cleaning up looks at the index to know what is still needed, and this one is not the real
        // one.
        commit.args(["-c", "maintenance.auto=false"]);
        commit.env("GIT_INDEX_FILE", &index.path).args(arguments);
        match execute(&mut commit, &[0], &arguments, COMMIT, &Cancel::default()) {
            // A hook left a program running, or needs too long after the commit. Whether Git did
            // its part can be seen.
            Err(GitError::Incomplete { .. } | GitError::TimedOut { .. })
                if self.head()?.as_deref() != before =>
            {
                Ok(())
            }
            result => result.map(|_| ()),
        }
    }

    fn must_be_finished(&self) -> Result<(), GitError> {
        let unfinished = ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"];
        if (unfinished.iter()).any(|name| self.git_folder.join(name).exists()) {
            return Err(GitError::Unfinished);
        }
        Ok(())
    }

    /// Git knows from the index which files it need not read again, and for that also looks at the
    /// time of the index itself.
    fn copy_index(&self) -> io::Result<Temporary> {
        let copy = self.temporary("index");
        let index = self.git_folder.join("index");
        let time = match fs::metadata(&index) {
            Ok(data) => data.modified()?,
            // Before the first `git add`.
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(copy),
            Err(error) => return Err(error),
        };
        fs::copy(&index, &copy.path)?;
        let file = fs::File::options().write(true).open(&copy.path)?;
        file.set_modified(time)?;
        Ok(copy)
    }

    /// Takes these files from the disk. Their names are no patterns.
    fn add(&self, paths: &[&str], index: &Temporary) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        // Windows takes only 32,767 letters of arguments.
        let file = self.temporary("paths");
        let content: String = paths.iter().flat_map(|path| [path, "\0"]).collect();
        fs::write(&file.path, content).map_err(GitError::Start)?;
        let from = format!("--pathspec-from-file={}", file.path.display());
        // A file that is ignored was added with `--force` before.
        let arguments = ["add", "--force", &from, "--pathspec-file-nul"];
        self.change(&arguments, Some(index)).map(|_| ())
    }

    /// What an index has otherwise than a commit.
    fn differences(&self, base: &str, index: &Temporary) -> Result<Vec<Entry>, GitError> {
        let arguments = [&["diff-index", "--cached", base][..], &RAW].concat();
        let output = self.change(&arguments, Some(index))?;
        parse_entries(&output).ok_or_else(|| unreadable("diff-index"))
    }

    /// Writes entries, as mode and name of the content, into an index, or takes them out.
    fn set_entries(
        &self,
        entries: &[(&[u8], &[u8])],
        index: Option<&Temporary>,
    ) -> Result<(), GitError> {
        if entries.is_empty() {
            return Ok(());
        }
        let list = self.temporary("entries");
        let lines = entries
            .iter()
            .flat_map(|(path, entry)| [entry, &b"\t"[..], path, &b"\0"[..]]);
        let lines: Vec<u8> = lines.flatten().copied().collect();
        fs::write(&list.path, lines).map_err(GitError::Start)?;
        let input = fs::File::open(&list.path).map_err(GitError::Start)?;
        let arguments = ["update-index", "-z", "--index-info"];
        let mut git = self.command(&arguments, index);
        let cancel = Cancel::default();
        execute_with(&mut git, input.into(), &[0], &arguments, COMMIT, &cancel).map(|_| ())
    }

    /// Another Git command, such as one of an agent, can hold the real index for a moment.
    fn set_entries_soon(&self, entries: &[(&[u8], &[u8])]) -> Result<(), GitError> {
        let mut tries = 0;
        loop {
            match self.set_entries(entries, None) {
                Err(GitError::Failed { .. }) if tries < 20 => {
                    tries += 1;
                    thread::sleep(Duration::from_millis(150));
                }
                result => return result,
            }
        }
    }

    fn command(&self, arguments: &[&str], index: Option<&Temporary>) -> Command {
        let mut git = git(&self.root);
        if let Some(index) = index {
            git.env("GIT_INDEX_FILE", &index.path);
        }
        git.args(arguments);
        git
    }

    fn change(&self, arguments: &[&str], index: Option<&Temporary>) -> Result<Vec<u8>, GitError> {
        let mut git = self.command(arguments, index);
        execute(&mut git, &[0], arguments, COMMIT, &Cancel::default()).map(|answer| answer.output)
    }

    fn head(&self) -> Result<Option<String>, GitError> {
        let arguments = ["rev-parse", "--verify", "--quiet", "HEAD^{commit}"];
        let mut git = self.command(&arguments, None);
        let answer = execute(&mut git, &[0, 1], &arguments, LOCAL, &Cancel::default())?;
        let head = text(&answer.output).trim().to_owned();
        Ok(Some(head).filter(|head| !head.is_empty()))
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

const RAW: [&str; 6] = [
    "--raw",
    "--no-abbrev",
    "-z",
    "--no-renames",
    "--ignore-submodules=none",
    "--",
];

/// A file in two versions, each as mode and name of the content. Mode 0 stands for no file.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    path: Vec<u8>,
    old: Vec<u8>,
    new: Vec<u8>,
}

/// `:<mode> <mode> <content> <content> <kind>`, and the path as the next part.
fn parse_entries(output: &[u8]) -> Option<Vec<Entry>> {
    let mut parts = output.split(|byte| *byte == 0);
    let mut entries = Vec::new();
    while let Some(line) = parts.next().filter(|line| !line.is_empty()) {
        let mut words = line.strip_prefix(b":")?.split(|byte| *byte == b' ');
        let mut word = || words.next();
        let (old, new, old_content, new_content) = (word()?, word()?, word()?, word()?);
        entries.push(Entry {
            path: parts.next()?.to_vec(),
            old: [old, old_content].join(&b' '),
            new: [new, new_content].join(&b' '),
        });
    }
    Some(entries)
}

/// Not a link to one.
fn is_folder(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|data| data.is_dir())
}

/// Whether the commit takes the file away. The user can have taken it out of the repository and
/// kept it on the disk.
fn is_gone(file: &File, on_disk: &Path) -> bool {
    let deleted = Some(Change::Deleted);
    // It can be back since the status was read.
    let is_there = || on_disk.symlink_metadata().is_ok_and(|data| !data.is_dir());
    (file.unstaged == deleted && !is_there()) || (file.staged == deleted && file.unstaged.is_none())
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
