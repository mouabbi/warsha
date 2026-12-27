//! Branches and worktrees.

use std::path::Path;

use super::{GitError, Repository, text, unreadable};
use crate::process::Cancel;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    /// Checked out in this worktree.
    pub current: bool,
    /// Checked out in any worktree. Git refuses to do so in a second one.
    pub checked_out: bool,
    /// The folder of that worktree, if Git knows it.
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
    /// Its folder is gone, or Git does not know it. Do not use `path`.
    pub missing: bool,
}

/// What Git listed, and what it said about things that it left out, for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed<T> {
    pub items: Vec<T>,
    pub warning: Option<String>,
}

impl Repository {
    pub fn branches(&self, cancel: &Cancel) -> Result<Listed<Branch>, GitError> {
        let format = "--format=%(refname:lstrip=2)%00%(HEAD)%00%(worktreepath)%00";
        let answer = self.read(&["for-each-ref", format, "refs/heads"], cancel)?;
        let mut items = parse_branches(&answer.output).ok_or_else(|| unreadable("for-each-ref"))?;
        let elsewhere = |branch: &Branch| !branch.current && branch.checked_out;
        let main = if items.iter().any(elsewhere) {
            self.worktrees(cancel)?.items.into_iter().next()
        } else {
            None
        };
        for branch in &mut items {
            if branch.current {
                branch.worktree = Some(self.root_text());
            } else if let Some(main) = &main
                && branch.worktree.as_ref() == Some(&main.path)
            {
                // Git also names a bare repository here, which has no files and holds no branch.
                branch.checked_out = !main.bare;
                if main.bare || main.missing {
                    branch.worktree = None;
                }
            }
        }
        Ok(Listed {
            items,
            warning: answer.warning,
        })
    }

    /// The first one is the main worktree.
    pub fn worktrees(&self, cancel: &Cancel) -> Result<Listed<Worktree>, GitError> {
        let answer = self.read(&["worktree", "list", "--porcelain", "-z"], cancel)?;
        let mut items = parse_worktrees(&answer.output).ok_or_else(|| unreadable("worktree"))?;
        // Git takes the folder of the main worktree from the place of its Git folder. That is
        // wrong for a submodule, or when the Git folder is somewhere else.
        if let Some(main) = items.first_mut().filter(|main| !main.bare) {
            if self.git_folder == self.shared_folder {
                main.path = self.root_text();
            } else if Path::new(&main.path) == self.shared_folder {
                main.missing = true;
            }
        }
        Ok(Listed {
            items,
            warning: answer.warning,
        })
    }

    fn root_text(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }
}

/// Reads lines of name, `*` for the current one, and worktree, with a zero byte after each.
pub fn parse_branches(output: &[u8]) -> Option<Vec<Branch>> {
    let branch = |line: &str| {
        let mut values = line.splitn(3, '\0');
        let (name, current, worktree) = (values.next()?, values.next()?, values.next()?);
        Some(Branch {
            name: name.to_owned(),
            current: current == "*",
            checked_out: !worktree.is_empty(),
            worktree: Some(worktree.to_owned()).filter(|path| !path.is_empty()),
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
