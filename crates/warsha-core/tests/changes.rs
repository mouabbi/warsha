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
    assert_eq!(shown_line("let \u{3164} = 1"), "let \u{fffd} = 1");
    assert_eq!(shown_line("a\u{e0061}\u{fe01}"), "a\u{fffd}\u{fffd}");
    assert_eq!(shown_line("a\u{200d}b\u{fe0f}"), "a\u{fffd}b\u{fffd}");
    assert_eq!(shown_line("a1\u{fe0f}"), "a1\u{fffd}");
    // Many of them in a row could be a whole hidden text.
    let count = |text| shown_line(text).matches('\u{fffd}').count();
    assert_eq!(count("\"\u{fe0f}\u{200d}\u{200c}\u{200d}\""), 3);
    assert_eq!(count("é\u{200d}\u{200c}\u{200d}\u{fe0f}"), 3);
}

#[test]
fn signs_that_a_language_or_a_picture_needs_stay() {
    for text in [
        "می\u{200c}خواهم",
        "👩\u{200d}💻",
        "❤\u{fe0f}",
        "1\u{fe0f}\u{20e3}",
        "ℹ\u{fe0f}",
        "❤\u{fe0f}\u{200d}🔥",
    ] {
        assert_eq!(shown_line(text), text);
    }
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

#[test]
fn no_sign_that_unicode_ignores_is_hidden_after_a_letter() {
    // Default_Ignorable_Code_Point in DerivedCoreProperties.txt.
    let ranges = [
        '\u{ad}'..='\u{ad}',
        '\u{34f}'..='\u{34f}',
        '\u{61c}'..='\u{61c}',
        '\u{115f}'..='\u{1160}',
        '\u{17b4}'..='\u{17b5}',
        '\u{180b}'..='\u{180f}',
        '\u{200b}'..='\u{200f}',
        '\u{202a}'..='\u{202e}',
        '\u{2060}'..='\u{206f}',
        '\u{3164}'..='\u{3164}',
        '\u{fe00}'..='\u{fe0f}',
        '\u{feff}'..='\u{feff}',
        '\u{ffa0}'..='\u{ffa0}',
        '\u{fff0}'..='\u{fff8}',
        '\u{1bca0}'..='\u{1bca3}',
        '\u{1d173}'..='\u{1d17a}',
        '\u{e0000}'..='\u{e0fff}',
    ];
    for c in ranges.into_iter().flatten() {
        assert_eq!(shown_line(&format!("a{c}")), "a\u{fffd}", "{c:?}");
    }
}
