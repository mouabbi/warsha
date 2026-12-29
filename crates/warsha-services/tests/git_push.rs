use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use tempfile::TempDir;
use warsha_services::git::{GitError, Repository};
use warsha_services::process::Cancel;

/// A repository, and the one that it pushes to, both on this disk.
struct Repo {
    folder: TempDir,
}

fn git(folder: &Path, arguments: &[&str]) -> String {
    let mut git = Command::new("git");
    git.arg("-C").arg(folder).args(arguments);
    let output = git.stdin(Stdio::null()).output().expect("git runs");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8(output.stdout).expect("text")
}

impl Repo {
    fn new() -> Self {
        let repo = Self {
            folder: tempfile::tempdir().expect("a folder"),
        };
        let folder = repo.folder.path();
        git(folder, &["init", "-q", "-b", "main", "here"]);
        git(folder, &["init", "-q", "-b", "main", "--bare", "there"]);
        for (name, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgSign", "false"),
            ("push.default", "simple"),
        ] {
            repo.git(&["config", name, value]);
        }
        repo.commit("first");
        repo
    }

    fn connected() -> Self {
        let repo = Self::new();
        repo.git(&["remote", "add", "origin", "../there"]);
        repo
    }

    fn git(&self, arguments: &[&str]) -> String {
        git(&self.folder.path().join("here"), arguments)
    }

    fn commit(&self, message: &str) {
        self.git(&["commit", "-q", "--allow-empty", "-m", message]);
    }

    fn push(&self) -> Result<String, GitError> {
        let cancel = Cancel::default();
        let found = Repository::find(&self.folder.path().join("here"), &cancel);
        let repository = found.expect("git works").expect("a repository");
        let status = repository.status(&cancel).expect("a status");
        repository.push(&status)
    }

    fn hook(&self, script: &str) {
        let hook = self.folder.path().join("here/.git/hooks/pre-push");
        fs::create_dir_all(hook.parent().expect("a parent")).expect("a folder");
        fs::write(&hook, format!("#!/bin/sh\n{script}\n")).expect("a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("rights");
        }
    }

    /// The last commit of each branch over there.
    fn there(&self) -> String {
        let arguments = ["for-each-ref", "--format=%(refname:short) %(subject)"];
        git(&self.folder.path().join("there"), &arguments)
    }

    fn upstream(&self) -> String {
        let name = ["rev-parse", "--abbrev-ref", "@{upstream}"];
        self.git(&name).trim().to_owned()
    }
}

#[test]
fn the_first_push_makes_the_branch_and_the_next_ones_follow() {
    let repo = Repo::connected();
    assert_eq!(repo.push().expect("a push"), "origin/main");
    assert_eq!(repo.upstream(), "origin/main");
    repo.commit("second");
    assert_eq!(repo.push().expect("a push"), "origin/main");
    assert_eq!(repo.there(), "main second\n");
}

#[test]
fn a_branch_made_from_another_goes_to_its_own_name() {
    for setting in ["simple", "current", "matching", "nothing"] {
        let repo = Repo::connected();
        repo.push().expect("a push");
        repo.git(&["config", "push.default", setting]);
        repo.git(&["switch", "-q", "--track", "-c", "agent/work", "origin/main"]);
        assert_eq!(repo.upstream(), "origin/main");
        repo.commit("work");
        assert_eq!(repo.push().expect("a push"), "origin/agent/work");
        assert_eq!(repo.there(), "agent/work work\nmain first\n", "{setting}");
        assert_eq!(repo.upstream(), "origin/agent/work", "{setting}");
    }
}

#[test]
fn a_place_that_the_user_chose_is_used() {
    let repo = Repo::connected();
    repo.push().expect("a push");
    repo.git(&["config", "push.default", "upstream"]);
    repo.git(&["switch", "-q", "--track", "-c", "mine", "origin/main"]);
    repo.commit("work");
    assert_eq!(repo.push().expect("a push"), "origin/main");
    assert_eq!(repo.there(), "main work\n");
    // A fork, while the changes come from another place.
    let repo = Repo::connected();
    repo.push().expect("a push");
    git(repo.folder.path(), &["init", "-q", "--bare", "fork"]);
    repo.git(&["remote", "add", "fork", "../fork"]);
    repo.git(&["config", "remote.pushDefault", "fork"]);
    repo.commit("work");
    assert_eq!(repo.push().expect("a push"), "fork/main");
    assert_eq!(repo.there(), "main first\n");
}

