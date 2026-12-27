//! Changed files, from `git status --porcelain=v2` and `git diff --numstat`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::Path;

use super::{GitError, Repository, text, unreadable};
use crate::process::Cancel;

/// Lines of new files are counted by reading them. Larger files and more files are not counted.
const LARGEST_COUNTED: u64 = 2_000_000;
const MOST_COUNTED: usize = 1000;
/// Git looks for a zero byte in this part to know a binary file.
const BINARY_PART: usize = 8000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` before the first commit.
    pub commit: Option<String>,
    /// `None` when no branch is checked out.
    pub branch: Option<String>,
    pub upstream: Option<Upstream>,
    pub files: Vec<File>,
    /// What Git could not look at, in its own words, for the user.
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    pub name: String,
    /// Commits that only we have, and that only the other side has. `None` if the other side is
    /// gone.
    pub ahead_behind: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
}

/// How many lines changed since the last commit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lines {
    Text {
        added: u32,
        removed: u32,
    },
    Binary,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// From the root of the repository, with `/`.
    pub path: String,
    pub old_path: Option<String>,
    /// What the next commit has.
    pub staged: Option<Change>,
    /// What only the file on disk has.
    pub unstaged: Option<Change>,
    pub untracked: bool,
    pub conflict: bool,
    pub lines: Lines,
}

impl Repository {
    pub fn status(&self, cancel: &Cancel) -> Result<Status, GitError> {
        let settings = self.without_filters(cancel)?;
        let read = |arguments: &[&str]| self.read_allowing(&[0], &settings, arguments, cancel);
        let answer = read(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
            "--find-renames",
            "--ignore-submodules=dirty",
        ])?;
        let mut status = parse_status(&answer.output).ok_or_else(|| unreadable("status"))?;
        status.warning = answer.warning;
        if status.files.iter().any(|file| !file.untracked) {
            let mut arguments = vec!["diff", "--numstat", "-z"];
            arguments.extend(SAFE_DIFF);
            // A file can have the name of the base.
            arguments.extend([self.base(&status), "--"]);
            let output = read(&arguments)?.output;
            let mut counts = parse_counts(&output).ok_or_else(|| unreadable("diff"))?;
            let removed_before = removed_before(&status.files, &counts);
            for file in status.files.iter_mut().filter(|file| !file.untracked) {
                file.lines = counts.remove(&file.path).unwrap_or_default();
                if let Lines::Text { removed, .. } = &mut file.lines {
                    *removed += removed_before.get(&file.path).copied().unwrap_or(0);
                }
            }
        }
        for file in status
            .files
            .iter_mut()
            .filter(|file| file.untracked)
            .take(MOST_COUNTED)
        {
            if cancel.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            file.lines = count_lines(&self.root.join(&file.path)).unwrap_or_default();
        }
        Ok(status)
    }
}

/// A file that was renamed and then changed a lot counts as a deleted and a new one. These are the
/// lines of the deleted one, under the new name.
fn removed_before(files: &[File], counts: &HashMap<String, Lines>) -> HashMap<String, u32> {
    let listed: HashSet<_> = files.iter().map(|file| &file.path).collect();
    let removed = |file: &File| {
        let old = file.old_path.as_ref().filter(|old| !listed.contains(old))?;
        match counts.get(old)? {
            Lines::Text { removed, .. } => Some((file.path.clone(), *removed)),
            _ => None,
        }
    };
    files.iter().filter_map(removed).collect()
}

/// Options of `git diff` for repositories that nobody checked: no programs from their settings,
/// also not from those of a submodule, which is read only when Git looks into it.
pub(super) const SAFE_DIFF: [&str; 6] = [
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--find-renames",
    "--submodule=short",
    "--ignore-submodules=dirty",
];

impl Repository {
    /// What the files are compared with.
    pub(super) fn base(&self, status: &Status) -> &'static str {
        if status.commit.is_some() {
            "HEAD"
        } else {
            self.empty_tree
        }
    }
}

/// Reads `git status --porcelain=v2 --branch -z`. `None` if it is something else.
pub fn parse_status(output: &[u8]) -> Option<Status> {
    let output = text(output);
    let mut status = Status::default();
    let mut entries = output.split_terminator('\0');
    while let Some(entry) = entries.next() {
        let (kind, rest) = entry.split_once(' ')?;
        match kind {
            "#" => status.read_header(rest),
            "1" => status.files.push(tracked(rest, 7)?),
            "2" => {
                let mut file = tracked(rest, 8)?;
                file.old_path = Some(entries.next()?.to_owned());
                status.files.push(file);
            }
            "u" => status.files.push(File {
                conflict: true,
                ..tracked(rest, 9)?
            }),
            "?" => status.files.push(File {
                untracked: true,
                ..file(rest)
            }),
            // Newer versions of Git may add headers and entries.
            _ => {}
        }
    }
    Some(status)
}

impl Status {
    fn read_header(&mut self, header: &str) {
        let Some((name, value)) = header.split_once(' ') else {
            return;
        };
        match name {
            "branch.oid" if value != "(initial)" => self.commit = Some(value.to_owned()),
            "branch.head" if value != "(detached)" => self.branch = Some(value.to_owned()),
            "branch.upstream" => {
                self.upstream = Some(Upstream {
                    name: value.to_owned(),
                    ahead_behind: None,
                });
            }
            "branch.ab" => {
                let numbers = value.split_once(' ').and_then(|(ahead, behind)| {
                    Some((
                        ahead.strip_prefix('+')?.parse().ok()?,
                        behind.strip_prefix('-')?.parse().ok()?,
                    ))
                });
                if let Some(upstream) = &mut self.upstream {
                    upstream.ahead_behind = numbers;
                }
            }
            _ => {}
        }
    }
}

fn file(path: &str) -> File {
    File {
        path: path.to_owned(),
        old_path: None,
        staged: None,
        unstaged: None,
        untracked: false,
        conflict: false,
        lines: Lines::Unknown,
    }
}

/// `XY`, then other values, then the path, which may have spaces.
fn tracked(entry: &str, values_before_path: usize) -> Option<File> {
    let mut letters = entry.split(' ').next()?.chars();
    let (staged, unstaged) = (letters.next()?, letters.next()?);
    let path = entry
        .splitn(values_before_path + 1, ' ')
        .nth(values_before_path)?;
    Some(File {
        staged: change(staged),
        unstaged: change(unstaged),
        ..file(path)
    })
}

fn change(letter: char) -> Option<Change> {
    Some(match letter {
        'A' => Change::Added,
        'M' => Change::Modified,
        'D' => Change::Deleted,
        'R' => Change::Renamed,
        'C' => Change::Copied,
        'T' => Change::TypeChanged,
        _ => return None,
    })
}

/// Reads `git diff --numstat -z`. `None` if it is something else.
pub fn parse_counts(output: &[u8]) -> Option<HashMap<String, Lines>> {
    let output = text(output);
    let mut counts = HashMap::new();
    let mut entries = output.split_terminator('\0');
    while let Some(entry) = entries.next() {
        let mut columns = entry.splitn(3, '\t');
        let (added, removed, path) = (columns.next()?, columns.next()?, columns.next()?);
        let lines = match (added, removed) {
            ("-", "-") => Lines::Binary,
            _ => Lines::Text {
                added: added.parse().ok()?,
                removed: removed.parse().ok()?,
            },
        };
        // A renamed file has its old and its new path in two entries of their own.
        let path = if path.is_empty() {
            entries.nth(1)?
        } else {
            path
        };
        let known: &mut Lines = counts.entry(path.to_owned()).or_default();
        // A file with a conflict comes twice, once without numbers.
        if !matches!(
            lines,
            Lines::Text {
                added: 0,
                removed: 0
            }
        ) || *known == Lines::Unknown
        {
            *known = lines;
        }
    }
    Some(counts)
}

fn count_lines(path: &Path) -> Option<Lines> {
    let about = fs::symlink_metadata(path).ok()?;
    if !about.is_file() || about.len() > LARGEST_COUNTED {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(LARGEST_COUNTED)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes[..bytes.len().min(BINARY_PART)].contains(&0) {
        return Some(Lines::Binary);
    }
    let ends = bytes.iter().filter(|byte| **byte == b'\n').count();
    let has_open_end = bytes.last().is_some_and(|byte| *byte != b'\n');
    Some(Lines::Text {
        added: u32::try_from(ends).ok()? + u32::from(has_open_end),
        removed: 0,
    })
}
