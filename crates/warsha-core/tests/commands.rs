//! The list of actions, and the search in it.

use std::collections::HashSet;

use warsha_core::commands::{Command, search};

#[test]
fn each_command_has_its_own_name_and_keys() {
    let names: HashSet<_> = Command::ALL.iter().map(|c| c.title()).collect();
    let keys: Vec<_> = Command::ALL
        .iter()
        .flat_map(|c| c.more_keys().iter().copied().chain([c.keys()]))
        .collect();
    let different: HashSet<_> = keys.iter().collect();
    assert_eq!(names.len(), Command::ALL.len());
    assert_eq!(different.len(), keys.len());
}

#[test]
fn no_shortcut_takes_keys_that_the_shell_or_windows_needs() {
    for command in Command::ALL {
        let keys = command.keys();
        let parts: Vec<_> = keys.split('-').collect();
        let (key, mods) = parts.split_last().unwrap();
        // SPEC.md, section 5.8. Ctrl with 2 to 8 are characters, but 0 is none.
        let is_letter =
            key.len() == 1 && *key != "0" && key.chars().all(|c| c.is_ascii_alphanumeric());
        assert!(!is_letter || mods.contains(&"shift"), "{keys}");
        assert!(!is_letter || mods.contains(&"ctrl"), "{keys}");
        assert!(!(mods.contains(&"ctrl") && mods.contains(&"alt")), "{keys}");
        assert!(
            !(mods.contains(&"shift") && mods.contains(&"alt")),
            "{keys}"
        );
        // Alone, only the key that fills the window in other Windows programs too.
        assert!(!mods.is_empty() || keys == "f11", "{keys}");
    }
}

#[test]
fn keys_are_shown_as_people_write_them() {
    assert_eq!(Command::NewWorkspace.shown_keys(), "Ctrl+Shift+T");
    assert_eq!(Command::ZoomTerminal.shown_keys(), "Ctrl+Shift+Enter");
    assert_eq!(Command::FocusLeft.shown_keys(), "Alt+Left");
    assert_eq!(Command::Settings.shown_keys(), "Ctrl+,");
    assert_eq!(Command::FocusMode.shown_keys(), "F11");
    assert_eq!(Command::LargerText.shown_keys(), "Ctrl+=");
    assert_eq!(Command::SmallerText.shown_keys(), "Ctrl+-");
}

#[test]
fn every_typed_word_must_fit() {
    let texts = ["Split right", "Split below", "Theme: Nord"];
    assert_eq!(search("", &texts), [0, 1, 2]);
    assert_eq!(search("  ", &texts), [0, 1, 2]);
    assert_eq!(search("SPLIT", &texts), [0, 1]);
    assert_eq!(search("bel spl", &texts), [1]);
    assert_eq!(search("nord", &texts), [2]);
    assert!(search("split nord", &texts).is_empty());
}

#[test]
fn the_start_of_a_word_comes_first() {
    let texts = ["Unsplit", "Show split", "Split", "split again"];
    assert_eq!(search("split", &texts), [2, 3, 1, 0]);
}

#[test]
fn other_languages_are_found_too() {
    let texts = ["مشروع ورشة", "ÉTÉ à Paris", "漢字"];
    assert_eq!(search("ورشة", &texts), [0]);
    assert_eq!(search("été", &texts), [1]);
    assert_eq!(search("字", &texts), [2]);
}
