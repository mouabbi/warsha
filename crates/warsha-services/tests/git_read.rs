use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use proptest::prelude::*;
use tempfile::TempDir;
use warsha_services::git::{
    Change, DiffLine, File, GitError, LineKind, Lines, Repository, Status, Upstream,
    parse_branches, parse_counts, parse_diff, parse_status, parse_worktrees, side_by_side,
};
use warsha_services::process::Cancel;

struct Repo {
    folder: TempDir,
}

impl Repo {
    fn new() -> Self {
        Self::with("--object-format=sha1")
    }

    fn with(format: &str) -> Self {
        let repo = Self {
            folder: tempfile::tempdir().expect("a folder"),
        };
        repo.git(&["init", "-q", "-b", "main", format]);
        for (name, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
            ("core.longPaths", "true"),
        ] {
            repo.git(&["config", name, value]);
        }
        repo
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    fn git(&self, arguments: &[&str]) {
        assert!(self.try_git(arguments), "git {arguments:?}");
    }

    fn try_git(&self, arguments: &[&str]) -> bool {
        let mut git = Command::new("git");
        git.arg("-C").arg(self.path()).args(arguments);
        git.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("git runs")
            .success()
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.path().join(path);
        fs::create_dir_all(path.parent().expect("a parent")).expect("a folder");
        fs::write(path, content).expect("a file");
    }

    fn commit(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "x"]);
    }

    fn open(&self) -> Repository {
        Repository::find(self.path(), &Cancel::default())
            .expect("git works")
            .expect("a repository")
    }

    fn status(&self) -> Status {
        self.open().status(&Cancel::default()).expect("a status")
    }

    fn file(&self, path: &str) -> File {
        let mut files = self.status().files;
        files.retain(|file| file.path == path);
        assert_eq!(files.len(), 1, "{path}");
        files.remove(0)
    }

    /// The differences of a file, as Git writes them.
    fn diff(&self, path: &str) -> Vec<String> {
        let status = self.status();
        let file = status
            .files
            .iter()
            .find(|file| file.path == path)
            .expect("a changed file");
        let lines = self
            .open()
            .diff(&status, file, &Cancel::default())
            .expect("differences");
        let sign = |kind| match kind {
            LineKind::Added => "+",
            LineKind::Removed => "-",
            LineKind::Context => " ",
            LineKind::Hunk => "",
            LineKind::Note => "!",
        };
        lines
            .iter()
            .map(|line| format!("{}{}", sign(line.kind), line.text))
            .collect()
    }
}

fn text(added: u32, removed: u32) -> Lines {
    Lines::Text { added, removed }
}

/// Temporary folders can be behind a link.
fn real(path: impl AsRef<Path>) -> PathBuf {
    fs::canonicalize(path).expect("a path")
}

#[test]
fn repositories_are_found_from_any_folder_in_them() {
    let repo = Repo::new();
    repo.write("a/é b/file", "x");
    let cancel = Cancel::default();
    let found = Repository::find(&repo.path().join("a/é b"), &cancel)
        .unwrap()
        .unwrap();
    assert_eq!(real(&found.root), real(repo.path()));
    assert_eq!(real(&found.git_folder), real(repo.path().join(".git")));
    assert_eq!(found.git_folder, found.shared_folder);

    assert_eq!(
        Repository::find(&repo.path().join(".git"), &cancel).unwrap(),
        None,
        "no files here"
    );
    let empty = tempfile::tempdir().unwrap();
    assert_eq!(Repository::find(empty.path(), &cancel).unwrap(), None);
    let missing = Repository::find(&empty.path().join("missing"), &cancel);
    assert!(
        matches!(missing, Err(GitError::Failed { .. })),
        "{missing:?}"
    );
}

#[test]
fn a_repository_without_commits_has_a_status() {
    for format in ["--object-format=sha1", "--object-format=sha256"] {
        without_commits(&Repo::with(format));
    }
}

fn without_commits(repo: &Repo) {
    let empty = Status {
        branch: Some("main".into()),
        ..Status::default()
    };
    assert_eq!(repo.status(), empty);
    repo.write("staged", "1\n2\n");
    repo.git(&["add", "staged"]);
    repo.write("new", "1\n2\n3");
    let staged = repo.file("staged");
    assert_eq!(
        (staged.staged, staged.unstaged, staged.lines),
        (Some(Change::Added), None, text(2, 0))
    );
    assert_eq!(repo.diff("staged"), ["@@ -0,0 +1,2 @@", "+1", "+2"]);
    let new = repo.file("new");
    assert_eq!(
        (new.untracked, new.staged, new.lines),
        (true, None, text(3, 0))
    );
    assert_eq!(
        repo.diff("new")[1..],
        ["+1", "+2", "+3", "!No newline at end of file"]
    );
}

