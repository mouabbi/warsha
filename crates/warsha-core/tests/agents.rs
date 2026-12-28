use std::path::{Path, PathBuf};

use warsha_core::agents::{AGENTS, folders};

#[test]
fn an_agent_is_found_in_the_first_folder_that_has_it() {
    let claude = &AGENTS[0];
    let places = [PathBuf::from("/a"), PathBuf::from("/b")];
    let find =
        |files: &[&str]| claude.find(&places, |file| files.iter().any(|f| file == Path::new(f)));
    assert_eq!(find(&[]), None);
    assert_eq!(find(&["/b/claude.exe"]), Some("/b/claude.exe".into()));
    assert_eq!(
        find(&["/b/claude.exe", "/a/claude.cmd"]),
        Some("/a/claude.cmd".into())
    );
    assert_eq!(
        find(&["/a/claude.cmd", "/a/claude.exe"]),
        Some("/a/claude.exe".into())
    );
    // Not something that only has a similar name, or that PowerShell can refuse.
    assert_eq!(
        find(&["/a/claude", "/a/claude.ps1", "/a/claude.exe.bak"]),
        None
    );
}

#[test]
fn folders_that_depend_on_the_place_are_left_out() {
    let root = if cfg!(windows) { r"C:\" } else { "/" };
    let home = Path::new(root).join("me");
    let bin = Path::new(root).join("bin");
    let path = [
        PathBuf::from("."),
        PathBuf::from("bin"),
        PathBuf::new(),
        bin.clone(),
    ];
    let found = folders(path.into_iter(), Some(&home));
    assert_eq!(found[0], bin);
    assert!(found.iter().all(|folder| folder.is_absolute()));
    assert!(found[1..].iter().all(|folder| folder.starts_with(&home)));
    assert_eq!(folders(std::iter::empty(), None), Vec::<PathBuf>::new());
}
