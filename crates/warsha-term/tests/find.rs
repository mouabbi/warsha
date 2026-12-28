use proptest::prelude::*;
use warsha_term::engine::{Engine, Size};
use warsha_term::find::{Found, MOST};
use warsha_term::frame::Palette;
use warsha_term::select::Selected;

fn engine(cols: u16, rows: u16, output: &str) -> Engine {
    let palette = Palette {
        foreground: 0xffffff,
        background: 0,
        cursor: 0xffffff,
        ansi: [0; 16],
        keep_readable: false,
    };
    let size = Size {
        cols,
        rows,
        cell_width: 8,
        cell_height: 16,
    };
    let mut engine = Engine::new(size, 2000, palette);
    engine.feed(output.as_bytes());
    engine
}

fn at(place: usize, count: usize) -> Found {
    Found { place, count }
}

fn cells(row: u16, col: u16, cells: u16) -> Selected {
    Selected { row, col, cells }
}

#[test]
fn it_goes_from_the_newest_place_up_and_around() {
    let mut engine = engine(20, 2, "error 1\r\nfine\r\nerror 2\r\nfine\r\nerror 3");
    assert_eq!(engine.find("error"), at(1, 3));
    assert_eq!(engine.frame().selected, [cells(1, 0, 5)]);
    assert_eq!(engine.find_next(true), at(2, 3));
    let frame = engine.frame();
    assert_eq!(frame.selected, [cells(0, 0, 5)], "it scrolls there");
    assert_eq!(frame.found, [cells(0, 0, 5)]);
    assert_eq!(engine.find_next(true), at(3, 3));
    assert_eq!(engine.find_next(true), at(1, 3));
    assert_eq!(engine.find_next(false), at(3, 3));
    assert_eq!(engine.find_next(false), at(2, 3));
    assert_eq!(engine.selected_text().as_deref(), Some("error"));
}

#[test]
fn typing_on_keeps_the_place_when_it_still_fits() {
    let mut engine = engine(20, 5, "foot\r\nfool\r\nfog");
    assert_eq!(engine.find("fo"), at(1, 3));
    assert_eq!(engine.find_next(true), at(2, 3));
    assert_eq!(engine.find("foo"), at(1, 2));
    assert_eq!(engine.frame().selected, [cells(1, 0, 3)]);
    assert_eq!(engine.find("foot"), at(1, 1));
    assert_eq!(engine.find("foots"), at(0, 0));
    assert!(engine.frame().selected.is_empty());
    assert!(engine.frame().found.is_empty());
    assert_eq!(engine.find(""), at(0, 0));
}

#[test]
fn signs_mean_themselves_and_large_letters_count_when_typed() {
    let mut engine = engine(40, 3, "a.b (x|y) C:\\Work [1] ^$ \u{e9}t\u{e9} a-b axb");
    for text in [
        "a.b",
        "(x|y)",
        "c:\\work",
        "[1]",
        "^$",
        "\u{e9}t\u{e9}",
        "a-b",
    ] {
        assert_eq!(engine.find(text), at(1, 1), "{text}");
    }
    assert_eq!(engine.find("C:\\WORK"), at(0, 0));
    for sign in (' '..='~').filter(char::is_ascii_punctuation) {
        let mut engine = self::engine(20, 3, &format!("a{sign}b"));
        assert_eq!(engine.find(&format!("a{sign}b")), at(1, 1), "{sign}");
        assert_eq!(engine.find(&sign.to_string()), at(1, 1), "{sign}");
    }
}

#[test]
fn wide_letters_at_the_edges_do_not_lead_it_around() {
    let mut engine = engine(5, 2, &"漢".repeat(6));
    assert_eq!(engine.find("漢"), at(1, 6));
    engine.scroll(1);
    // The empty cell before a letter that did not fit belongs to it.
    let row = |row| [cells(row, 0, 2), cells(row, 2, 2), cells(row, 4, 1)];
    assert_eq!(engine.frame().found, [row(0), row(1)].concat());
    let mut engine = self::engine(20, 3, "漢");
    assert_eq!(engine.find("漢"), at(1, 1));
}

#[test]
fn letters_of_other_languages_are_found_in_both_sizes() {
    let greek = "\u{39f}\u{394}\u{39f}\u{3a3} \u{3bf}\u{3b4}\u{3bf}\u{3c2}";
    let mut engine = engine(20, 3, greek);
    assert_eq!(engine.find("\u{3bf}\u{3b4}\u{3bf}\u{3c2}"), at(1, 2));
    let mut engine = self::engine(20, 3, "10 \u{3bc}s \u{c9}T\u{c9} stra\u{df}e");
    for text in ["\u{b5}s", "\u{e9}t\u{e9}", "stra\u{df}e"] {
        assert_eq!(engine.find(text), at(1, 1), "{text}");
    }
}