#[test]
fn every_kind_of_change_is_read() {
    let repo = Repo::new();
    let long: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    repo.write("moved from", &long);
    for name in ["changed", "both", "deleted", "deleted later"] {
        repo.write(name, "1\n2\n3\n");
    }
    repo.write("image", b"\0\x01\x02");
    repo.commit();

    fs::create_dir(repo.path().join("to")).unwrap();
    repo.git(&["mv", "moved from", "to/moved ü"]);
    repo.write("to/moved ü", format!("{long}one more\n"));
    repo.write("changed", "1\nzwei\n3\n");
    repo.write("both", "0\n1\n2\n3\n");
    repo.git(&["add", "both"]);
    repo.write("both", "0\n1\n2\n");
    repo.git(&["rm", "-q", "deleted"]);
    fs::remove_file(repo.path().join("deleted later")).unwrap();
    repo.write("image", b"\0\x03");
    repo.write("new image", b"a\0b");
    repo.write("folder/new", "");

    let about = |path: &str| {
        let file = repo.file(path);
        (file.staged, file.unstaged, file.lines)
    };
    use Change::{Deleted, Modified, Renamed};
    assert_eq!(
        about("to/moved ü"),
        (Some(Renamed), Some(Modified), text(1, 0))
    );
    assert_eq!(
        repo.file("to/moved ü").old_path.as_deref(),
        Some("moved from")
    );
    assert_eq!(about("changed"), (None, Some(Modified), text(1, 1)));
    assert_eq!(about("both"), (Some(Modified), Some(Modified), text(1, 1)));
    assert_eq!(about("deleted"), (Some(Deleted), None, text(0, 3)));
    assert_eq!(about("deleted later"), (None, Some(Deleted), text(0, 3)));
    assert_eq!(about("image"), (None, Some(Modified), Lines::Binary));
    assert_eq!(about("new image"), (None, None, Lines::Binary));
    assert_eq!(about("folder/new"), (None, None, text(0, 0)));
    assert_eq!(repo.status().files.len(), 8);

    assert_eq!(
        repo.diff("changed"),
        ["@@ -1,3 +1,3 @@", " 1", "-2", "+zwei", " 3"]
    );
    assert_eq!(repo.diff("to/moved ü").last().unwrap(), "+one more");
    assert_eq!(
        repo.diff("to/moved ü").len(),
        5,
        "only what changed since it moved"
    );
    assert_eq!(repo.diff("deleted")[1..], ["-1", "-2", "-3"]);
    assert_eq!(repo.diff("image").len(), 1);
    assert!(repo.diff("new image")[0].starts_with("!Binary files"));
}

#[test]
fn conflicts_are_marked() {
    let repo = Repo::new();
    repo.write("a b", "1\n");
    repo.write("gone", "1\n");
    repo.commit();
    repo.git(&["switch", "-q", "-c", "other"]);
    repo.write("a b", "2\n");
    repo.git(&["rm", "-q", "gone"]);
    repo.commit();
    repo.git(&["switch", "-q", "main"]);
    repo.write("a b", "3\n");
    repo.write("gone", "4\n");
    repo.commit();
    assert!(!repo.try_git(&["merge", "-q", "other"]));
    let file = repo.file("a b");
    assert!(file.conflict && !file.untracked);
    assert_eq!(file.lines, text(4, 0), "with the marks of the conflict");
    assert!(repo.file("gone").conflict);
    assert_eq!(
        repo.diff("a b")[1..],
        ["+<<<<<<< HEAD", " 3", "+=======", "+2", "+>>>>>>> other"]
    );
}

#[test]
fn difficult_names_are_read_and_used_exactly() {
    let repo = Repo::new();
    let mut names = vec![
        "-n",
        "*",
        "[a]",
        "صورة ١",
        "👩‍💻",
        "it's",
        "a  b",
        " a",
        "$HOME",
        "a\\b",
        "-",
    ];
    if cfg!(windows) {
        names.retain(|name| !name.contains(['*', '\\']));
    } else {
        names.extend(["tab\tnew\nline", "\"quoted\"", ":(glob)**", "R  x -> y"]);
    }
    for name in &names {
        repo.write(name, "1\n");
    }
    repo.commit();
    for name in &names {
        repo.write(name, format!("{name}\n"));
        assert_eq!(repo.status().files.len(), 1, "{name}");
        assert_eq!(
            repo.file(name).lines.clone(),
            text(name.split('\n').count() as u32, 1),
            "{name}"
        );
        assert_eq!(repo.diff(name)[1], "-1", "{name}");
        repo.git(&["checkout", "-q", "."]);
    }
}

