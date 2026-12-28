use std::collections::HashMap;

use warsha_term::boxes::{Corner, Shape, shapes};

const SIZES: [(u16, u16, u16); 7] = [
    (8, 19, 1),
    (9, 20, 1),
    (13, 29, 2),
    (16, 38, 2),
    (17, 41, 3),
    (5, 7, 1),
    // So small that double lines touch the sides of the cell.
    (3, 3, 1),
];

/// The filled pixels of a cell, by rows. Round corners are drawn as sharp ones.
fn pixels(c: char, (width, height, thin): (u16, u16, u16)) -> Vec<Vec<bool>> {
    let mut picture = vec![vec![false; width.into()]; height.into()];
    let mut fill = |x: u16, y: u16, wide: u16, high: u16| {
        assert!(wide > 0 && high > 0, "{c} has an empty part");
        assert!(
            x + wide <= width && y + high <= height,
            "{c} leaves its cell"
        );
        for row in &mut picture[y.into()..(y + high).into()] {
            row[x.into()..(x + wide).into()].fill(true);
        }
    };
    for shape in shapes(c, width, height, thin).expect("a shape") {
        match shape {
            Shape::Fill(area) => fill(area.x, area.y, area.width, area.height),
            Shape::Shade(_) => fill(0, 0, width, height),
            Shape::Round { area, corner } => {
                let is_top = matches!(corner, Corner::TopLeft | Corner::TopRight);
                let is_left = matches!(corner, Corner::TopLeft | Corner::BottomLeft);
                let y = if is_top {
                    area.y
                } else {
                    area.y + area.height - thin
                };
                let x = if is_left {
                    area.x
                } else {
                    area.x + area.width - thin
                };
                fill(area.x, y, area.width, thin);
                fill(x, area.y, thin, area.height);
            }
        }
    }
    picture
}

fn drawn(c: char) -> String {
    let rows = pixels(c, (9, 9, 1));
    let rows = rows.iter().map(|row| {
        let row = row.iter().map(|on| if *on { '#' } else { '.' });
        row.collect::<String>()
    });
    rows.collect::<Vec<_>>().join("\n")
}

#[test]
fn every_line_and_block_fills_a_part_of_its_cell() {
    for c in '\u{2500}'..='\u{259f}' {
        for size in SIZES {
            if matches!(c, '╱' | '╲' | '╳') {
                assert_eq!(shapes(c, size.0, size.1, size.2), None);
            } else {
                assert!(pixels(c, size).iter().flatten().any(|on| *on), "{c}");
            }
        }
    }
    assert_eq!(shapes('a', 8, 19, 1), None);
    assert_eq!(shapes('─', 0, 0, 0), None);
}

/// Thin lines meet thin ones at the side of the cell, and so on, without a gap or a step.
#[test]
fn lines_of_neighbours_meet() {
    let groups = [
        ("─┌└├┬┴┼╭╰╶╓╙╟╥╨╫", "─┐┘┤┬┴┼╮╯╴╖╜╢╥╨╫"),
        ("━┏┗┣┳┻╋╺", "━┓┛┫┳┻╋╸"),
        ("═╔╚╠╦╩╬╒╘╞╤╧╪", "═╗╝╣╦╩╬╕╛╡╤╧╪"),
    ];
    for size in SIZES.into_iter().filter(|size| size.0 > 3) {
        for (to_right, to_left) in groups {
            let last = usize::from(size.0) - 1;
            let right = to_right.chars().map(|c| pixels(c, size));
            let right = right.map(|cell| cell.iter().map(|row| row[last]).collect::<Vec<_>>());
            let left = to_left.chars().map(|c| pixels(c, size));
            let left = left.map(|cell| cell.iter().map(|row| row[0]).collect::<Vec<_>>());
            let sides: Vec<_> = right.chain(left).collect();
            assert!(
                sides.iter().all(|side| *side == sides[0]),
                "{to_right} {size:?}"
            );
        }
        for (down, up) in [
            ("│┌┐├┤┬┼╭╮╷╒╕╞╡╤╪", "│└┘├┤┴┼╰╯╵╘╛╞╡╧╪"),
            ("┃┏┓┣┫┳╋╻", "┃┗┛┣┫┻╋╹"),
            ("║╔╗╠╣╦╬╓╖╟╢╥╫", "║╚╝╠╣╩╬╙╜╟╢╨╫"),
        ] {
            let last = usize::from(size.1) - 1;
            let below = down.chars().map(|c| pixels(c, size)[last].clone());
            let above = up.chars().map(|c| pixels(c, size)[0].clone());
            let sides: Vec<_> = below.chain(above).collect();
            assert!(
                sides.iter().all(|side| *side == sides[0]),
                "{down} {size:?}"
            );
        }
    }
}

/// Characters that mirror each other in the table do so on the screen. A wrong row in the table
/// shows here, or as two characters with the same picture.
#[test]
fn no_two_lines_look_the_same() {
    let mut seen = HashMap::new();
    for c in ('\u{2500}'..='\u{257f}').filter(|c| !matches!(c, '╱' | '╲' | '╳' | '╭'..='╰'))
    {
        let before = seen.insert(pixels(c, (17, 41, 2)), c);
        assert_eq!(before, None, "{c}");
    }
}

#[test]
fn double_lines_stay_open_inside() {
    let cross = "\
...#.#...
...#.#...
...#.#...
####.####
.........
####.####
...#.#...
...#.#...
...#.#...";
    assert_eq!(drawn('╬'), cross);
    let corner = "\
.........
.........
.........
...######
...#.....
...#.####
...#.#...
...#.#...
...#.#...";
    assert_eq!(drawn('╔'), corner);
    let side = "\
...#.#...
...#.#...
...#.#...
...#.#...
...#.####
...#.#...
...#.#...
...#.#...
...#.#...";
    assert_eq!(drawn('╟'), side);
    let end = "\
.........
.........
.........
.........
######...
...#.#...
...#.#...
...#.#...
...#.#...";
    assert_eq!(drawn('╖'), end);
}

#[test]
fn blocks_of_neighbours_fill_the_cell_together() {
    for size in SIZES {
        for (one, other) in [('▀', '▄'), ('▌', '▐'), ('▚', '▞'), ('▙', '▝'), ('▛', '▗')]
        {
            let (one, other) = (pixels(one, size), pixels(other, size));
            let cells = one.iter().flatten().zip(other.iter().flatten());
            // Half of an odd height goes to both.
            let is_full = cells.clone().all(|(one, other)| *one || *other);
            assert!(is_full, "{size:?}");
        }
        assert!(pixels('█', size).iter().flatten().all(|on| *on));
    }
    assert_eq!(shapes('░', 8, 19, 1), Some(vec![Shape::Shade(64)]));
}
