use std::sync::Arc;

use proptest::prelude::*;
use warsha_term::engine::{Engine, Happened, Size};
use warsha_term::frame::{Block, Cursor, CursorKind, Frame, Palette, Row, Run, Style, Underline};
use warsha_term::keys::{Mode, Mods};
use warsha_term::status::{Progress, SUPPORT_REPLY, StatusEvent};

const FRONT: u32 = 0xeeeeee;
const BACK: u32 = 0x101010;

fn palette() -> Palette {
    Palette {
        foreground: FRONT,
        background: BACK,
        cursor: 0xff8800,
        ansi: std::array::from_fn(|n| n as u32 * 0x111111),
        keep_readable: false,
    }
}

fn size(cols: u16, rows: u16) -> Size {
    Size {
        cols,
        rows,
        cell_width: 8,
        cell_height: 16,
    }
}

fn engine(cols: u16, rows: u16) -> Engine {
    Engine::new(size(cols, rows), 100, palette())
}

fn shown(output: &str) -> Frame {
    let mut engine = engine(20, 3);
    engine.feed(output.as_bytes());
    engine.frame()
}

fn first(output: &str) -> Row {
    Row::clone(&shown(output).rows[0])
}

fn plain() -> Style {
    Style {
        color: FRONT,
        bold: false,
        italic: false,
        strikeout: false,
        underline: Underline::None,
        underline_color: FRONT,
    }
}

fn run(col: u16, cells: u16, text: &str, style: Style) -> Run {
    Run {
        col,
        cells,
        text: text.into(),
        style,
    }
}

fn text(frame: &Frame) -> Vec<String> {
    let line = |row: &Arc<Row>| {
        row.runs.iter().fold(String::new(), |line, run| {
            let gap = usize::from(run.col).saturating_sub(line.chars().count());
            line + &" ".repeat(gap) + &run.text
        })
    };
    frame.rows.iter().map(line).collect()
}

#[test]
fn text_is_cut_into_runs_that_stay_in_their_cells() {
    assert_eq!(
        first("ls -la  x").runs,
        [run(0, 6, "ls -la", plain()), run(8, 1, "x", plain())]
    );
    let row = first("aé─漢b👍c");
    let expected = [
        (0, 1, "a"),
        (1, 1, "é"),
        (2, 1, "─"),
        (3, 2, "漢"),
        (5, 1, "b"),
        (6, 2, "👍"),
        (8, 1, "c"),
    ];
    assert_eq!(
        row.runs,
        expected.map(|(col, cells, text)| run(col, cells, text, plain()))
    );
    // A letter with a mark is one run.
    assert_eq!(first("ae\u{301}b").runs[1], run(1, 1, "e\u{301}", plain()));
    assert_eq!(first(""), Row::default());
}

#[test]
fn a_character_can_come_in_two_pieces() {
    let bytes = "éa─b👍c".as_bytes();
    for cut in 0..=bytes.len() {
        let mut engine = engine(20, 3);
        engine.feed(&bytes[..cut]);
        engine.feed(&bytes[cut..]);
        assert_eq!(engine.frame(), shown("éa─b👍c"), "cut at {cut}");
    }
    let mut engine = engine(20, 3);
    for piece in [&b"\xe2"[..], b"a\xc3", b"\xc3", b"\xa9b"] {
        engine.feed(piece);
    }
    assert_eq!(text(&engine.frame())[0], "\u{fffd}a\u{fffd}éb");
}

#[test]
fn half_a_wide_character_keeps_to_its_cell() {
    let row = first("漢ab\x1b[1;2H\x1b[P");
    let expected = [(0, 1, "漢"), (1, 2, "ab")];
    assert_eq!(
        row.runs,
        expected.map(|(col, cells, text)| run(col, cells, text, plain()))
    );
}

#[test]
fn the_other_half_alone_does_not_end_the_app() {
    let frame = shown("漢a\x1b[1;1H\x1b[P\x1b[1;1H");
    assert_eq!(
        frame.cursor.map(|cursor| (cursor.col, cursor.cells)),
        Some((0, 1))
    );
    assert_eq!(frame.rows[0].runs, [run(1, 1, "a", plain())]);
}

