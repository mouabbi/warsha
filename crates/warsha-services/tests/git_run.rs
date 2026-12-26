//! These tests use the Git of this computer. Its aliases run `sh`, also on Windows, and so stand
//! for programs that hang or talk too much.

use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use warsha_services::git::{GitError, LOCAL, run, run_allowing};
use warsha_services::process::{self, Cancel, Limits, RunError};

fn sh(script: &str, limits: Limits, cancel: &Cancel) -> Result<Vec<u8>, GitError> {
    let alias = format!("alias.test=!{script}");
    run(Path::new("."), &["-c", &alias, "test"], limits, cancel)
}

fn quick(time: u64) -> Limits {
    Limits {
        time: Duration::from_millis(time),
        ..LOCAL
    }
}

#[test]
fn output_and_errors_come_back() {
    let cancel = Cancel::default();
    let version = run(Path::new("."), &["version"], LOCAL, &cancel).unwrap();
    assert!(version.starts_with(b"git version "));
    assert_eq!(
        sh("printf 'a\\0é\\n'", LOCAL, &cancel).unwrap(),
        "a\0é\n".as_bytes()
    );

    let error = sh("echo 'no such thing' >&2; exit 3; echo", LOCAL, &cancel).unwrap_err();
    assert!(
        matches!(&error, GitError::Failed { code: Some(3), .. }),
        "{error:?}"
    );
    assert_eq!(error.to_string(), "no such thing");
    let error = run(
        Path::new("."),
        &["rev-parse", "--verify", "--quiet", "nothing"],
        LOCAL,
        &cancel,
    );
    assert_eq!(error.unwrap_err().to_string(), "Git ended with code 1.");
    let allowed = ["rev-parse", "--verify", "--quiet", "nothing"];
    assert_eq!(
        run_allowing(&[0, 1], Path::new("."), &allowed, LOCAL, &cancel).unwrap(),
        b""
    );
}

#[test]
fn a_program_that_hangs_is_stopped() {
    let start = Instant::now();
    let error = sh("sleep 30", quick(300), &Cancel::default()).unwrap_err();
    assert!(matches!(error, GitError::TimedOut { .. }), "{error:?}");
    let time = start.elapsed();
    assert!(
        (Duration::from_millis(300)..Duration::from_secs(10)).contains(&time),
        "{time:?}"
    );
}

#[test]
fn a_program_can_be_cancelled() {
    let cancel = Cancel::default();
    let other = cancel.clone();
    let start = Instant::now();
    let thread = std::thread::spawn(move || sh("sleep 30", LOCAL, &other));
    std::thread::sleep(Duration::from_millis(300));
    cancel.cancel();
    assert!(matches!(thread.join().unwrap(), Err(GitError::Cancelled)));
    assert!(start.elapsed() < Duration::from_secs(10));
    // The next one does not even start.
    assert!(matches!(
        sh("true", LOCAL, &cancel),
        Err(GitError::Cancelled)
    ));
}

#[test]
fn too_much_output_is_an_error_and_not_a_shorter_answer() {
    let limits = Limits {
        output: 100_000,
        ..LOCAL
    };
    let start = Instant::now();
    let error = sh("yes", limits, &Cancel::default()).unwrap_err();
    assert!(matches!(error, GitError::TooMuchOutput { .. }), "{error:?}");
    assert!(start.elapsed() < Duration::from_secs(10));

    let zeros = |count: u32| format!("head -c {count} /dev/zero");
    assert_eq!(
        sh(&zeros(100_000), limits, &Cancel::default())
            .unwrap()
            .len(),
        100_000
    );
    assert!(sh(&zeros(100_001), limits, &Cancel::default()).is_err());
    // Many messages do not stop a program, and are cut.
    let error = sh(
        "head -c 300000 /dev/zero | tr '\\0' x >&2; exit 1; echo",
        limits,
        &Cancel::default(),
    );
    assert_eq!(error.unwrap_err().to_string().len(), 64 * 1024);
}

#[test]
fn something_left_running_does_not_hold_us() {
    let start = Instant::now();
    let mut git = Command::new("git");
    git.args(["-c", "alias.test=!sleep 8 & echo done; true", "test"]);
    let error = process::run(&mut git, LOCAL, &Cancel::default());
    let Err(RunError::Incomplete(finished)) = error else {
        panic!("{error:?}")
    };
    assert_eq!(
        (finished.code, finished.output.as_slice()),
        (Some(0), &b"done\n"[..])
    );
    assert!(
        start.elapsed() < Duration::from_secs(6),
        "{:?}",
        start.elapsed()
    );
}

/// Its writer gets an error, instead of a reader that takes its output forever.
#[cfg(unix)]
#[test]
fn what_is_left_running_ends_with_its_next_output() {
    let folder = tempfile::tempdir().unwrap();
    let mark = folder.path().join("mark");
    let script = format!(
        "(trap '' PIPE; while echo x; do sleep 0.1; done; echo end > '{}') & exec sleep 30",
        mark.display()
    );
    let mut sh = Command::new("sh");
    let error = process::run(sh.args(["-c", &script]), quick(300), &Cancel::default());
    assert!(matches!(error, Err(RunError::TimedOut)), "{error:?}");
    std::thread::sleep(Duration::from_secs(1));
    assert!(mark.exists());
}

/// What a hook sets for its programs does not change ours.
#[test]
fn the_environment_does_not_choose_the_repository() {
    // Only this process, because tests with `set_var` disturb each other.
    if std::env::var_os("GIT_DIR").is_none() {
        let mut again = Command::new(std::env::current_exe().unwrap());
        again.args(["--exact", "the_environment_does_not_choose_the_repository"]);
        for name in ["GIT_DIR", "GIT_OBJECT_DIRECTORY", "GIT_INDEX_FILE"] {
            again.env(name, "nowhere");
        }
        for name in [
            "GIT_GLOB_PATHSPECS",
            "GIT_ICASE_PATHSPECS",
            "GIT_CONFIG_COUNT",
        ] {
            again.env(name, "1");
        }
        assert!(
            again
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let run =
        |arguments: &[&str]| run(folder.path(), arguments, LOCAL, &Cancel::default()).unwrap();
    run(&["init", "-q"]);
    std::fs::write(folder.path().join("a"), "x").unwrap();
    run(&["add", "--", "a"]);
    assert_eq!(run(&["ls-files", "--", "a"]), b"a\n");
}

#[test]
fn a_missing_program_has_its_own_error() {
    let error = process::run(
        &mut Command::new("warsha-no-such-program"),
        LOCAL,
        &Cancel::default(),
    );
    assert!(matches!(error, Err(RunError::Start(e)) if e.kind() == std::io::ErrorKind::NotFound));
}

/// A stopped Git takes its children with it, such as a hook that still writes files.
#[cfg(windows)]
#[test]
fn children_are_stopped_too() {
    let folder = tempfile::tempdir().unwrap();
    let mark = folder.path().join("mark");
    let script = format!(
        "sleep 3; echo x > '{}'; true",
        mark.display().to_string().replace('\\', "/")
    );
    let error = sh(&script, quick(1000), &Cancel::default()).unwrap_err();
    assert!(matches!(error, GitError::TimedOut { .. }), "{error:?}");
    std::thread::sleep(Duration::from_secs(4));
    assert!(!mark.exists());
}
