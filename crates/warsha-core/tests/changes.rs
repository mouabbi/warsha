use warsha_core::changes::{name_and_folder, shown_line};

#[test]
fn lines_are_shown_as_they_are() {
    assert_eq!(shown_line("let a = 1;\r"), "let a = 1;");
    assert_eq!(shown_line("\tif\ta"), "    if  a");
    assert_eq!(shown_line("مرحبا é 漢"), "مرحبا é 漢");
}

#[test]
fn a_line_cannot_hide_something() {
    // CVE-2021-42574: the text after such a sign is drawn in another order.
    assert_eq!(shown_line("a\u{202e}b\u{2066}c"), "a\u{fffd}b\u{fffd}c");
    assert_eq!(shown_line("a\u{200b}\u{1b}[31m"), "a\u{fffd}\u{fffd}[31m");
}

#[test]
fn a_long_line_is_cut() {
    let shown = shown_line(&"é".repeat(5000));
    assert_eq!(shown.chars().count(), 2001);
    assert!(shown.ends_with('…'));
}

#[test]
fn a_path_has_a_name_and_a_folder() {
    let parts = |path| {
        let (name, folder) = name_and_folder(path);
        format!("{name}|{folder}")
    };
    assert_eq!(parts("src/git/diff.rs"), "diff.rs|src/git");
    assert_eq!(parts("a.txt"), "a.txt|");
    assert_eq!(parts("other/inner/"), "inner/|other");
    assert_eq!(parts(""), "|");
}
