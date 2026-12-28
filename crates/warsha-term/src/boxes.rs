//! Lines and blocks that programs draw with letters, as shapes. Fonts leave gaps between them when
//! a row is higher than the font, and between pixels.

/// In pixels of the screen, from the upper left corner of the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Fill(Area),
    /// All of the cell, a little transparent: from 0 to 255.
    Shade(u8),
    /// A thin line along two sides of the area that meet in a round corner.
    Round {
        area: Area,
        corner: Corner,
    },
}

/// Where the round corner is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomRight,
    BottomLeft,
}

/// The lines from the middle to the left, up, right and down, for U+2500 to U+257F.
/// 1 is thin, 2 thick, 3 double and 0 none. The empty ones are dashed, round or slanted.
const LINES: [&str; 128] = [
    "1010", "2020", "0101", "0202", "", "", "", "", "", "", "", "", // ─ to ┋
    "0011", "0021", "0012", "0022", "1001", "2001", "1002", "2002", // ┌ to ┓
    "0110", "0120", "0210", "0220", "1100", "2100", "1200", "2200", // └ to ┛
    "0111", "0121", "0211", "0112", "0212", "0221", "0122", "0222", // ├ to ┣
    "1101", "2101", "1201", "1102", "1202", "2201", "2102", "2202", // ┤ to ┫
    "1011", "2011", "1021", "2021", "1012", "2012", "1022", "2022", // ┬ to ┳
    "1110", "2110", "1120", "2120", "1210", "2210", "1220", "2220", // ┴ to ┻
    "1111", "2111", "1121", "2121", "1211", "1112", "1212", "2211", // ┼ to ╃
    "1221", "2112", "1122", "2221", "2122", "2212", "1222", "2222", // ╄ to ╋
    "", "", "", "", "3030", "0303", // ╌ to ║
    "0031", "0013", "0033", "3001", "1003", "3003", // ╒ to ╗
    "0130", "0310", "0330", "3100", "1300", "3300", // ╘ to ╝
    "0131", "0313", "0333", "3101", "1303", "3303", // ╞ to ╣
    "3031", "1013", "3033", "3130", "1310", "3330", // ╤ to ╩
    "3131", "1313", "3333", "", "", "", "", "", "", "", // ╪ to ╳
    "1000", "0100", "0010", "0001", "2000", "0200", "0020", "0002", // ╴ to ╻
    "1020", "0102", "2010", "0201", // ╼ to ╿
];

/// The shapes for a character in a cell of this size. `thin` is the width of a thin line. `None`
/// when the font has to draw it.
pub fn shapes(c: char, width: u16, height: u16, thin: u16) -> Option<Vec<Shape>> {
    // Smaller than this, lines would lie over each other.
    let thin = thin.clamp(1, (width.min(height) / 3).max(1));
    if width < 3 || height < 3 {
        return None;
    }
    let cell = Cell {
        width,
        height,
        thin,
    };
    let code = u32::from(c);
    match code {
        0x2500..=0x257f => cell.line(code - 0x2500),
        0x2580..=0x259f => Some(cell.block(code)),
        _ => None,
    }
}

struct Cell {
    width: u16,
    height: u16,
    thin: u16,
}

impl Cell {
    fn line(&self, at: u32) -> Option<Vec<Shape>> {
        match at {
            0x04..=0x0b => {
                let parts = if at < 0x08 { 3 } else { 4 };
                Some(self.dashes(parts, at & 1 == 1, at & 2 == 2))
            }
            0x4c..=0x4f => Some(self.dashes(2, at & 1 == 1, at & 2 == 2)),
            0x6d..=0x70 => Some(vec![self.round(at)]),
            0x71..=0x73 => None,
            _ => {
                let lines = LINES.get(at as usize)?.as_bytes();
                let weight = |at: usize| lines.get(at).map_or(0, |digit| digit - b'0');
                Some(self.lines([weight(0), weight(1), weight(2), weight(3)]))
            }
        }
    }

    fn lines(&self, [left, up, right, down]: [u8; 4]) -> Vec<Shape> {
        let mut shapes = Vec::new();
        for (own, opposite, is_first) in [(left, right, true), (right, left, false)] {
            for (y, thick, sides) in self.strokes(own, self.height, up, down) {
                let (x, end) = self.reach(self.width, sides, own, opposite, is_first);
                shapes.push(fill(x, y, end - x, thick));
            }
        }
        for (own, opposite, is_first) in [(up, down, true), (down, up, false)] {
            for (x, thick, sides) in self.strokes(own, self.width, left, right) {
                let (y, end) = self.reach(self.height, sides, own, opposite, is_first);
                shapes.push(fill(x, y, thick, end - y));
            }
        }
        shapes
    }