#[test]
fn long_paths_work() {
    let repo = Repo::new();
    let path = format!("{}/file", ["a folder with quite a long name"; 10].join("/"));
    let folder = real(repo.path()).join(
        path.trim_end_matches("/file")
            .replace('/', std::path::MAIN_SEPARATOR_STR),
    );
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("file"), "1\n").unwrap();
    assert_eq!(repo.file(&path).lines, text(1, 0));
    assert_eq!(repo.diff(&path)[1..], ["+1"]);
    repo.commit();
    fs::write(folder.join("file"), "2\n").unwrap();
    assert_eq!(repo.file(&path).lines, text(1, 1));
}

#[test]
fn branches_and_worktrees_are_read() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    let cancel = Cancel::default();
    let other = tempfile::tempdir().unwrap();
    let path = other.path().join("tree é");
    repo.git(&["branch", "feature/one"]);
    repo.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "claude/1226",
        path.to_str().unwrap(),
    ]);
    let branches = repo.open().branches(&cancel).unwrap().items;
    let names: Vec<_> = branches
        .iter()
        .map(|b| (b.name.as_str(), b.current, b.worktree.is_some()))
        .collect();
    assert_eq!(
        names,
        [
            ("claude/1226", false, true),
            ("feature/one", false, false),
            ("main", true, true)
        ]
    );

    let worktrees = repo.open().worktrees(&cancel).unwrap().items;
    assert_eq!(real(&worktrees[0].path), real(repo.path()));
    assert_eq!(worktrees[0].branch.as_deref(), Some("main"));
    assert_eq!(real(&worktrees[1].path), real(&path));
    assert_eq!(worktrees[1].branch.as_deref(), Some("claude/1226"));

    let inside = Repository::find(&path, &cancel).unwrap().unwrap();
    assert_ne!(inside.git_folder, inside.shared_folder);
    assert_eq!(real(&inside.shared_folder), real(repo.path().join(".git")));
    assert_eq!(
        inside.status(&cancel).unwrap().branch.as_deref(),
        Some("claude/1226")
    );

    repo.git(&["worktree", "lock", path.to_str().unwrap()]);
    repo.git(&["checkout", "-q", "--detach"]);
    let worktrees = repo.open().worktrees(&cancel).unwrap().items;
    assert!(worktrees[0].branch.is_none() && worktrees[0].commit.is_some() && worktrees[1].locked);
    assert_eq!(repo.status().branch, None);
    repo.git(&["worktree", "unlock", path.to_str().unwrap()]);
    fs::remove_dir_all(&path).unwrap();
    assert!(repo.open().worktrees(&cancel).unwrap().items[1].missing);
}

#[test]
fn the_other_side_is_compared() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    assert_eq!(repo.status().upstream, None);
    repo.git(&["branch", "side"]);
    repo.git(&["branch", "-q", "--set-upstream-to=side"]);
    for n in ["2\n", "3\n"] {
        repo.write("a", n);
        repo.commit();
    }
    let upstream = |ahead_behind| {
        Some(Upstream {
            name: "side".into(),
            ahead_behind,
        })
    };
    assert_eq!(repo.status().upstream, upstream(Some((2, 0))));
    repo.git(&["branch", "-q", "-D", "side"]);
    assert_eq!(repo.status().upstream, upstream(None));
}