#[test]
fn colors_and_styles_are_read() {
    let of = |codes: &str| first(&format!("\x1b[{codes}mx")).runs[0].style;
    assert_eq!(of("31").color, 0x111111);
    assert_eq!(of("91").color, 0x999999);
    assert_eq!(of("38;5;16").color, 0x000000);
    assert_eq!(of("38;5;110").color, 0x87afd7);
    assert_eq!(of("38;5;255").color, 0xeeeeee);
    assert_eq!(of("38;2;1;2;3").color, 0x010203);
    assert_eq!(of("2").color, 0xa4a4a4, "dim is nearer to the background");
    assert_eq!(of("2;38;2;3;30;255").color, 0x0719af);
    // On a light background, weaker means lighter.
    assert_eq!(of("2;38;2;0;0;0;48;2;255;255;255").color, 0x555555);
    let style = of("1;3;9");
    assert!(style.bold && style.italic && style.strikeout);
    let lines = ["4", "4:2", "4:3", "4:4", "4:5"].map(|code| of(code).underline);
    assert_eq!(
        lines,
        [
            Underline::Single,
            Underline::Double,
            Underline::Curly,
            Underline::Dotted,
            Underline::Dashed
        ]
    );
    assert_eq!(of("4;58;2;1;2;3").underline_color, 0x010203);

    let row = first("\x1b[41m  \x1b[0m \x1b[7mx\x1b[27m");
    assert_eq!(
        row.blocks,
        [
            Block {
                col: 0,
                cells: 2,
                color: 0x111111
            },
            Block {
                col: 3,
                cells: 1,
                color: FRONT
            }
        ]
    );
    assert_eq!(
        row.runs,
        [run(
            3,
            1,
            "x",
            Style {
                color: BACK,
                underline_color: BACK,
                ..plain()
            }
        )]
    );
    assert_eq!(first("\x1b[8msecret").runs, []);
    assert_eq!(
        first("\x1b[4m  ").runs[0].text,
        "  ",
        "a line under spaces is drawn"
    );
    let line = Style {
        underline: Underline::Single,
        ..plain()
    };
    let words = [run(0, 4, "link", line), run(5, 4, "text", plain())];
    assert_eq!(
        first("\x1b[4mlink\x1b[m text").runs,
        words,
        "the line ends with the word"
    );
    // A wide character has its colour under both halves.
    assert_eq!(
        first("\x1b[41m漢").blocks,
        [Block {
            col: 0,
            cells: 2,
            color: 0x111111
        }]
    );
}

#[test]
fn a_program_can_replace_and_ask_for_colors() {
    let mut engine = engine(20, 3);
    engine.feed(b"\x1b[31mred");
    assert_eq!(engine.frame().rows[0].runs[0].style.color, 0x111111);
    engine.feed(b"\x1b]4;1;#abcdef\x07\x1b]11;#222222\x07");
    let frame = engine.frame();
    assert_eq!(
        (frame.rows[0].runs[0].style.color, frame.background),
        (0xabcdef, 0x222222)
    );
    assert_eq!(frame.rows[0].blocks, []);
    let reply = engine.feed(b"\x1b]11;?\x07");
    assert_eq!(
        reply,
        [Happened::Reply(b"\x1b]11;rgb:2222/2222/2222\x07".to_vec())]
    );
    engine.feed(b"\x1b]104\x07\x1b]111\x07");
    assert_eq!(engine.frame().rows[0].runs[0].style.color, 0x111111);
}

#[test]
fn the_history_does_not_belong_to_the_program() {
    let mut engine = engine(20, 2);
    engine.feed(b"1\r\n2\r\n3\x1b[?1000h");
    assert!(engine.wants_mouse(Mods::default()));
    engine.scroll(1);
    assert!(!engine.wants_mouse(Mods::default()));
}

