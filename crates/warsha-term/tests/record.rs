//! The record must be useful, and must never hold private text.

use warsha_term::engine::{Engine, Size};
use warsha_term::frame::Palette;
use warsha_term::record::note;

fn notes(output: &str) -> Vec<String> {
    let size = Size {
        cols: 80,
        rows: 24,
        cell_width: 8,
        cell_height: 16,
    };
    let palette = Palette {
        foreground: 0,
        background: 0xffffff,
        cursor: 0,
        ansi: [0; 16],
        keep_readable: false,
    };
    let happened = Engine::new(size, 0, palette).feed(output.as_bytes());
    happened.iter().filter_map(note).collect()
}

#[test]
fn reports_are_noted_without_their_text() {
    let output = "\x1b]7;file://secrethost/home/secret\x07\x1b]0;✳ secret task\x07\x1b]0;~/secret\x07\
        \x1b]777;notify;secret;secret words\x07\x1b]9;4;1;40\x07\x1b]133;D;1\x07\x07\
        \x1b]7501;?\x1b\\\x1b]7501;state=working:id=secret:app=secret:title=c2VjcmV0\x1b\\";
    let notes = notes(output);
    assert_eq!(
        notes,
        [
            "folder <12> with host",
            "notification title=<6> body=<12>",
            "progress Set(40)",
            "prompt CommandEnd { exit: Some(1) }",
            "support query, answered",
            "program Working { progress: None } id=<6> app=<6> title=<6> message=-",
            "title <13> sign=✳",
            "title <8>",
            "bell",
        ]
    );
    assert!(!notes.concat().contains("secret"));
}

#[test]
fn numbers_and_signs_cannot_carry_anything() {
    let output =
        "\x1b]133;D;739184\x07\x1b]133;D;-7\x07\x1b]0;\u{202e}x\x07\x1b]0;$x\x07\x1b]0;⠋ x\x07";
    assert_eq!(
        notes(output),
        [
            "prompt CommandEnd { exit: other }",
            "prompt CommandEnd { exit: other }",
            "title <2>",
            "title <2>",
            "title <3> sign=⠋",
        ]
    );
}
