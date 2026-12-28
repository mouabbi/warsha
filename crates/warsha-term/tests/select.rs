use proptest::prelude::*;
use warsha_term::engine::{Engine, Size};
use warsha_term::frame::Palette;
use warsha_term::select::{By, Selected};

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
    let mut engine = Engine::new(size, 100, palette);
    engine.feed(output.as_bytes());
    engine
}

fn text(engine: &mut Engine, by: By, from: (f32, i32), to: (f32, i32)) -> String {
    engine.select(by, from.0, from.1);
    engine.select_to(to.0, to.1);
    engine.selected_text().unwrap_or_default()
}

#[test]
fn a_long_command_comes_back_as_one_line() {
    let command: String = ('a'..='z').cycle().take(300).collect();
    let mut engine = engine(80, 10, &format!("$ {command}\r\n$ "));
    assert_eq!(text(&mut engine, By::Letter, (2.0, 0), (80.0, 3)), command);
    let line = text(&mut engine, By::Line, (5.0, 1), (5.0, 1));
    assert_eq!(line, format!("$ {command}"));
}

#[test]
fn letters_are_taken_from_the_middle_of_a_cell() {
    let mut engine = engine(20, 3, "hello world\r\nsecond   \r\nthird");
    assert_eq!(text(&mut engine, By::Letter, (0.0, 0), (5.0, 0)), "hello");
    assert_eq!(text(&mut engine, By::Letter, (0.6, 0), (4.4, 0)), "ell");
    // Backwards too.
    assert_eq!(text(&mut engine, By::Letter, (5.0, 0), (0.0, 0)), "hello");
    // Empty ends of lines are not copied.
    let all = "world\nsecond\nthird";
    assert_eq!(text(&mut engine, By::Letter, (6.0, 0), (20.0, 2)), all);
    // Beside the picture, it goes to the start or the end.
    assert_eq!(text(&mut engine, By::Letter, (6.0, 0), (3.0, 9)), all);
    // Spaces before more text belong to it.
    assert_eq!(text(&mut engine, By::Letter, (0.0, 0), (6.0, 0)), "hello ");
    // A click selects nothing, but the next one can go on from there.
    engine.select(By::Letter, 3.2, 0);
    assert_eq!(engine.selected_text(), None);
    assert!(engine.frame().selected.is_empty());
    assert!(!engine.has_selection());
    assert!(engine.select_to(5.0, 0));
    assert_eq!(engine.selected_text().as_deref(), Some("lo"));
    engine.unselect();
    assert!(!engine.select_to(5.0, 0));
}

#[test]
fn a_double_click_takes_paths_and_addresses() {
    let mut engine = engine(60, 3, "see C:\\work\\main.rs:12 (https://a.b/c?d=1)");
    let mut word = |x| text(&mut engine, By::Word, (x, 0), (x, 0));
    assert_eq!(word(6.0), "C:\\work\\main.rs:12");
    assert_eq!(word(30.0), "https://a.b/c?d=1");
    assert_eq!(word(23.0), "(");
}

#[test]
fn a_block_takes_the_same_columns_of_each_row() {
    let mut engine = engine(20, 3, "one   1\r\ntwo   2\r\nthree 3");
    assert_eq!(text(&mut engine, By::Block, (6.0, 0), (7.0, 2)), "1\n2\n3");
    let cell = |row| Selected {
        row,
        col: 6,
        cells: 1,
    };
    assert_eq!(engine.frame().selected, [cell(0), cell(1), cell(2)]);
}

#[test]
fn wide_letters_and_accents_are_copied_once() {
    let mut engine = engine(20, 2, "漢字 e\u{301} مرحبا");
    let all = text(&mut engine, By::Letter, (0.0, 0), (20.0, 0));
    assert_eq!(all, "漢字 e\u{301} مرحبا");
    // Also from the second half of a wide letter.
    assert_eq!(text(&mut engine, By::Letter, (3.0, 0), (4.0, 0)), "字");
    // And up to its first half.
    assert_eq!(text(&mut engine, By::Letter, (0.0, 0), (1.0, 0)), "漢");
}

#[test]
fn the_selection_stays_with_its_text() {
    let mut engine = engine(20, 2, "first\r\nsecond");
    assert_eq!(text(&mut engine, By::Letter, (0.0, 0), (5.0, 0)), "first");
    engine.feed(b"\r\nthird");
    assert_eq!(engine.selected_text().as_deref(), Some("first"));
    assert!(engine.frame().selected.is_empty(), "it is scrolled away");
    engine.scroll(1);
    let selected = Selected {
        row: 0,
        col: 0,
        cells: 5,
    };
    assert_eq!(engine.frame().selected, [selected]);
    engine.unselect();
    assert_eq!(engine.selected_text(), None);
}

proptest! {
    #[test]
    fn no_output_and_no_mouse_can_break_it(
        steps in proptest::collection::vec(
            (0..8u8, -3.0..25.0f32, -3..8i32, "(\\PC|漢|\r\n|\t|\x1b\\[[0-9]?[ABCDHJKLMPSTX@]|\x1b\\[[23];4r){0,12}"),
            1..40,
        )
    ) {
        let mut engine = engine(20, 5, "");
        for (step, x, row, output) in steps {
            match step {
                0 => engine.select(By::Letter, x, row),
                1 => engine.select(By::Word, x, row),
                2 => engine.select(By::Line, x, row),
                3 => engine.select(By::Block, x, row),
                4 => {
                    engine.select_to(x, row);
                }
                5 => engine.scroll(row),
                6 => {
                    let cols = (x.abs() as u16).max(2);
                    engine.resize(Size { cols, rows: row.unsigned_abs() as u16 + 1, cell_width: 8, cell_height: 16 });
                }
                _ => {
                    engine.feed(output.as_bytes());
                }
            }
            let _ = engine.selected_text();
            let size = engine.size();
            for selected in engine.frame().selected {
                prop_assert!(selected.row < size.rows);
                prop_assert!(selected.col + selected.cells <= size.cols);
            }
        }
    }
}
