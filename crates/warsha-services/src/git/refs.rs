//! Branches and worktrees.

use super::{GitError, Repository, text, unreadable};
use crate::process::Cancel;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// Checked out in this worktree.
    pub current: bool,
    /// The worktree that has it checked out. Git refuses to do so in a second one.
    pub worktree: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: String,
    /// `None` when no branch is checked out.
    pub branch: Option<String>,
    pub commit: Option<String>,
    /// The Git folder itself, without files.
    pub bare: bool,
    pub locked: bool,
    /// Its folder is gone.
    pub missing: bool,
}

impl Repository {
    pub fn branches(&self, cancel: &Cancel) -> Result<Vec<Branch>, GitError> {
        let format = "--format=%(refname:lstrip=2)%00%(HEAD)%00%(worktreepath)%00";
        let output = self.read(&["for-each-ref", format, "refs/heads"], cancel)?;
        parse_branches(&output).ok_or_else(|| unreadable("for-each-ref"))
    }

    /// The first one is the main worktree.
    pub fn worktrees(&self, cancel: &Cancel) -> Result<Vec<Worktree>, GitError> {
        let output = self.read(&["worktree", "list", "--porcelain", "-z"], cancel)?;
        parse_worktrees(&output).ok_or_else(|| unreadable("worktree"))
    }
}

/// Reads lines of name, `*` for the current one, and worktree, with a zero byte after each.
pub fn parse_branches(output: &[u8]) -> Option<Vec<Branch>> {
    let branch = |line: &str| {
        let mut values = line.splitn(3, '\0');
        Some(Branch {
            name: values.next()?.to_owned(),
            current: values.next()? == "*",
            worktree: Some(values.next()?.to_owned()).filter(|path| !path.is_empty()),
        })
    };
    let output = text(output);
    if output.is_empty() {
        return Some(Vec::new());
    }
    // The folder of a worktree can have a line break in its name.
    output
        .strip_suffix("\0\n")?
        .split("\0\n")
        .map(branch)
        .collect()
}

/// Reads `git worktree list --porcelain -z`. `None` if it is something else.
pub fn parse_worktrees(output: &[u8]) -> Option<Vec<Worktree>> {
    let mut worktrees: Vec<Worktree> = Vec::new();
    for value in text(output)
        .split_terminator('\0')
        .filter(|value| !value.is_empty())
    {
        let (name, value) = value.split_once(' ').unwrap_or((value, ""));
        if name == "worktree" {
            worktrees.push(Worktree {
                path: value.to_owned(),
                ..Worktree::default()
            });
            continue;
        }
        let worktree = worktrees.last_mut()?;
        match name {
            "HEAD" => worktree.commit = Some(value.to_owned()),
            "branch" => {
                let short = value.strip_prefix("refs/heads/").unwrap_or(value);
                worktree.branch = Some(short.to_owned());
            }
            "bare" => worktree.bare = true,
            "locked" => worktree.locked = true,
            "prunable" => worktree.missing = true,
            _ => {}
        }
    }
    Some(worktrees)
}