#[test]
fn the_user_chooses_the_cursor_until_a_program_does() {
    let mut engine = engine(20, 3);
    let kind = |engine: &mut Engine| engine.frame().cursor.map(|cursor| cursor.kind);
    engine.feed(b"\x1b]0;mine\x07text");
    engine.set_cursor(CursorKind::Beam);
    assert_eq!(kind(&mut engine), Some(CursorKind::Beam));
    assert!(engine.feed(b"more").is_empty(), "no news from the program");
    engine.feed(b"\x1b[4 q");
    engine.set_cursor(CursorKind::Block);
    assert_eq!(kind(&mut engine), Some(CursorKind::Underline));
    engine.feed(b"\x1b[0 q");
    assert_eq!(kind(&mut engine), Some(CursorKind::Block));
    // Many programs end with this. It says nothing about the shape.
    let answer = engine.feed(b"\x1b[?12h\x1b[?12l\x1b[?12$p");
    assert_eq!(answer, [Happened::Reply(b"\x1b[?12;2$y".to_vec())]);
    engine.set_cursor(CursorKind::Beam);
    assert_eq!(kind(&mut engine), Some(CursorKind::Beam));
}

#[test]
fn the_cursor_is_where_text_goes_on() {
    let cursor = |output: &str| shown(output).cursor;
    let at = |kind, row, col| {
        Some(Cursor {
            kind,
            row,
            col,
            cells: 1,
            color: 0xff8800,
        })
    };
    assert_eq!(cursor("ab\r\nc"), at(CursorKind::Block, 1, 1));
    assert_eq!(cursor("ab\x1b[5 q"), at(CursorKind::Beam, 0, 2));
    assert_eq!(cursor("ab\x1b[4 q"), at(CursorKind::Underline, 0, 2));
    assert_eq!(cursor("ab\x1b[?25l"), at(CursorKind::Hidden, 0, 2));
    assert_eq!(
        cursor("漢\x1b[1;2H").map(|cursor| (cursor.col, cursor.cells)),
        Some((0, 2))
    );
}

#[test]
fn history_scrolls_and_comes_back() {
    let mut engine = engine(20, 3);
    let lines: String = (1..=10).map(|n| format!("\r\n{n}")).collect();
    engine.feed(lines.as_bytes());
    assert_eq!(text(&engine.frame()), ["8", "9", "10"]);
    engine.scroll(2);
    let frame = engine.frame();
    assert_eq!(text(&frame), ["6", "7", "8"]);
    assert_eq!(frame.cursor, None, "it is below the picture");
    engine.feed(b"\r\n11");
    assert_eq!(
        text(&engine.frame()),
        ["6", "7", "8"],
        "new output does not move what is read"
    );
    engine.scroll(1000);
    assert_eq!(text(&engine.frame())[1], "1");
    engine.scroll_to_end();
    assert_eq!(text(&engine.frame()), ["9", "10", "11"]);
}

/// The screen has 5 lines and the history 4. Lines of a region that scroll away from below the
/// top do not go into the history.
#[test]
fn a_region_that_scrolls_does_not_move_the_history_too_far() {
    let mut engine = engine(20, 5);
    let lines: String = (1..=8).map(|n| format!("L{n}\r\n")).collect();
    engine.feed(lines.as_bytes());
    engine.scroll(5);
    for _ in 0..500 {
        engine.feed(b"\x1b[2;1H\x1b[2M");
        assert_eq!(text(&engine.frame()), ["L1", "L2", "L3", "L4", "L5"]);
    }
    engine.scroll(-1);
    for _ in 0..500 {
        engine.feed(b"\x1b[2;1H\x1b[3M");
        engine.frame();
    }
    engine.scroll_to_end();
    assert_eq!(text(&engine.frame()), ["L5", "", "", "", ""]);
}