    /// Where the one or two lines of an arm lie across it, how thick they are, and the crossing
    /// arms on their own side and on the other one.
    fn strokes(
        &self,
        weight: u8,
        size: u16,
        before: u8,
        after: u8,
    ) -> impl Iterator<Item = (u16, u16, (u8, u8))> + use<> {
        let thin = self.thin;
        let middle = |thick: u16| size.saturating_sub(thick) / 2;
        let strokes = match weight {
            0 => [None, None],
            1 => [Some((middle(thin), thin, (before, after))), None],
            2 => [Some((middle(2 * thin), 2 * thin, (before, after))), None],
            _ => {
                let start = middle(3 * thin);
                [
                    Some((start, thin, (before, after))),
                    Some((start + 2 * thin, thin, (after, before))),
                ]
            }
        };
        strokes.into_iter().flatten()
    }

    /// The start and the end of a line that comes from the first or the last side of the cell. It
    /// ends where it meets the lines that cross it, so that corners are full and double lines
    /// stay open inside.
    fn reach(
        &self,
        size: u16,
        (near, far): (u8, u8),
        own: u8,
        opposite: u8,
        is_first: bool,
    ) -> (u16, u16) {
        let thin = self.thin;
        let half = size / 2;
        let (first, last) = if near == 3 || far == 3 {
            let start = size.saturating_sub(3 * thin) / 2;
            let is_near = if own == 3 {
                near == 3
            } else {
                near == 3 && far == 3
            };
            if own != 3 && opposite != 0 {
                (half, half)
            } else if is_near {
                (start + 2 * thin, start + thin)
            } else {
                (start, start + 3 * thin)
            }
        } else {
            match near.max(far) {
                0 => (half, half),
                weight => {
                    let thick = thin * u16::from(weight);
                    let start = size.saturating_sub(thick) / 2;
                    (start, start + thick)
                }
            }
        };
        if is_first { (0, last) } else { (first, size) }
    }

    fn dashes(&self, parts: u16, is_thick: bool, is_upright: bool) -> Vec<Shape> {
        let thick = self.thin * if is_thick { 2 } else { 1 };
        let (length, across) = if is_upright {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        };
        let middle = across.saturating_sub(thick) / 2;
        let gap = (length / (parts * 3)).max(1);
        let dashes = (0..parts).map(|part| {
            let start = length * part / parts;
            let long = (length * (part + 1) / parts - start)
                .saturating_sub(gap)
                .max(1);
            if is_upright {
                fill(middle, start, thick, long)
            } else {
                fill(start, middle, long, thick)
            }
        });
        dashes.collect()
    }

    fn round(&self, at: u32) -> Shape {
        let (x, y) = ((self.width - self.thin) / 2, (self.height - self.thin) / 2);
        let (right, below) = (self.width - x, self.height - y);
        let (left, above) = (x + self.thin, y + self.thin);
        let (area, corner) = match at {
            0x6d => (area(x, y, right, below), Corner::TopLeft),
            0x6e => (area(0, y, left, below), Corner::TopRight),
            0x6f => (area(0, 0, left, above), Corner::BottomRight),
            _ => (area(x, 0, right, above), Corner::BottomLeft),
        };
        Shape::Round { area, corner }
    }

    fn block(&self, code: u32) -> Vec<Shape> {
        let (width, height) = (self.width, self.height);
        // At least one pixel, so that the thinnest one is seen.
        let part = |size: u16, eighths: u32| {
            let size = u32::from(size) * eighths;
            ((size + 4) / 8).max(1) as u16
        };
        let (half, middle) = (part(width, 4), part(height, 4));
        let below = |high: u16| fill(0, height - high, width, high);
        match code {
            0x2580 => vec![fill(0, 0, width, middle)],
            0x2581..=0x2588 => vec![below(part(height, code - 0x2580))],
            0x2589..=0x258f => vec![fill(0, 0, part(width, 0x2590 - code), height)],
            0x2590 => vec![fill(half, 0, width - half, height)],
            0x2591 => vec![Shape::Shade(64)],
            0x2592 => vec![Shape::Shade(128)],
            0x2593 => vec![Shape::Shade(192)],
            0x2594 => vec![fill(0, 0, width, part(height, 1))],
            0x2595 => {
                let thin = part(width, 1);
                vec![fill(width - thin, 0, thin, height)]
            }
            _ => {
                // Upper left, upper right, lower left, lower right.
                let quarters = match code {
                    0x2596 => [false, false, true, false],
                    0x2597 => [false, false, false, true],
                    0x2598 => [true, false, false, false],
                    0x2599 => [true, false, true, true],
                    0x259a => [true, false, false, true],
                    0x259b => [true, true, true, false],
                    0x259c => [true, true, false, true],
                    0x259d => [false, true, false, false],
                    0x259e => [false, true, true, false],
                    _ => [false, true, true, true],
                };
                let areas = [
                    fill(0, 0, half, middle),
                    fill(half, 0, width - half, middle),
                    fill(0, middle, half, height - middle),
                    fill(half, middle, width - half, height - middle),
                ];
                let shown = areas.into_iter().zip(quarters);
                shown.filter_map(|(area, on)| on.then_some(area)).collect()
            }
        }
    }
}

fn area(x: u16, y: u16, width: u16, height: u16) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

fn fill(x: u16, y: u16, width: u16, height: u16) -> Shape {
    Shape::Fill(area(x, y, width, height))
}
