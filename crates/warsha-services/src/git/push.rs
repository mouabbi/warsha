//! Sends the commits of a branch to another repository, never with force.

use super::{GitError, LONG, Repository, Status, execute, plain_git, text, unreadable};
use crate::process::Cancel;

impl Repository {
    /// Pushes the branch of `status` and returns where it went, such as `origin/main`. Runs the
    /// hooks and the sign-in program of the user, like `git push`.
    ///
    /// It goes to the place that the user's settings name for it, or else to the branch with the
    /// same name. A branch that was made from `origin/main` often has that as its upstream, and
    /// must not end up in it.
    pub fn push(&self, status: &Status) -> Result<String, GitError> {
        let branch = status.branch.as_deref().ok_or(GitError::NoBranch)?;
        let cancel = Cancel::default();
        let own = format!("refs/heads/{branch}");
        let format = "--format=%(push:remotename)%00%(push:remoteref)%00%(upstream:remoteref)";
        let answer = self.read(&["for-each-ref", format, &own], &cancel)?;
        let answer = text(&answer.output);
        // There is none before the first commit.
        let line = answer.lines().next().ok_or(GitError::NoBranch)?;
        let parts: Vec<_> = line.split('\0').collect();
        let [remote, place, upstream] = parts[..] else {
            return Err(unreadable("for-each-ref"));
        };

        let remotes = text(&self.read(&["remote"], &cancel)?.output);
        let remotes: Vec<_> = remotes.lines().collect();
        // A local branch as the upstream has `.` here.
        let is_local = remote == ".";
        // Git says `origin` when nothing is set.
        let is_default = is_local
            || (["", "origin"].contains(&remote)
                && self.setting(&format!("branch.{branch}.remote"))?.is_none());
        let remote = match remotes[..] {
            _ if remotes.contains(&remote) => remote,
            _ if is_default && remotes.contains(&"origin") => "origin",
            [only] if is_default => only,
            _ => return Err(GitError::NoRemote),
        };
        let has_push_remote = self.setting("remote.pushDefault")?.is_some()
            || (self.setting(&format!("branch.{branch}.pushRemote"))?).is_some();
        // Git names no place here for a branch that has another name than its upstream, whatever
        // the user's settings say about it.
        let is_to_upstream = place.is_empty()
            && !is_local
            && !upstream.is_empty()
            && !has_push_remote
            && matches!(
                self.setting("push.default")?.as_deref(),
                Some("upstream" | "tracking")
            );
        let has_rules = || self.setting(&format!("remote.{remote}.push"));
        if place.is_empty() && has_rules()?.is_some() {
            return Err(GitError::OwnPushRules);
        }
        let place = match place {
            // The branch over here that this one follows says nothing about over there.
            _ if is_local => &own,
            _ if is_to_upstream => upstream,
            "" => &own,
            place => place,
        };
        let is_default_place = place == own && !has_push_remote;
        let name = place.strip_prefix("refs/heads/").unwrap_or(place);
        let there = format!("{remote}/{name}");
        // Without settings for it, the next push and pull should find the same place.
        let is_new = match &status.upstream {
            None => true,
            Some(upstream) => is_default_place && upstream.name != there,
        };

        let refs = format!("{own}:{place}");
        let mut arguments = vec!["push", "--quiet"];
        if is_new {
            arguments.push("--set-upstream");
        }
        if self.setting("push.recurseSubmodules")?.as_deref() == Some("only") {
            // The branch itself would stay here.
            arguments.push("--recurse-submodules=on-demand");
        }
        arguments.extend(["--", remote, &refs]);
        let mut push = plain_git(&self.root);
        match execute(push.args(&arguments), &[0], &arguments, LONG, &cancel) {
            // Git did its part, and something that it started still runs.
            Ok(_) | Err(GitError::Incomplete { .. }) => {}
            Err(error) => return Err(error),
        }
        Ok(there)
    }

    fn setting(&self, name: &str) -> Result<Option<String>, GitError> {
        let arguments = ["config", "--get", name];
        let answer = self.read_allowing(&[0, 1], &[], &arguments, &Cancel::default())?;
        let value = text(&answer.output).trim().to_owned();
        Ok(Some(value).filter(|value| !value.is_empty()))
    }
}
