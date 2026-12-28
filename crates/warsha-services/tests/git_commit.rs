use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use tempfile::TempDir;
use warsha_services::git::{File, GitError, Repository};
use warsha_services::process::Cancel;

struct Repo {
    folder: TempDir,
}

impl Repo {
    fn new() -> Self {
        let repo = Self {
            folder: tempfile::tempdir().expect("a folder"),
        };
        repo.git(&["init", "-q", "-b", "main"]);
        for (name, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
        ] {
            repo.git(&["config", name, value]);
        }
        repo
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    /// The output of a command that must succeed.
    fn git(&self, arguments: &[&str]) -> String {
        let mut git = Command::new("git");
        git.arg("-C").arg(self.path()).args(arguments);
        let output = git.stdin(Stdio::null()).output().expect("git runs");
        assert!(output.status.success(), "git {arguments:?}: {output:?}");
        String::from_utf8(output.stdout).expect("text")
    }

    fn write(&self, path: &str, content: &str) {
        let path = self.path().join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    fn with(files: &[&str]) -> Self {
        let repo = Self::new();
        for file in files {
            repo.write(file, "old\n");
        }
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-q", "-m", "first"]);
        repo
    }

    fn open(&self) -> Repository {
        Repository::find(self.path(), &Cancel::default())
            .expect("git works")
            .expect("a repository")
    }

    fn files(&self) -> Vec<File> {
        let status = self.open().status(&Cancel::default());
        status.expect("a status").files
    }

    fn commit(&self, paths: &[&str], message: &str) -> Result<(), GitError> {
        let files = self.files();
        let chosen: Vec<_> = files
            .iter()
            .filter(|file| paths.contains(&file.path.as_str()))
            .collect();
        assert_eq!(chosen.len(), paths.len(), "{files:?}");
        let committed = self.open().commit(&chosen, message);
        let left = fs::read_dir(self.open().git_folder).expect("the Git folder");
        let left = left.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
        assert_eq!(left.filter(|name| name.starts_with("warsha")).count(), 0);
        committed
    }

    /// What the last commit changed.
    fn committed(&self) -> String {
        self.git(&["show", "--format=", "--name-status", "--no-renames", "HEAD"])
    }

    fn state(&self) -> String {
        self.git(&["status", "--porcelain"])
    }

    fn hook(&self, name: &str, script: &str) {
        let path = format!(".git/hooks/{name}");
        self.write(&path, &format!("#!/bin/sh\n{script}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let rights = fs::Permissions::from_mode(0o755);
            fs::set_permissions(self.path().join(path), rights).expect("rights");
        }
    }
}

#[test]
fn only_the_chosen_files_are_committed() {
    let repo = Repo::with(&["changed", "gone", "staged", "left"]);
    repo.write("changed", "new\n");
    repo.write("staged", "new\n");
    repo.write("left", "new\n");
    repo.write("dir/new", "new\n");
    repo.write("new too", "new\n");
    fs::remove_file(repo.path().join("gone")).expect("no file");
    repo.git(&["add", "staged"]);
    repo.commit(&["changed", "gone", "dir/new"], "Some files")
        .expect("a commit");
    assert_eq!(repo.committed(), "M\tchanged\nA\tdir/new\nD\tgone\n");
    assert_eq!(repo.state(), " M left\nM  staged\n?? \"new too\"\n");
}

#[test]
fn the_file_on_the_disk_counts() {
    let repo = Repo::with(&["a"]);
    repo.write("a", "staged\n");
    repo.git(&["add", "a"]);
    repo.write("a", "disk\n");
    repo.commit(&["a"], "x").expect("a commit");
    assert_eq!(repo.git(&["show", "HEAD:a"]), "disk\n");
    assert_eq!(repo.state(), "");
}

#[test]
fn a_renamed_file_leaves_its_old_name() {
    let repo = Repo::with(&["old name", "other"]);
    repo.git(&["mv", "old name", "new name"]);
    repo.commit(&["new name"], "x").expect("a commit");
    assert_eq!(repo.committed(), "A\tnew name\nD\told name\n");
    assert_eq!(repo.state(), "");
}

#[test]
fn a_repository_can_get_its_first_commit() {
    let repo = Repo::new();
    repo.write("a", "a\n");
    repo.write("b", "b\n");
    repo.commit(&["a"], "First").expect("a commit");
    assert_eq!(repo.git(&["ls-files"]), "a\n");
    assert_eq!(repo.state(), "?? b\n");
}

#[test]
fn names_are_no_patterns_and_no_options() {
    // Windows allows `[` in a name, but not `*`.
    let repo = Repo::with(&["a", "b"]);
    repo.write("a", "new\n");
    repo.write("[ab]", "new\n");
    repo.write("-x", "new\n");
    repo.commit(&["[ab]", "-x"], "x").expect("a commit");
    assert_eq!(repo.committed(), "A\t-x\nA\t[ab]\n");
    assert_eq!(repo.state(), " M a\n");
}

#[test]
fn the_message_stays_as_it_is() {
    let repo = Repo::with(&["a"]);
    for message in [
        "-x \"é\" 'b' $HOME %PATH%",
        "One\n\n#2 is not a remark\nend",
    ] {
        repo.write("a", message);
        repo.commit(&["a"], message).expect("a commit");
        assert_eq!(repo.git(&["log", "-1", "--format=%B"]).trim_end(), message);
    }
}

#[test]
fn many_files_fit() {
    let repo = Repo::new();
    let name = |n| format!("a/folder/with/a/long/name/for/a/test/{n}");
    for n in 0..1500 {
        repo.write(&name(n), "x");
    }
    let names: Vec<_> = (0..1500).map(name).collect();
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    repo.commit(&names, "x").expect("a commit");
    assert_eq!(repo.state(), "");
}

#[test]
fn a_hook_can_refuse_and_then_all_is_as_before() {
    let repo = Repo::with(&["a", "b"]);
    repo.write("a", "new\n");
    repo.write("b", "new\n");
    repo.write("c", "new\n");
    repo.git(&["add", "b"]);
    let before = repo.state();
    repo.hook("pre-commit", "echo 'The tests fail.'\nexit 1");
    let error = repo.commit(&["a", "c"], "x").expect_err("a refusal");
    assert_eq!(error.to_string(), "The tests fail.");
    assert_eq!(repo.state(), before);
    repo.hook("pre-commit", "echo ran >.git/ran");
    repo.commit(&["a", "c"], "x").expect("a commit");
    assert!(repo.path().join(".git/ran").exists());
    assert_eq!(repo.committed(), "M\ta\nA\tc\n");
}

#[test]
fn what_cannot_be_committed_is_refused() {
    let repo = Repo::with(&["a"]);
    repo.write("a", "new\n");
    repo.git(&["add", "a"]);
    let nothing = repo.commit(&[], "x");
    assert!(matches!(nothing, Err(GitError::NoFiles)), "{nothing:?}");
    repo.git(&["init", "-q", "nest"]);
    let nest = repo.commit(&["a", "nest/"], "x");
    assert!(matches!(nest, Err(GitError::OtherRepository)), "{nest:?}");
    assert_eq!(repo.git(&["rev-list", "--count", "HEAD"]), "1\n");
    assert_eq!(repo.state(), "M  a\n?? nest/\n");
}

#[test]
fn a_merge_is_not_finished_by_accident() {
    let repo = Repo::with(&["a", "b"]);
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("a", "other\n");
    repo.git(&["commit", "-qam", "other"]);
    repo.git(&["switch", "-q", "main"]);
    repo.write("a", "main\n");
    repo.git(&["commit", "-qam", "main"]);
    let mut merge = Command::new("git");
    merge
        .arg("-C")
        .arg(repo.path())
        .args(["merge", "-q", "other"]);
    let merge = merge.output().expect("git runs");
    assert!(!merge.status.success());
    let conflict = repo.commit(&["a"], "x");
    assert!(matches!(conflict, Err(GitError::Conflict)), "{conflict:?}");
    repo.write("a", "both\n");
    repo.git(&["add", "a"]);
    let partial = repo.commit(&["a"], "x");
    assert!(matches!(partial, Err(GitError::Unfinished)), "{partial:?}");
    assert!(repo.path().join(".git/MERGE_HEAD").exists());
}

#[test]
fn a_file_that_leaves_the_repository_takes_nothing_with_it() {
    let repo = Repo::with(&["secret", "a"]);
    repo.write("secret", "a new password\n");
    repo.write(".git/info/exclude", "secret\n");
    repo.git(&["rm", "-q", "--cached", "secret"]);
    repo.commit(&["secret"], "x").expect("a commit");
    assert_eq!(repo.committed(), "D\tsecret\n");
    assert!(repo.path().join("secret").exists());
    // And one with a new file at its old name.
    repo.git(&["mv", "a", "b"]);
    repo.write("a", "not chosen\n");
    repo.commit(&["b"], "x").expect("a commit");
    assert_eq!(repo.committed(), "D\ta\nA\tb\n");
    assert_eq!(repo.state(), "?? a\n");
}

#[test]
fn a_file_can_become_a_folder_and_a_folder_a_file() {
    let repo = Repo::with(&["a", "b/c"]);
    fs::remove_file(repo.path().join("a")).expect("no file");
    repo.write("a/new", "new\n");
    fs::remove_dir_all(repo.path().join("b")).expect("no folder");
    repo.write("b", "new\n");
    repo.commit(&["a", "a/new", "b", "b/c"], "x")
        .expect("a commit");
    assert_eq!(repo.git(&["ls-files"]), "a/new\nb\n");
    assert_eq!(repo.state(), "");
}

#[test]
fn another_case_of_a_name_can_be_committed() {
    let repo = Repo::with(&["name"]);
    repo.git(&["mv", "name", "Name"]);
    repo.write("Name", "old\nnew\n");
    repo.commit(&["Name"], "x").expect("a commit");
    assert_eq!(repo.git(&["ls-files"]), "Name\n");
    assert_eq!(repo.state(), "");
}

#[test]
fn a_hook_sees_what_it_sees_in_a_terminal() {
    let repo = Repo::with(&["a.rs", "b.rs"]);
    repo.write("a.rs", "new\n");
    repo.write("b.rs", "new\n");
    repo.git(&["add", "b.rs"]);
    // Patterns work in it, and it sees only the chosen files.
    repo.hook(
        "pre-commit",
        "git diff --cached --name-only -- '*.rs' >.git/seen",
    );
    repo.commit(&["a.rs"], "x").expect("a commit");
    let seen = fs::read_to_string(repo.path().join(".git/seen"));
    assert_eq!(seen.expect("the names"), "a.rs\n");
    // What it changes is in the commit too.
    repo.hook("pre-commit", "echo hook >b.rs\ngit add b.rs");
    repo.commit(&["b.rs"], "x").expect("a commit");
    assert_eq!(repo.git(&["show", "HEAD:b.rs"]), "hook\n");
    assert_eq!(repo.state(), "");
}

#[test]
fn a_failure_leaves_what_was_staged() {
    let repo = Repo::with(&["a", "b"]);
    repo.hook("pre-commit", "exit 1");
    repo.git(&["rm", "-q", "--cached", "a"]);
    repo.write("n", "staged\n");
    repo.git(&["add", "n"]);
    repo.write("n", "disk\n");
    let before = repo.git(&["ls-files", "--stage"]);
    repo.commit(&["n"], "x").expect_err("a refusal");
    assert_eq!(repo.git(&["ls-files", "--stage"]), before);
    // A commit of the same content.
    repo.write("b", "new\n");
    let files = repo.files();
    let b = files.iter().find(|file| file.path == "b").expect("b");
    repo.write("b", "old\n");
    let same = repo.open().commit(&[b], "x");
    assert!(matches!(same, Err(GitError::NoChanges)), "{same:?}");
}