#[test]
fn a_little_output_stays_little() {
    // One mark on one letter, 30 million times.
    let mut engine = engine(20, 3);
    let start = std::time::Instant::now();
    engine.feed(format!("e\u{301}{}", "\x1b[65535b".repeat(500)).as_bytes());
    let frame = engine.frame();
    assert_eq!(frame.rows[0].runs[0].text.chars().count(), 17);
    engine.feed(format!("\r\n{}", "e\u{301}\u{301}\r".repeat(100)).as_bytes());
    engine.feed(format!("a{}", "\x1b[65535b".repeat(500)).as_bytes());
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
    // Text after it still comes, and a line across the screen too.
    engine.feed(b"\x1b[2J\x1b[H-\x1b[19bend");
    assert_eq!(text(&engine.frame())[..2], ["-".repeat(20), "end".into()]);

    let long = "t".repeat(3000);
    let title = engine.feed(format!("\x1b]0;{long}\x07").as_bytes());
    assert_eq!(title, [Happened::Title(Some("t".repeat(512)))]);
    // A sequence over the limit is not kept, and what follows is.
    engine.feed(b"\x1b[2J\x1b[H\x1b]0;");
    for _ in 0..100 {
        assert_eq!(engine.feed(&[b'x'; 10_000]), []);
    }
    let after = engine.feed(b"xyz\x07after");
    assert!(after.len() <= 1, "{}", after.len());
    assert_eq!(text(&engine.frame())[0], "after");
}

#[test]
fn colors_are_answered_as_they_were_when_asked() {
    let mut engine = engine(20, 3);
    let reply = engine.feed(b"\x1b]11;?\x07\x1b]11;#ff0000\x07\x1b]11;?\x07");
    let answer = |color: &str| Happened::Reply(format!("\x1b]11;rgb:{color}\x07").into());
    assert_eq!(reply, [answer("1010/1010/1010"), answer("ffff/0000/0000")]);
    engine.resize(Size {
        cols: 1000,
        rows: 500,
        cell_width: 80,
        cell_height: 160,
    });
    assert_eq!(
        engine.feed(b"\x1b[14t"),
        [Happened::Reply(b"\x1b[4;80000;80000t".to_vec())]
    );
}

#[test]
fn answers_come_in_the_right_order() {
    let mut engine = engine(20, 3);
    let happened = engine.feed(
        b"\x1b]7501;?\x1b\\\x1b[c\x07\x1b]0;title\x07\x1b]9;4;3\x07ab\x1b[6n\x1b[18t\x1b[14t",
    );
    assert_eq!(
        happened[0],
        Happened::Reply(SUPPORT_REPLY.to_vec()),
        "before the engine says what it is"
    );
    assert_eq!(
        happened[1],
        Happened::Status(StatusEvent::Progress(Progress::Indeterminate))
    );
    let Happened::Reply(attributes) = &happened[2] else {
        panic!("{happened:?}")
    };
    assert!(attributes.starts_with(b"\x1b[?"));
    let reply = |text: &str| Happened::Reply(text.into());
    let rest = [
        Happened::Bell,
        Happened::Title(Some("title".into())),
        reply("\x1b[1;3R"),
        reply("\x1b[8;3;20t"),
        reply("\x1b[4;48;160t"),
    ];
    assert_eq!(happened[3..], rest);
}

#[test]
fn a_program_cannot_use_the_clipboard() {
    let mut engine = engine(20, 3);
    assert_eq!(engine.feed(b"\x1b]52;c;aGk=\x07\x1b]52;c;?\x07"), []);
}

#[test]
fn a_picture_can_be_held_back() {
    let mut engine = engine(20, 3);
    engine.feed(b"a");
    assert_eq!(engine.held_until(), None);
    engine.feed(b"\x1b[?2026hb");
    assert!(engine.held_until().is_some());
    assert_eq!(text(&engine.frame())[0], "a");
    engine.feed(b"c\x1b[?2026l");
    assert_eq!(
        (engine.held_until(), text(&engine.frame())[0].as_str()),
        (None, "abc")
    );
    // The program died in the middle.
    engine.feed(b"\x1b[?2026hd\x1b[6n");
    assert_eq!(engine.show_held(), [Happened::Reply(b"\x1b[1;5R".to_vec())]);
    assert_eq!(
        (engine.held_until(), text(&engine.frame())[0].as_str()),
        (None, "abcd")
    );
}

#[test]
fn sizes_are_kept_within_limits() {
    let mut engine = engine(20, 3);
    engine.feed(b"hello world");
    for (cols, rows) in [(0, 0), (u16::MAX, u16::MAX), (1, 1), (5, 2), (20, 3)] {
        let used = engine.resize(size(cols, rows));
        assert!(used.cols >= 2 && used.rows >= 1 && used.cols <= 1000 && used.rows <= 500);
        assert_eq!(engine.frame().rows.len(), usize::from(used.rows));
    }
    assert_eq!(text(&engine.frame()).concat(), "hello world");
}

