//! The changed lines of one file.

use std::fs;

use super::status::{Lines, SAFE_DIFF, Status, parse_counts};
use super::{File, GitError, Repository, text, unreadable};
use crate::process::Cancel;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// The start of a changed part: `@@ -1,2 +1,3 @@`.
    Hunk,
    /// A remark of Git, such as "No newline at end of file".
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: LineKind,
    /// The line number before and after the change.
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

impl Repository {
    /// The differences between the last commit and the file on disk.
    pub fn diff(
        &self,
        status: &Status,
        file: &File,
        cancel: &Cancel,
    ) -> Result<Vec<DiffLine>, GitError> {
        if has_damaged_name(file) {
            return Err(GitError::UnreadableName);
        }
        // Another repository inside this one, or a link to a folder.
        if file.untracked && self.root.join(&file.path).is_dir() {
            return Ok(vec![note("This is a folder.")]);
        }
        // A renamed repository inside this one.
        if file.mode.as_deref() == Some("160000") && file.lines == NOTHING {
            return Ok(Vec::new());
        }
        let settings = self.without_filters(cancel)?;
        let read = |codes: &[i32], end: &[&str]| {
            let mut arguments = vec!["diff"];
            arguments.extend(SAFE_DIFF);
            arguments.extend(end);
            self.read_allowing(codes, &settings, &arguments, cancel)
        };
        let base = self.base(status);
        if file.untracked {
            // A file with the name `-` would be the input.
            let new = format!("./{}", file.path);
            // 1 means that there are differences.
            let answer = read(&[0, 1], &["--no-index", "--", "/dev/null", &new])?;
            return Ok(parse_diff(&answer.output));
        }
        let mut notes = Vec::new();
        let old = match self.renamed(base, file, cancel)? {
            Renamed::No => base.to_owned(),
            Renamed::Gone => return Ok(vec![note(GONE)]),
            Renamed::From { mode, object } => {
                if let Some(new) = file.mode.as_ref().filter(|new| **new != mode) {
                    notes.push(mode_note(new));
                }
                object
            }
        };
        let answer = read(&[0], &[&old, "--", &file.path])?;
        let is_gone = || fs::symlink_metadata(self.root.join(&file.path)).is_err();
        if answer.output.is_empty() && is_gone() {
            return Ok(vec![note(GONE)]);
        }
        notes.extend(parse_diff(&answer.output));
        Ok(notes)
    }

    /// Counts what [`Self::diff`] shows of a renamed file.
    pub(super) fn count_renamed(
        &self,
        base: &str,
        file: &File,
        settings: &[(String, String)],
        cancel: &Cancel,
    ) -> Result<Lines, GitError> {
        if has_damaged_name(file) {
            return Ok(Lines::Unknown);
        }
        let old = match self.renamed(base, file, cancel)? {
            Renamed::No => base.to_owned(),
            Renamed::Gone => return Ok(Lines::Unknown),
            Renamed::From { object, .. } => object,
        };
        let mut arguments = vec!["diff", "--numstat", "-z"];
        arguments.extend(SAFE_DIFF);
        arguments.extend([&old, "--", &file.path]);
        let output = self
            .read_allowing(&[0], settings, &arguments, cancel)?
            .output;
        let mut counts = parse_counts(&output).ok_or_else(|| unreadable("diff"))?;
        Ok(counts.remove(&file.path).unwrap_or(NOTHING))
    }

    /// Finds the content that a renamed file had in the last commit. By its number, because a
    /// name can also mean something else to Git.
    fn renamed(&self, base: &str, file: &File, cancel: &Cancel) -> Result<Renamed, GitError> {
        let Some(old) = &file.old_path else {
            return Ok(Renamed::No);
        };
        let entry = self.read(&["ls-tree", "-z", base, "--", old], cancel)?;
        let entry = text(&entry.output);
        // The mode, `blob`, the number, and the name after a tab.
        let mut values = entry.split([' ', '\t']);
        let (Some(mode), Some("blob"), Some(object)) =
            (values.next(), values.next(), values.next())
        else {
            return Ok(Renamed::No);
        };
        let about = fs::symlink_metadata(self.root.join(&file.path));
        if !about.is_ok_and(|about| !about.is_dir()) {
            return Ok(Renamed::Gone);
        }
        Ok(Renamed::From {
            mode: mode.to_owned(),
            object: object.to_owned(),
        })
    }
}