/// A repository from the internet can name programs in its settings. Looking at it runs none.
#[test]
fn programs_of_the_repository_do_not_run() {
    let repo = Repo::new();
    let mark = repo
        .path()
        .join(".git/mark")
        .to_str()
        .unwrap()
        .replace('\\', "/");
    let evil = format!("sh -c 'echo x >> \"{mark}\"; cat'");
    let set = |place: &str, names: &[&str]| {
        for name in names {
            repo.git(&["-C", place, "config", name, &evil]);
        }
    };
    // A submodule has settings of its own.
    repo.write("inner/a", "1\n");
    repo.write("inner/.gitattributes", "* filter=evil diff=evil\n");
    for arguments in [
        &["init", "-q"][..],
        &["add", "-A"],
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "x",
        ],
    ] {
        repo.git(&[&["-C", "inner"], arguments].concat());
    }
    repo.write("a", "1\n");
    repo.write("c", "1\n");
    repo.write(
        ".gitattributes",
        "a filter=evil diff=evil\nc filter=a=b.c diff=evil\nb filter=evil\n",
    );
    repo.commit();
    set(
        "inner",
        &[
            "core.fsmonitor",
            "diff.external",
            "filter.evil.clean",
            "filter.evil.process",
        ],
    );
    set(
        ".",
        &[
            "core.fsmonitor",
            "core.pager",
            "core.sshCommand",
            "diff.external",
            "diff.evil.command",
            "diff.evil.textconv",
            "filter.evil.clean",
            "filter.evil.smudge",
            "filter.a=b.c.clean",
            "filter.a=b.c.process",
        ],
    );
    repo.git(&["config", "filter.evil.required", "true"]);
    repo.git(&["config", "diff.submodule", "diff"]);
    let _ = fs::remove_file(&mark);

    repo.write("a", "2\n");
    repo.write("b", "2\n");
    repo.write("c", "2\n");
    repo.write("inner/a", "2\n");
    assert_eq!(repo.status().files.len(), 3);
    assert_eq!(repo.diff("a"), ["@@ -1 +1 @@", "-1", "+2"]);
    assert_eq!(repo.diff("b")[1..], ["+2"]);
    assert_eq!(repo.diff("c")[1..], ["-1", "+2"]);
    repo.open().branches(&Cancel::default()).unwrap();
    repo.open().worktrees(&Cancel::default()).unwrap();
    assert!(!Path::new(&mark).exists());

    // This one is a change here: another commit. It is shown without looking into the submodule.
    let _ = repo.try_git(&[
        "-C",
        "inner",
        "-c",
        "filter.evil.clean=",
        "-c",
        "filter.evil.process=",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "user.name=T",
        "-c",
        "user.email=t@example.com",
        "commit",
        "-qam",
        "y",
    ]);
    let _ = fs::remove_file(&mark);
    assert_eq!(repo.file("inner").unstaged, Some(Change::Modified));
    assert_eq!(repo.diff("inner").len(), 3);
    assert!(!Path::new(&mark).exists());

    // The test does what it says: Git by itself does run them.
    assert!(repo.try_git(&["status"]));
    assert!(Path::new(&mark).exists());
}

/// A partial clone lacks files, and fetches them with a program that its settings name.
#[test]
fn missing_files_are_not_fetched() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    let mark = repo
        .path()
        .join(".git/mark")
        .to_str()
        .unwrap()
        .replace('\\', "/");
    repo.git(&[
        "config",
        "core.sshCommand",
        &format!("sh -c 'echo x >> \"{mark}\"'"),
    ]);
    repo.git(&["config", "remote.origin.url", "ssh://example.invalid/x"]);
    repo.git(&["config", "remote.origin.promisor", "true"]);
    repo.git(&["config", "extensions.partialClone", "origin"]);
    repo.git(&["config", "core.repositoryFormatVersion", "1"]);
    // The object of a file with "1\n".
    let object = repo
        .path()
        .join(".git/objects/d0/0491fd7e5bb6fa28c517a0bb32b8b506539d4d");
    fs::rename(&object, repo.path().join(".git/away")).unwrap();
    repo.write("a", "2\n");
    let status = repo.open().status(&Cancel::default());
    assert!(matches!(status, Err(GitError::Failed { .. })), "{status:?}");
    assert!(!Path::new(&mark).exists());
}

#[test]
fn a_file_can_become_a_folder() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    fs::remove_file(repo.path().join("a")).unwrap();
    repo.write("a/b", "2\n");
    repo.git(&["add", "-A"]);
    assert_eq!(
        repo.diff("a"),
        ["@@ -1 +0,0 @@", "-1", "!a/a/b b/a/b", "@@ -0,0 +1 @@", "+2"]
    );
}

#[test]
fn a_file_that_went_away_is_an_error_and_not_empty() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    let status = repo.status();
    fs::remove_file(repo.path().join("a")).unwrap();
    let diff = repo
        .open()
        .diff(&status, &status.files[0], &Cancel::default());
    assert!(matches!(diff, Err(GitError::Failed { .. })), "{diff:?}");
}