#[test]
fn half_a_wide_letter_is_an_empty_cell() {
    let mut engine = engine(20, 3, "ab漢c\x1b[3G\x1b[P");
    assert_eq!(engine.find("abc"), at(0, 0));
    assert_eq!(engine.find("ab c"), at(1, 1));
}

#[test]
fn places_do_not_lie_over_each_other() {
    let mut engine = engine(20, 3, "----  ---");
    assert_eq!(engine.find("--"), at(1, 3));
}

#[test]
fn a_very_long_text_is_not_searched() {
    let mut engine = engine(20, 3, &"a".repeat(1200));
    assert_eq!(engine.find(&"a".repeat(1100)), at(0, 0));
    assert_eq!(engine.find(&"a".repeat(900)), at(1, 1));
}

#[test]
fn it_finds_text_over_the_end_of_a_row() {
    let mut engine = engine(10, 3, "12345678 needle 90");
    assert_eq!(engine.find("needle"), at(1, 1));
    assert_eq!(engine.frame().found, [cells(0, 9, 1), cells(1, 0, 5)]);
    // Also when it begins above the picture.
    engine.feed(b"\r\n\r\n");
    engine.scroll_to_end();
    assert_eq!(engine.frame().found, [cells(0, 0, 5)]);
}

#[test]
fn it_ends_with_the_place_selected() {
    let mut engine = engine(20, 3, "one two one");
    engine.find("one");
    engine.end_find();
    let frame = engine.frame();
    assert!(frame.found.is_empty());
    assert_eq!(frame.selected, [cells(0, 8, 3)]);
}

#[test]
fn many_places_are_counted_to_a_limit() {
    let mut engine = engine(20, 3, &"x x x\r\n".repeat(600));
    assert_eq!(engine.find("x"), at(1, MOST));
}

/// From a random test: a search that never ended.
#[test]
fn it_always_ends() {
    let mut engine = engine(12, 4, "");
    for (step, text) in [
        (0, "abab\u{1b}[4C\r\naab"),
        (0, "\tab\r\n漢a\t\r\naa\ta漢"),
        (2, "\u{1b}[2;4r\r\nab\u{1b}[3;4raaຄ\r\nab\r\n漢"),
        (3, "ab\u{1b}[A\r\n漢િ漢"),
        (0, "漢aab\t𞸻\t漢UL漢\r\nab"),
        (0, "ab\u{1b}[0A\u{1b}[9X\t漢"),
        (4, "\u{1b}[2;4r\r\n\tab漢\r\nab\r\n"),
        (4, "ab\u{1b}[3;4rab\u{1b}[6Aa\u{1b}[1Pab\t\u{1b}[Haab\r\n"),
        (3, "漢\r\n\r\n\u{1b}[2;4r漢ab\u{1b}[2;4r\r\naab\t\u{1b}[X"),
        (3, "\r\n\r\n\r\n\u{1b}[2;4r\t\\'"),
        (0, "aa\u{1b}[7X\t\u{1b}[@\u{1b}[S\u{1b}[0K\u{1b}[3;4ry"),
        (
            1,
            "\u{1b}[2A{漢\u{1b}[4D\u{1b}[5Ma\u{1b}[2;4raa\u{1b}[P\r\n",
        ),
        (0, "\u{1b}[3;4r漢漢\r\na\u{1b}[2;4r漢漢漢/aba"),
        (2, "\t\u{1b}[Xabab\r\na\u{1b}[Lᝧ\u{1b}[2;4r\t\u{1b}[6P"),
        (0, ""),
        (4, "\ta"),
        (1, ""),
        (0, "\t\t\u{1b}[3;4rababaab漢\r\n\u{1b}[2;4r\u{1b}[9X\t"),
        (1, "\t:a\t\u{1b}[3X\r\n\r\n漢ea"),
        (0, "\r\ng\r\n\u{1b}[2;4r4漢"),
        (1, "abababab\"漢\u{1b}[X\r\n\\\t"),
        (3, "漢\u{1b}[8J\t\u{1b}[Pa\t\tab漢"),
    ] {
        run(&mut engine, step, text);
        engine.frame();
    }
}

fn run(engine: &mut Engine, step: u8, text: &str) {
    match step {
        0 | 1 => {
            engine.feed(text.as_bytes());
        }
        2 => {
            engine.find(text);
        }
        3 => {
            engine.find_next(text.len() % 2 == 0);
        }
        _ => engine.scroll(text.len() as i32 - 5),
    }
}

proptest! {
    #[test]
    fn no_output_and_no_text_can_break_it(
        steps in proptest::collection::vec(
            (0..5u8, "(\\PC|a|漢|ab|\r\n|\t|\x1b\\[[0-9]?[ABCDHJKLMPSTX@]|\x1b\\[[23];4r){0,12}"),
            1..30,
        )
    ) {
        let mut engine = engine(12, 4, "");
        for (step, text) in steps {
            run(&mut engine, step, &text);
            for place in engine.frame().found {
                prop_assert!(place.row < 4 && place.col + place.cells <= 12);
            }
        }
    }
}
