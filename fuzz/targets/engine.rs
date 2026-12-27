//! No output, size or scrolling may end the engine, and every picture stays inside the screen.
#![no_main]

use libfuzzer_sys::fuzz_target;
use warsha_term::engine::{Engine, Size};
use warsha_term::frame::Palette;

fuzz_target!(|data: &[u8]| {
    let size = |cols, rows| Size {
        cols,
        rows,
        cell_width: 8,
        cell_height: 16,
    };
    let palette = Palette {
        foreground: 0xffffff,
        background: 0,
        cursor: 0xffffff,
        ansi: [0; 16],
        keep_readable: true,
    };
    let mut engine = Engine::new(size(20, 6), 50, palette);
    // 0xff is never part of UTF-8 text: here it starts a command with two bytes.
    for (at, piece) in data.split(|byte| *byte == 0xff).enumerate() {
        let output = match piece {
            [a, b, rest @ ..] if at > 0 => {
                match a % 3 {
                    0 => {
                        engine.resize(size(u16::from(a / 3), u16::from(b % 40)));
                    }
                    1 => engine.scroll(i32::from(*b) - 128),
                    _ => {
                        engine.show_held();
                    }
                }
                rest
            }
            _ => piece,
        };
        engine.feed(output);
        let frame = engine.frame();
        let used = engine.size();
        assert_eq!(frame.rows.len(), usize::from(used.rows));
        for row in &frame.rows {
            assert!(row.runs.iter().all(|run| run.col + run.cells <= used.cols));
            assert!(
                row.blocks
                    .iter()
                    .all(|block| block.col + block.cells <= used.cols)
            );
        }
        if let Some(cursor) = frame.cursor {
            assert!(cursor.row < used.rows && cursor.col + cursor.cells <= used.cols);
        }
    }
});