#[test]
fn rows_that_did_not_change_are_the_same() {
    let mut engine = engine(20, 3);
    engine.feed(b"one\r\ntwo\r\nthree\x1b[?25l");
    let before = engine.frame();
    engine.feed(b"\x1b[2;1HTWO");
    let after = engine.frame();
    let same: Vec<_> = before
        .rows
        .iter()
        .zip(&after.rows)
        .map(|(a, b)| Arc::ptr_eq(a, b))
        .collect();
    assert!(same[0] && !same[1], "{same:?}");
    let again = engine.frame();
    assert!(
        again.rows[0..1]
            .iter()
            .zip(&after.rows)
            .all(|(a, b)| Arc::ptr_eq(a, b))
    );
}

fn output() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        3 => "[a-z é漢👍─]{1,8}".prop_map(String::into_bytes),
        3 => prop::sample::select(vec![
            "\r\n", "\x1b[2J", "\x1b[H", "\x1b[3;5H", "\x1b[K", "\x1b[L", "\x1b[M", "\x1b[2P", "\x1b[3@", "\x1b[S",
            "\x1b[T", "\x1b[7m", "\x1b[41m", "\x1b[0m", "\x1b[?1049h", "\x1b[?1049l", "\x1b[2;3r", "\x1b[r", "\x1bM",
            "\x1b[4h", "\x1b[4l", "\x1b]4;1;#abcdef\x07", "\x1b]104\x07", "\x1b]11;#123456\x07", "\x1b[?5h", "\x1bc", "\t",
            "\x1b[?25l", "\x1b[?25h", "\x1b[?2026h", "\x1b[?2026l", "\u{301}", "\x1b[31m",
        ]).prop_map(|text: &str| text.as_bytes().to_vec()),
        1 => prop::collection::vec(any::<u8>(), 1..6),
    ];
    prop::collection::vec(piece, 0..30).prop_map(|pieces| pieces.concat())
}

proptest! {
    /// What is drawn in parts is the same as a new picture of everything.
    #[test]
    fn a_picture_made_in_parts_is_complete(
        steps in prop::collection::vec((output(), -5..5_i32, prop::option::weighted(0.1, (1..30_u16, 1..8_u16))), 1..8),
    ) {
        let mut engine = engine(12, 5);
        for (bytes, lines, new_size) in steps {
            engine.feed(&bytes);
            engine.scroll(lines);
            if let Some((cols, rows)) = new_size {
                engine.resize(size(cols, rows));
            }
            let parts = engine.frame();
            engine.set_palette(palette());
            prop_assert_eq!(&parts, &engine.frame());
            for row in &parts.rows {
                let mut next = 0;
                for run in &row.runs {
                    prop_assert!(run.col >= next && run.cells > 0, "{row:?}");
                    next = run.col + run.cells;
                }
                prop_assert!(next <= engine.size().cols);
            }
        }
    }

    #[test]
    fn output_can_be_cut_anywhere(bytes in output(), cuts in prop::collection::vec(1..20_usize, 1..40)) {
        same_in_pieces(&bytes, &cuts)?;
    }
}

/// Reads the output at once and in pieces, and compares.
fn same_in_pieces(bytes: &[u8], cuts: &[usize]) -> Result<(), TestCaseError> {
    let mut whole = engine(12, 5);
    let mut parts = engine(12, 5);
    let mut replies = whole.feed(bytes);
    let mut other = Vec::new();
    let mut rest = bytes;
    for cut in cuts.iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let (piece, next) = rest.split_at(rest.len().min(*cut));
        other.extend(parts.feed(piece));
        rest = next;
    }
    // A damaged character between two held pictures can belong to the second one, and then it is
    // shown a moment later.
    let nothing_held = whole.held_until().or(parts.held_until()).is_none();
    if nothing_held || std::str::from_utf8(bytes).is_ok() {
        prop_assert_eq!(whole.frame(), parts.frame());
    }
    replies.extend(whole.show_held());
    other.extend(parts.show_held());
    prop_assert_eq!(whole.frame(), parts.frame());
    // Status events come before the engine's own for each piece, so only their order can differ.
    let key = |happened: &Happened| format!("{happened:?}");
    replies.sort_by_key(key);
    other.sort_by_key(key);
    prop_assert_eq!(replies, other);
    Ok(())
}