#[test]
fn newer_commits_over_there_are_never_replaced() {
    let repo = Repo::connected();
    repo.push().expect("a push");
    repo.commit("theirs");
    repo.push().expect("a push");
    repo.git(&["reset", "-q", "--hard", "HEAD~"]);
    repo.commit("ours");
    // Also not when the settings ask for force.
    repo.git(&["config", "remote.origin.push", "+refs/heads/*:refs/heads/*"]);
    let refused = repo.push();
    assert!(
        matches!(refused, Err(GitError::Failed { .. })),
        "{refused:?}"
    );
    assert_eq!(repo.there(), "main theirs\n");
}

#[test]
fn without_a_place_there_is_a_reason() {
    let repo = Repo::new();
    let nowhere = repo.push();
    assert!(matches!(nowhere, Err(GitError::NoRemote)), "{nowhere:?}");
    // One remote with another name is clear, two are not.
    repo.git(&["remote", "add", "one", "../there"]);
    assert_eq!(repo.push().expect("a push"), "one/main");
    repo.git(&["remote", "add", "two", "../there"]);
    repo.git(&["switch", "-q", "-c", "new"]);
    let unclear = repo.push();
    assert!(matches!(unclear, Err(GitError::NoRemote)), "{unclear:?}");
    repo.git(&["switch", "-q", "--detach"]);
    let detached = repo.push();
    assert!(matches!(detached, Err(GitError::NoBranch)), "{detached:?}");
}

#[test]
fn a_local_upstream_says_nothing_about_over_there() {
    for setting in ["upstream", "simple"] {
        let repo = Repo::connected();
        repo.push().expect("a push");
        repo.git(&["config", "push.default", setting]);
        repo.git(&["switch", "-q", "--track", "-c", "work", "main"]);
        repo.commit("work");
        assert_eq!(repo.push().expect("a push"), "origin/work", "{setting}");
        assert_eq!(repo.there(), "main first\nwork work\n", "{setting}");
    }
}

#[test]
fn rules_for_pushes_are_not_passed_by() {
    for rule in [
        "HEAD:refs/for/main",
        "main:refs/for/main",
        "^refs/heads/main",
    ] {
        let repo = Repo::connected();
        repo.git(&["config", "--add", "remote.origin.push", rule]);
        let refused = repo.push();
        assert!(
            matches!(refused, Err(GitError::OwnPushRules)),
            "{refused:?}"
        );
        assert_eq!(repo.there(), "", "{rule}");
    }
    let repo = Repo::connected();
    let rule = "refs/heads/*:refs/heads/me/*";
    repo.git(&["config", "remote.origin.push", rule]);
    assert_eq!(repo.push().expect("a push"), "origin/me/main");
    assert_eq!(repo.there(), "me/main first\n");
}

#[test]
fn a_refused_push_is_no_success_when_a_program_stays() {
    let repo = Repo::connected();
    repo.push().expect("a push");
    repo.commit("theirs");
    repo.push().expect("a push");
    repo.git(&["reset", "-q", "--hard", "HEAD~"]);
    repo.commit("ours");
    repo.hook("sleep 3 &");
    let refused = repo.push();
    assert!(
        matches!(refused, Err(GitError::Failed { .. })),
        "{refused:?}"
    );
    assert_eq!(repo.there(), "main theirs\n");
}

#[test]
fn a_hook_can_refuse() {
    let repo = Repo::connected();
    repo.hook("echo 'Not today.' >&2\nexit 1");
    let refused = repo.push().expect_err("a refusal").to_string();
    assert!(refused.starts_with("Not today."), "{refused}");
    assert_eq!(repo.there(), "");
}