/// 50,000 changed files, without the time to write them all.
#[test]
fn a_very_large_repository_is_read() {
    use std::io::Write;
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    let mut git = Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["update-index", "--index-info"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = String::new();
    for n in 0..50_000 {
        // The object of a file with "1\n".
        input += &format!(
            "100644 d00491fd7e5bb6fa28c517a0bb32b8b506539d4d\tfolder {}/file {n}\n",
            n / 100
        );
    }
    git.stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    assert!(git.wait().unwrap().success());
    repo.git(&["commit", "-q", "-m", "x"]);
    // Git keeps a repository with 50,000 real files packed. Here it would open the file of the one
    // object 50,000 times, which takes four times as long on Windows.
    repo.git(&["repack", "-q", "-a", "-d"]);
    let files = repo.status().files;
    assert_eq!(files.len(), 50_000);
    assert!(
        files
            .iter()
            .all(|file| file.unstaged == Some(Change::Deleted) && file.lines == text(0, 1))
    );
}

#[test]
fn reading_can_be_cancelled() {
    let repo = Repo::new();
    let cancel = Cancel::default();
    let repository = repo.open();
    cancel.cancel();
    assert!(matches!(
        repository.status(&cancel),
        Err(GitError::Cancelled)
    ));
}

#[test]
fn lines_have_their_numbers_and_neighbours() {
    let diff = b"diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -10,4 +10,5 @@ fn x()\n a\n-b\n-c\n+B\n+C\n+D\n\n-e\n\\ No newline at end of file\n+++ e\n";
    let lines = parse_diff(diff);
    let short: Vec<_> = lines
        .iter()
        .map(|DiffLine { old, new, text, .. }| (*old, *new, text.as_str()))
        .collect();
    let expected = [
        (None, None, "@@ -10,4 +10,5 @@ fn x()"),
        (Some(10), Some(10), "a"),
        (Some(11), None, "b"),
        (Some(12), None, "c"),
        (None, Some(11), "B"),
        (None, Some(12), "C"),
        (None, Some(13), "D"),
        (Some(13), Some(14), ""),
        (Some(14), None, "e"),
        (None, None, "No newline at end of file"),
        (None, Some(15), "++ e"),
    ];
    assert_eq!(short, expected);
    let both = |at| (Some(at), Some(at));
    let rows = [
        both(0),
        both(1),
        (Some(2), Some(4)),
        (Some(3), Some(5)),
        (None, Some(6)),
        both(7),
        (Some(8), None),
        both(9),
        (None, Some(10)),
    ];
    assert_eq!(side_by_side(&lines), rows);
    let lines = parse_diff(b"@@ -1 +1 @@\n-a\n+b\n-c\n-d\n+e\n");
    assert_eq!(
        side_by_side(&lines)[1..],
        [(Some(1), Some(2)), (Some(3), Some(5)), (Some(4), None)]
    );
}

#[test]
fn cut_output_is_not_taken_for_a_whole_one() {
    assert_eq!(parse_status(b"1 M. N... 100644 100644"), None);
    assert_eq!(parse_status(b"2 R. N... 1 1 1 a b R100 new\0"), None);
    assert_eq!(parse_counts(b"1\t2\t\0old\0"), None);
    assert_eq!(parse_counts(b"1\t2"), None);
    assert_eq!(parse_branches(b"main\0*"), None);
    assert_eq!(parse_branches(b"main\0*\0/a\nb\0\nx\0 \0"), None);
    let branches = parse_branches(b"main\0*\0/a\nb\0\nx\0 \0\0\n").unwrap();
    assert_eq!(branches[0].worktree.as_deref(), Some("/a\nb"));
    assert_eq!((branches[1].name.as_str(), branches.len()), ("x", 2));
    assert_eq!(parse_worktrees(b"HEAD abc\0"), None);
}

proptest! {
    #[test]
    fn nonsense_is_harmless(
        bytes in prop::collection::vec(prop_oneof![
            prop::sample::select(b"\0\n\t @+-\\12u?#MARD.,".to_vec()),
            any::<u8>(),
        ], 0..200),
    ) {
        let _ = (parse_status(&bytes), parse_counts(&bytes), parse_branches(&bytes), parse_worktrees(&bytes));
        let lines = parse_diff(&bytes);
        let rows = side_by_side(&lines);
        let left: Vec<_> = rows.iter().filter_map(|row| row.0).collect();
        let right: Vec<_> = rows.iter().filter_map(|row| row.1).collect();
        let of = |other| -> Vec<_> { (0..lines.len()).filter(|at| lines[*at].kind != other).collect() };
        prop_assert_eq!(left, of(LineKind::Added), "every line is there once, in its order");
        prop_assert_eq!(right, of(LineKind::Removed));
    }
}

#[test]
fn a_hook_of_the_repository_does_not_run() {
    let repo = Repo::new();
    for n in 0..4 {
        repo.write(&format!("{n}"), "x");
    }
    repo.commit();
    let hook = repo.path().join(".git/hooks/post-index-change");
    repo.write(".git/hooks/post-index-change", "#!/bin/sh\necho ran >ran\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("rights");
    }
    // The content is the same, but Git has to look, and wants to remember that.
    let touch = || {
        repo.write("0", "changed");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        for n in 1..4 {
            let file = fs::File::options()
                .write(true)
                .open(repo.path().join(format!("{n}")));
            file.expect("a file").set_modified(old).expect("a time");
        }
    };
    touch();
    let status = repo.status();
    repo.open()
        .diff(&status, &repo.file("0"), &Cancel::default())
        .expect("a diff");
    assert!(!repo.path().join("ran").exists());
    // The same without protection, to know that this test can fail.
    repo.git(&["diff"]);
    assert!(repo.path().join("ran").exists(), "{hook:?}");
}

#[test]
fn a_file_can_have_the_name_of_the_base() {
    let repo = Repo::new();
    repo.write("HEAD", "a\n");
    repo.commit();
    repo.write("HEAD", "b\n");
    assert_eq!(repo.file("HEAD").lines, text(1, 1));
}

#[test]
fn another_repository_inside_is_no_error() {
    let repo = Repo::new();
    repo.git(&["init", "-q", "nest"]);
    let status = repo.status();
    let file = status.files.first().expect("the folder");
    let lines = repo
        .open()
        .diff(&status, file, &Cancel::default())
        .expect("a note");
    assert_eq!(lines[0].text, "This is a folder.");
}

#[test]
fn a_renamed_file_shows_its_own_lines() {
    let secret = |lines: Vec<String>| assert!(!lines.join("").contains("secret"), "{lines:?}");
    // The old name is a folder now, with another file.
    let repo = Repo::new();
    repo.write("conf", "1\n2\n3\n");
    repo.commit();
    repo.git(&["mv", "conf", "tmp"]);
    repo.write("conf/a", "secret\n");
    repo.git(&["mv", "tmp", "conf/z"]);
    repo.git(&["add", "-A"]);
    assert_eq!(repo.file("conf/z").old_path.as_deref(), Some("conf"));
    assert_eq!(repo.diff("conf/z"), [""; 0]);

    // The old name is a new file.
    let repo = Repo::new();
    repo.write("a", "1\n2\n3\n4\n");
    repo.commit();
    repo.git(&["mv", "a", "b"]);
    repo.write("a", "secret\n");
    repo.write("b", "1\n2\n3\n4\n5\n");
    repo.git(&["add", "-N", "a"]);
    secret(repo.diff("b"));
    assert_eq!(repo.diff("b").last().map(String::as_str), Some("+5"));

    // Settings that look for copies.
    let repo = Repo::new();
    repo.git(&["config", "diff.renames", "copies"]);
    repo.git(&["config", "status.renames", "copies"]);
    repo.write("a", "1\n2\n3\n4\n");
    repo.commit();
    repo.write("b", "1\n2\n3\n4\n");
    repo.write("a", "1\n2\nsecret\n4\n");
    repo.git(&["add", "-A"]);
    assert_eq!(repo.file("b").staged, Some(Change::Added));
    assert_eq!(repo.file("b").lines, text(4, 0));
    secret(repo.diff("b"));
    assert_eq!(repo.diff("b").len(), 5);
}

#[test]
fn a_renamed_file_that_changed_a_lot_counts_what_is_shown() {
    let repo = Repo::new();
    let old: String = (0..20).map(|n| format!("old {n}\n")).collect();
    repo.write("a", old);
    repo.commit();
    repo.git(&["mv", "a", "b"]);
    repo.write("b", "new\n".repeat(6));
    let count = |sign| {
        repo.diff("b")
            .iter()
            .filter(|l| l.starts_with(sign))
            .count()
    };
    assert_eq!((count('+'), count('-')), (6, 20));
    assert_eq!(repo.file("b").lines, text(6, 20));
    fs::remove_file(repo.path().join("b")).unwrap();
    assert_eq!(repo.diff("b"), ["!This file is not on the disk any more."]);
}

#[cfg(unix)]
#[test]
fn what_cannot_be_read_is_told() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;

    let repo = Repo::new();
    let name = std::ffi::OsStr::from_bytes(b"caf\xe9");
    let damaged = repo.path().join(name);
    if fs::write(&damaged, "1\n").is_ok() {
        repo.commit();
        fs::write(&damaged, "2\n").unwrap();
        let status = repo.status();
        let diff = repo
            .open()
            .diff(&status, &status.files[0], &Cancel::default());
        assert!(matches!(diff, Err(GitError::UnreadableName)), "{diff:?}");
    }

    assert_eq!(repo.status().warning, None);
    repo.write("closed/x", "x");
    let mode = |mode| {
        let folder = repo.path().join("closed");
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    mode(0);
    let is_closed = fs::read_dir(repo.path().join("closed")).is_err();
    let warning = repo.status().warning;
    mode(0o755);
    // An administrator can read everything.
    if is_closed {
        assert!(warning.unwrap().contains("closed/"));
    }

    repo.write("run", "x\n");
    repo.commit();
    let run = fs::Permissions::from_mode(0o755);
    fs::set_permissions(repo.path().join("run"), run).unwrap();
    assert_eq!(repo.diff("run"), ["!The file mode is now 100755."]);
}

#[test]
fn a_damaged_branch_is_told() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    let branches = || repo.open().branches(&Cancel::default()).unwrap();
    assert_eq!(branches().warning, None);
    repo.write(".git/refs/heads/broken", "nonsense\n");
    let branches = branches();
    assert_eq!(branches.items.len(), 1);
    assert!(branches.warning.unwrap().contains("broken"));
}