#[test]
fn a_damaged_character_between_held_pictures_is_not_lost() {
    let bytes = b"\x1b[?2026h\x1b[?2026l\xc2\x1b[?2026h";
    same_in_pieces(bytes, &[1]).unwrap();
    let mut engine = engine(12, 5);
    engine.feed(bytes);
    engine.show_held();
    assert_eq!(engine.frame().rows[0].runs[0].text, "\u{fffd}");
}

#[test]
fn modes_are_told() {
    let mut engine = engine(20, 3);
    engine.feed(b"\x1b[?2004h\x1b[?1h\x1b[?1000h\x1b[?1006h");
    assert!(
        engine
            .mode()
            .contains(Mode::BRACKETED_PASTE | Mode::APP_CURSOR | Mode::SGR_MOUSE)
    );
    assert!(engine.mode().intersects(Mode::MOUSE_MODE));
}

#[test]
fn output_after_a_long_dropped_sequence_is_shown() {
    // Each length puts the end of the sequence at another place in the pieces.
    for length in 12_270..12_300 {
        let mut terminal = engine(200, 5);
        terminal.feed(format!("\x1b]52;c;{}", "a".repeat(length)).as_bytes());
        terminal.feed(b"\x1b\\copied ok");
        assert_eq!(
            terminal.frame().rows[0].runs[0].text,
            "copied ok",
            "{length}"
        );

        let mut terminal = engine(200, 5);
        terminal.feed(format!("\x1b]52;c;{}\x1b\\copied ok", "a".repeat(length)).as_bytes());
        assert_eq!(
            terminal.frame().rows[0].runs[0].text,
            "copied ok",
            "{length}"
        );
    }
}

#[test]
fn moving_by_many_tabs_is_quick() {
    let mut engine = engine(200, 5);
    engine.feed(b"\x1b[3g\x1b[999C");
    let began = std::time::Instant::now();
    engine.feed(&b"\x1b[65535Z\x1b[999C\x1b[65535I".repeat(500));
    // It took minutes. This leaves a slow machine enough time.
    assert!(began.elapsed().as_secs() < 5, "{:?}", began.elapsed());
}

#[test]
fn a_repeated_letter_fills_the_widest_line() {
    let size = Size {
        cols: 1000,
        rows: 3,
        cell_width: 8,
        cell_height: 16,
    };
    let mut engine = Engine::new(size, 0, palette());
    engine.feed(b"-\x1b[999b");
    assert_eq!(engine.frame().rows[0].runs[0].cells, 1000);
}

#[test]
fn colors_of_the_theme_can_be_read() {
    let light = Palette {
        foreground: 0x292929,
        background: 0xffffff,
        cursor: 0,
        ansi: std::array::from_fn(|number| if number == 15 { 0xffffff } else { 0x416db0 }),
        keep_readable: true,
    };
    let color = |output: &str| {
        let mut engine = Engine::new(size(20, 3), 0, light.clone());
        engine.feed(output.as_bytes());
        engine.frame().rows[0].runs[0].style.color
    };
    assert_eq!(color("\x1b[97m60"), 0x8f8f8f, "bright white on white");
    assert_eq!(color("\x1b[97;7mx"), 0x8f8f8f, "inverse");
    // Good colours, exact colours, drawings and hidden text stay.
    assert_eq!(color("x"), 0x292929);
    assert_eq!(color("\x1b[34mx"), 0x416db0);
    assert_eq!(color("\x1b[97;44mx"), 0xffffff);
    assert_eq!(color("\x1b[38;2;255;255;255mx"), 0xffffff);
    assert_eq!(color("\x1b[38;5;231mx"), 0xffffff);
    assert_eq!(color("\x1b[97m█"), 0xffffff);
    assert_eq!(color("\x1b[97;107mx"), 0xffffff);
}
