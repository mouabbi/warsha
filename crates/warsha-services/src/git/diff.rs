//! The changed lines of one file.

use super::status::{SAFE_DIFF, Status};
use super::{File, GitError, Repository, text};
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
        // Another repository inside this one, or a link to a folder.
        if file.untracked && self.root.join(&file.path).is_dir() {
            return Ok(vec![DiffLine {
                kind: LineKind::Note,
                old: None,
                new: None,
                text: "This is a folder.".to_owned(),
            }]);
        }
        let settings = self.without_filters(cancel)?;
        let mut arguments = vec!["diff"];
        arguments.extend(SAFE_DIFF);
        // A file with the name `-` would be the input.
        let new = format!("./{}", file.path);
        let codes: &[i32] = if file.untracked {
            arguments.extend(["--no-index", "--", "/dev/null", &new]);
            // 1 means that there are differences.
            &[0, 1]
        } else {
            arguments.extend([self.base(status), "--"]);
            arguments.extend(file.old_path.as_deref());
            arguments.push(&file.path);
            &[0]
        };
        let output = self.read_allowing(codes, &settings, &arguments, cancel)?;
        Ok(parse_diff(&output))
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