#[test]
fn a_worktree_without_its_git_folder_is_an_error() {
    let repo = Repo::new();
    let folder = repo.path().join("lost");
    repo.write("lost/.git", "gitdir: ../nowhere\n");
    let found = Repository::find(&folder, &Cancel::default());
    assert!(matches!(found, Err(GitError::Failed { .. })), "{found:?}");
}

#[test]
fn the_folder_of_a_worktree_is_right_when_its_git_folder_is_elsewhere() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    let other = tempfile::tempdir().unwrap();
    let git_folder = other.path().join("git");
    repo.git(&[
        "init",
        "-q",
        "--separate-git-dir",
        git_folder.to_str().unwrap(),
    ]);
    let linked = other.path().join("linked");
    repo.git(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "two",
        linked.to_str().unwrap(),
    ]);
    let cancel = Cancel::default();

    let here = repo.open();
    assert_eq!(
        real(&here.worktrees(&cancel).unwrap().items[0].path),
        real(repo.path())
    );
    let branches = here.branches(&cancel).unwrap().items;
    let main = branches.iter().find(|branch| branch.current).unwrap();
    assert_eq!(real(main.worktree.as_ref().unwrap()), real(repo.path()));

    // From the other one, Git does not know where the files are.
    let there = Repository::find(&linked, &cancel).unwrap().unwrap();
    let worktrees = there.worktrees(&cancel).unwrap().items;
    assert!(worktrees[0].missing, "{worktrees:?}");
    assert!(!worktrees[1].missing);
    let branches = there.branches(&cancel).unwrap().items;
    let main = branches.iter().find(|b| b.name == "main").unwrap();
    assert_eq!((main.checked_out, &main.worktree), (true, &None));
}