enum Renamed {
    /// Compare the file with the last commit under its own name. Also when the old one was not in
    /// it, or was another repository.
    No,
    /// Nothing is left to compare.
    Gone,
    From {
        mode: String,
        object: String,
    },
}

fn mode_note(mode: &str) -> DiffLine {
    note(&format!("The file mode is now {mode}."))
}

/// Names are read with this sign for what is not text.
fn has_damaged_name(file: &File) -> bool {
    [Some(&file.path), file.old_path.as_ref()]
        .into_iter()
        .flatten()
        .any(|name| name.contains(char::REPLACEMENT_CHARACTER))
}

const NOTHING: Lines = Lines::Text {
    added: 0,
    removed: 0,
};
const GONE: &str = "This file is not on the disk any more.";

fn note(text: &str) -> DiffLine {
    DiffLine {
        kind: LineKind::Note,
        old: None,
        new: None,
        text: text.to_owned(),
    }
}

/// Reads the output of `git diff` for one file, without its header. When a file became a folder,
/// the files in it follow, each after a note with its header.
pub fn parse_diff(output: &[u8]) -> Vec<DiffLine> {
    let output = text(output);
    let mut lines = Vec::new();
    let (mut old, mut new) = (0, 0);
    let mut in_hunk = false;
    for line in output.split_terminator('\n') {
        let mut push = |kind, old, new, text: &str| {
            lines.push(DiffLine {
                kind,
                old,
                new,
                text: text.to_owned(),
            });
        };
        if line.starts_with("@@") {
            in_hunk = true;
            (old, new) = (start(line, '-'), start(line, '+'));
            push(LineKind::Hunk, None, None, line);
        } else if !in_hunk {
            if line.starts_with("Binary files") {
                push(LineKind::Note, None, None, line);
            } else if let Some(mode) = line.strip_prefix("new mode ") {
                lines.push(mode_note(mode));
            }
        } else if let Some(text) = line.strip_prefix('+') {
            push(LineKind::Added, None, Some(new), text);
            new = new.saturating_add(1);
        } else if let Some(text) = line.strip_prefix('-') {
            push(LineKind::Removed, Some(old), None, text);
            old = old.saturating_add(1);
        } else if line.starts_with('\\') {
            push(
                LineKind::Note,
                None,
                None,
                line.trim_start_matches(['\\', ' ']),
            );
        } else if let Some(names) = line.strip_prefix("diff --git ") {
            in_hunk = false;
            push(LineKind::Note, None, None, names);
        } else {
            // With `diff.suppressBlankEmpty`, an empty line has no space before it.
            push(
                LineKind::Context,
                Some(old),
                Some(new),
                line.strip_prefix(' ').unwrap_or(line),
            );
            (old, new) = (old.saturating_add(1), new.saturating_add(1));
        }
    }
    lines
}

/// The first line number after the sign in `@@ -1,2 +1,3 @@`.
fn start(hunk: &str, sign: char) -> u32 {
    let numbers = hunk
        .split(' ')
        .skip(1)
        .take(2)
        .find_map(|part| part.strip_prefix(sign));
    numbers
        .and_then(|numbers| numbers.split(',').next()?.parse().ok())
        .unwrap_or(0)
}

/// The rows for two columns, as places in `lines`. Removed lines stand beside the added lines that
/// follow them, and all others are on both sides.
pub fn side_by_side(lines: &[DiffLine]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut rows: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    // The row for the next added line, and whether the last lines were added ones.
    let (mut free, mut after_added) = (0, false);
    for (at, line) in lines.iter().enumerate() {
        match line.kind {
            LineKind::Removed => {
                if after_added {
                    free = rows.len();
                }
                rows.push((Some(at), None));
            }
            LineKind::Added => {
                match rows.get_mut(free) {
                    Some(row) => row.1 = Some(at),
                    None => rows.push((None, Some(at))),
                }
                free += 1;
            }
            _ => {
                rows.push((Some(at), Some(at)));
                free = rows.len();
            }
        }
        after_added = line.kind == LineKind::Added;
    }
    rows
}
