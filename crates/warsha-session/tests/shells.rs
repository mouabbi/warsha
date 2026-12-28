use std::path::{Path, PathBuf};

use warsha_session::program::Program;
use warsha_session::shells::{Places, Shell, find};

fn places() -> Places {
    Places {
        path: vec!["/tools".into(), "/else/Git/cmd".into()],
        windows: Some("/windows".into()),
        programs: Some("/programs".into()),
        local: Some("/local".into()),
        prompt: None,
        prompt_command: None,
        linux: vec!["Ubuntu".into(), "docker-desktop".into()],
    }
}

fn found(places: &Places, files: &[&str]) -> Vec<Shell> {
    find(places, |file| files.iter().any(|f| file == Path::new(f)))
}

fn names(shells: &[Shell]) -> Vec<&str> {
    shells.iter().map(|shell| shell.name.as_str()).collect()
}

const POWERSHELL: &str = "/windows/System32/WindowsPowerShell/v1.0/powershell.exe";
const CMD: &str = "/windows/System32/cmd.exe";
const WSL: &str = "/windows/System32/wsl.exe";

#[test]
fn only_shells_that_are_here_are_found() {
    assert_eq!(found(&places(), &[]), []);
    let all = [
        POWERSHELL,
        CMD,
        WSL,
        "/tools/pwsh.exe",
        "/programs/Git/bin/bash.exe",
    ];
    let shells = found(&places(), &all);
    let wanted = [
        "PowerShell 7",
        "Windows PowerShell",
        "Command Prompt",
        "Git Bash",
        "Ubuntu",
    ];
    assert_eq!(names(&shells), wanted);
    assert_eq!(found(&Places::default(), &all), []);
}

#[test]
fn git_can_be_in_any_folder() {
    let files = ["/else/Git/cmd/git.exe", "/else/Git/bin/bash.exe"];
    let shells = found(&places(), &files);
    assert_eq!(shells[0].file, PathBuf::from("/else/Git/bin/bash.exe"));
    // This one belongs to WSL.
    assert_eq!(found(&places(), &["/tools/bash.exe"]), []);
    // Anyone could put a file into a folder of the drive.
    assert_eq!(found(&places(), &["/tools/git.exe", "/bin/bash.exe"]), []);
}

#[test]
fn the_prompt_command_of_the_user_stays_in_bash() {
    let command = |own: Option<&str>| {
        let places = Places {
            prompt_command: own.map(String::from),
            ..places()
        };
        found(&places, &["/programs/Git/bin/bash.exe"])[0].environment[0]
            .1
            .clone()
    };
    let plain = command(None);
    assert_eq!(command(Some(" ")), plain);
    let own = command(Some("history -a"));
    assert_eq!(own, format!("history -a\n{plain}"));
    assert_eq!(command(Some(&own)), own);
}

#[test]
fn a_linux_starts_in_its_own_home_only_without_a_folder() {
    let shells = found(&places(), &[WSL]);
    assert_eq!(names(&shells), ["Ubuntu"]);
    assert_eq!(shells[0].arguments, ["--distribution", "Ubuntu"]);
    let usual = Program {
        folder: Some("/home".into()),
        environment: [("A".into(), "1".into())].into(),
        ..Program::default()
    };
    let start = |folder: Option<&str>| {
        let program = shells[0].program(&usual, folder.map(PathBuf::from));
        program.expect("a path that is Unicode")
    };
    let there = start(Some("/work"));
    // Windows writes the same path with other separators.
    assert_eq!(Path::new(&there.program), Path::new(WSL));
    assert_eq!(there.arguments, ["--distribution", "Ubuntu"]);
    assert_eq!(there.folder, Some("/work".into()));
    assert_eq!(there.environment, usual.environment);
    let home = start(None);
    assert_eq!(home.arguments, ["--distribution", "Ubuntu", "--cd", "~"]);
    assert_eq!(home.folder, usual.folder);
}

#[test]
fn the_prompt_of_the_user_stays_in_cmd() {
    let prompt = |own: Option<&str>| {
        let places = Places {
            prompt: own.map(String::from),
            ..places()
        };
        found(&places, &[CMD])[0].environment[0].1.clone()
    };
    assert!(prompt(None).ends_with("$P$G"));
    assert!(prompt(Some("")).ends_with("$P$G"));
    let own = prompt(Some("mine$G"));
    assert!(own.ends_with("mine$G"));
    assert!(own.contains("]9;9;$P"));
    // Warsha was started from a cmd in Warsha.
    assert_eq!(prompt(Some(&own)), own);
}