#[cfg(target_os = "linux")]
#[test]
fn files_without_an_end_are_not_read() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    repo.write("a", "2\n");
    repo.git(&["config", "diff.orderFile", "/dev/zero"]);
    repo.git(&["config", "core.attributesFile", "/dev/zero"]);
    let start = std::time::Instant::now();
    assert_eq!(repo.file("a").lines, text(1, 1));
    assert_eq!(repo.diff("a").len(), 3);
    assert!(start.elapsed().as_secs() < 5);
}

/// Adds up the lines that a difference shows.
fn shown(repo: &Repo, path: &str) -> Lines {
    let lines = repo.diff(path);
    let count = |sign| lines.iter().filter(|line| line.starts_with(sign)).count() as u32;
    text(count('+'), count('-'))
}

#[test]
fn the_counts_of_renamed_files_are_those_of_the_differences() {
    let numbers = |name: &str| -> String { (0..20).map(|n| format!("{name} {n}\n")).collect() };
    // The old name came back.
    let repo = Repo::new();
    repo.write("a", numbers("a"));
    repo.commit();
    repo.git(&["mv", "a", "b"]);
    repo.write("a", "zzz\n");
    repo.git(&["add", "-N", "a"]);
    assert_eq!(repo.file("b").lines, text(0, 0));
    assert_eq!(shown(&repo, "b"), text(0, 0));

    // Renamed twice, the second time without Git.
    let repo = Repo::new();
    repo.write("a", numbers("a"));
    repo.commit();
    repo.git(&["mv", "a", "b"]);
    fs::rename(repo.path().join("b"), repo.path().join("c")).unwrap();
    repo.git(&["add", "-N", "c"]);
    assert_eq!(repo.file("c").lines, shown(&repo, "c"));

    // The new content is more like another file that is gone.
    let repo = Repo::new();
    repo.write("a1", numbers("one"));
    repo.write("a2", numbers("two"));
    repo.commit();
    repo.git(&["mv", "a1", "b"]);
    repo.git(&["rm", "-q", "a2"]);
    repo.write("b", numbers("two") + "more\n");
    assert_eq!(repo.file("b").lines, text(21, 20));
    assert_eq!(shown(&repo, "b"), text(21, 20));
}

#[test]
fn an_old_name_is_not_taken_for_something_else() {
    let repo = Repo::new();
    repo.write("secret", "secret\n");
    repo.write("a", "x\n");
    repo.commit();
    repo.git(&["branch", "b"]);
    let object = Command::new("git")
        .arg("-C")
        .arg(repo.path())
        .args(["rev-parse", "--short", "HEAD:secret"])
        .output()
        .unwrap()
        .stdout;
    let describes = format!("log-g{}", String::from_utf8(object).unwrap().trim());
    for (n, old) in [describes.as_str(), "a..b", "a...b"]
        .into_iter()
        .enumerate()
    {
        let new = format!("moved {n}");
        repo.write(old, format!("{n}\n2\n3\n4\n"));
        repo.commit();
        repo.git(&["mv", old, &new]);
        repo.write(&new, format!("{n}\n2\n3\n4\n5\n"));
        assert_eq!(repo.file(&new).old_path.as_deref(), Some(old));
        assert_eq!(repo.file(&new).lines, text(1, 0));
        assert_eq!(repo.diff(&new)[1..], [" 2", " 3", " 4", "+5"]);
        repo.commit();
    }
}

#[test]
fn other_things_than_files_can_be_renamed() {
    let repo = Repo::new();
    repo.write("a", "1\n2\n3\n");
    let inner = Repo::new();
    inner.write("x", "x");
    inner.commit();
    let source = inner.path().to_str().unwrap();
    repo.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        source,
        "sub",
    ]);
    repo.commit();
    repo.git(&["mv", "sub", "sub2"]);
    let file = repo.file("sub2");
    assert_eq!(
        (file.old_path.as_deref(), file.lines),
        (Some("sub"), text(0, 0))
    );
    assert_eq!(repo.diff("sub2"), [""; 0]);

    // The new name is a folder now.
    repo.git(&["mv", "a", "b"]);
    fs::remove_file(repo.path().join("b")).unwrap();
    repo.write("b/c", "other\n");
    assert_eq!(repo.diff("b"), ["!This file is not on the disk any more."]);
    assert_eq!(repo.file("b").lines, Lines::Unknown);
}

#[cfg(unix)]
#[test]
fn a_renamed_file_can_have_another_mode() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new();
    repo.write("a", "1\n2\n3\n");
    repo.commit();
    repo.git(&["mv", "a", "b"]);
    fs::set_permissions(repo.path().join("b"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(repo.diff("b"), ["!The file mode is now 100755."]);
}

#[test]
fn a_bare_repository_holds_no_branch() {
    let repo = Repo::new();
    repo.write("a", "1\n");
    repo.commit();
    let folder = tempfile::tempdir().unwrap();
    // Worktrees beside a bare repository, with both usual names.
    for name in ["bare.git", "project/.git"] {
        let bare = folder.path().join(name);
        let linked = folder
            .path()
            .join(format!("{}-two", name.replace('/', "-")));
        let (bare, linked) = (bare.to_str().unwrap(), linked.to_str().unwrap());
        repo.git(&["clone", "-q", "--bare", ".", bare]);
        repo.git(&["-C", bare, "worktree", "add", "-q", "-b", "two", linked]);
        let cancel = Cancel::default();
        let there = Repository::find(Path::new(linked), &cancel)
            .unwrap()
            .unwrap();
        assert!(there.worktrees(&cancel).unwrap().items[0].bare);
        let branches = there.branches(&cancel).unwrap().items;
        let states: Vec<_> = branches
            .iter()
            .map(|b| (b.name.as_str(), b.checked_out, b.worktree.is_some()))
            .collect();
        assert_eq!(
            states,
            [("main", false, false), ("two", true, true)],
            "{name}"
        );
        // Git agrees.
        repo.git(&["-C", linked, "switch", "-q", "main"]);
    }
}
