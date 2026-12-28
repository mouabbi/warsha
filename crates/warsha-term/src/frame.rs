//! The picture of a terminal as rectangles and pieces of text, without any window library.

use std::sync::Arc;

use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Row as GridRow};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{TermDamage, TermMode};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb as EngineRgb};

use crate::select::Selected;

/// A colour as `0xRRGGBB`.
pub type Rgb = u32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub ansi: [Rgb; 16],
    /// Move these colours when they are nearly the same as what is behind the text.
    pub keep_readable: bool,
}

impl Palette {
    /// The colour with this number of the engine. A program can replace each of them.
    pub(crate) fn number(&self, own: &Colors, number: usize) -> Option<Rgb> {
        if number >= alacritty_terminal::term::color::COUNT {
            return None;
        }
        if let Some(EngineRgb { r, g, b }) = own[number] {
            return Some(u32::from_be_bytes([0, r, g, b]));
        }
        const DIM_BLACK: usize = NamedColor::DimBlack as usize;
        const DIM_WHITE: usize = NamedColor::DimWhite as usize;
        Some(match number {
            0..16 => self.ansi[number],
            16..232 => {
                let level = |step: usize| {
                    if step == 0 {
                        0
                    } else {
                        (step * 40 + 55) as u32
                    }
                };
                let cube = number - 16;
                (level(cube / 36) << 16) | (level(cube / 6 % 6) << 8) | level(cube % 6)
            }
            232..256 => (number as u32 - 232) * 0x0a0a0a + 0x080808,
            _ if number == NamedColor::Background as usize => self.background,
            _ if number == NamedColor::Cursor as usize => self.cursor,
            DIM_BLACK..=DIM_WHITE => dim(self.number(own, number - DIM_BLACK)?, self.background),
            _ if number == NamedColor::DimForeground as usize => {
                dim(self.foreground, self.background)
            }
            _ => self.foreground,
        })
    }

    fn color(&self, own: &Colors, color: Color) -> Rgb {
        let number = match color {
            Color::Spec(EngineRgb { r, g, b }) => return u32::from_be_bytes([0, r, g, b]),
            Color::Named(name) => name as usize,
            Color::Indexed(number) => number.into(),
        };
        self.number(own, number).unwrap_or(self.foreground)
    }
}

/// Two thirds of the colour and one of what is behind it, so that it is weaker on white too.
fn dim(color: Rgb, behind: Rgb) -> Rgb {
    let (color, behind) = (color.to_be_bytes(), behind.to_be_bytes());
    let part = |at: usize| ((u16::from(color[at]) * 2 + u16::from(behind[at])) / 3) as u8;
    u32::from_be_bytes([0, part(1), part(2), part(3)])
}

/// Bright white on white cannot be read, and PowerShell writes numbers like that. Large text needs
/// this contrast by the web's rules, and the colours of our themes have it already.
const LEAST_CONTRAST: f32 = 3.0;

/// The same colour, moved to black or white until it can be read.
fn readable(color: Rgb, behind: Rgb) -> Rgb {
    let light = luminance(behind);
    let contrast = |color: Rgb| {
        let other = luminance(color);
        (light.max(other) + 0.05) / (light.min(other) + 0.05)
    };
    if contrast(color) >= LEAST_CONTRAST {
        return color;
    }
    let pole = if contrast(0) > contrast(0xffffff) {
        0u32
    } else {
        0xffffff
    };
    let (from, to) = (color.to_be_bytes(), pole.to_be_bytes());
    let mixed = |step: u16| {
        let part =
            |at: usize| ((u16::from(from[at]) * (16 - step) + u16::from(to[at]) * step) / 16) as u8;
        u32::from_be_bytes([0, part(1), part(2), part(3)])
    };
    let found = (1..16)
        .map(mixed)
        .find(|color| contrast(*color) >= LEAST_CONTRAST);
    found.unwrap_or(pole)
}

/// How light a colour is for the eye, from 0 to 1.
fn luminance(color: Rgb) -> f32 {
    let [_, r, g, b] = color.to_be_bytes();
    let part = |value: u8| {
        let value = f32::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
}

/// The colours that the theme gives. Others are exact, and the program knows what it does.
fn is_of_theme(color: Color) -> bool {
    match color {
        Color::Named(_) => true,
        Color::Indexed(number) => number < 16,
        Color::Spec(_) => false,
    }
}

/// Lines, blocks and the slanted ends of status bars are drawings.
fn is_drawing(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}' | '\u{e0b0}'..='\u{e0d7}')
}

/// A rectangle behind the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub col: u16,
    pub cells: u16,
    pub color: Rgb,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Style {
    pub color: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub strikeout: bool,
    pub underline: Underline,
    pub underline_color: Rgb,
}

/// Text to draw from the left side of its first cell. It is plain ASCII, or one character with
/// its marks: another font can have another width, and must not move what follows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub col: u16,
    pub cells: u16,
    pub text: String,
    pub style: Style,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// Only where the colour is not the background of the terminal.
    pub blocks: Vec<Block>,
    pub runs: Vec<Run>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorKind {
    Block,
    HollowBlock,
    Underline,
    Beam,
    /// Nothing to draw, but an input method still writes here.
    Hidden,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub kind: CursorKind,
    pub row: u16,
    pub col: u16,
    /// 2 on a wide character.
    pub cells: u16,
    pub color: Rgb,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub background: Rgb,
    pub rows: Vec<Arc<Row>>,
    /// `None` when it is scrolled away.
    pub cursor: Option<Cursor>,
    /// What the user selected.
    pub selected: Vec<Selected>,
    /// Where the text is that the user searches for.
    pub found: Vec<Selected>,
}

/// Keeps the rows of the last picture, so that only changed ones are made again.
#[derive(Default)]
pub(crate) struct Painter {
    rows: Vec<Arc<Row>>,
    cols: usize,
    /// The colours that programs replaced, as these change rows without touching them.
    own: Option<Box<Colors>>,
}

impl Painter {
    pub(crate) fn paint<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        palette: &Palette,
    ) -> Frame {
        let (cols, count) = (term.columns(), term.screen_lines());
        let same_colors = self.own.as_deref().is_some_and(|own| {
            (0..alacritty_terminal::term::color::COUNT).all(|n| own[n] == term.colors()[n])
        });
        let is_usable = same_colors && self.cols == cols && self.rows.len() == count;
        let changed: Vec<usize> = match term.damage() {
            TermDamage::Partial(lines) if is_usable => lines.map(|line| line.line).collect(),
            _ => (0..count).collect(),
        };
        term.reset_damage();
        if !same_colors {
            self.own = Some(Box::new(*term.colors()));
        }
        self.cols = cols;
        self.rows.resize_with(count, Arc::default);
        let offset = term.grid().display_offset() as i32;
        for at in changed {
            if let Some(row) = self.rows.get_mut(at) {
                let cells = &term.grid()[Line(at as i32 - offset)];
                *row = Arc::new(paint_row(cells, cols, term.colors(), palette));
            }
        }
        Frame {
            background: palette.color(term.colors(), Color::Named(NamedColor::Background)),
            rows: self.rows.clone(),
            cursor: cursor(term, palette),
            selected: Vec::new(),
            found: Vec::new(),
        }
    }
}

/// Read from the grid: the engine's own `renderable_content` fails when the second half of a wide
/// character is alone in the first column.
fn cursor<T>(term: &Term<T>, palette: &Palette) -> Option<Cursor> {
    let kind = match term.cursor_style().shape {
        _ if !term.mode().contains(TermMode::SHOW_CURSOR) => CursorKind::Hidden,
        CursorShape::Block => CursorKind::Block,
        CursorShape::HollowBlock => CursorKind::HollowBlock,
        CursorShape::Underline => CursorKind::Underline,
        CursorShape::Beam => CursorKind::Beam,
        CursorShape::Hidden => CursorKind::Hidden,
    };
    let point = term.grid().cursor.point;
    let row = usize::try_from(point.line.0 + term.grid().display_offset() as i32).ok()?;
    let cells = &term.grid()[point.line];
    let mut col = point.column.0;
    if col > 0 && is_wide(cells, col - 1) {
        col -= 1;
    }
    (row < term.screen_lines()).then(|| Cursor {
        kind,
        row: row as u16,
        col: col as u16,
        cells: if is_wide(cells, col) { 2 } else { 1 },
        color: palette.color(term.colors(), Color::Named(NamedColor::Cursor)),
    })
}

/// Deleting cells can leave the first half of a wide character alone. It has one cell then.
fn is_wide(cells: &GridRow<Cell>, col: usize) -> bool {
    cells[Column(col)].flags.contains(Flags::WIDE_CHAR)
        && col + 1 < cells.len()
        && cells[Column(col + 1)]
            .flags
            .contains(Flags::WIDE_CHAR_SPACER)
}

fn paint_row(cells: &GridRow<Cell>, cols: usize, own: &Colors, palette: &Palette) -> Row {
    let mut row = Row::default();
    // The cell after the last run, if plain text can go on there.
    let mut open_until = None;
    let default_background = palette.color(own, Color::Named(NamedColor::Background));
    let mut last_readable = ((0, 0xffffff), 0);
    for col in 0..cols {
        let cell = &cells[Column(col)];
        let flags = cell.flags;
        let (mut front, mut back) = (palette.color(own, cell.fg), palette.color(own, cell.bg));
        if flags.contains(Flags::DIM) && !is_dim_already(cell.fg) {
            front = dim(front, back);
        }
        let mut source = cell.fg;
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut front, &mut back);
            source = cell.bg;
        }
        // The same colour on purpose hides text.
        if palette.keep_readable
            && is_of_theme(source)
            && cell.fg != cell.bg
            && cell.c != ' '
            && !is_drawing(cell.c)
        {
            let pair = (front, back);
            if last_readable.0 != pair {
                last_readable = (pair, readable(front, back));
            }
            front = last_readable.1;
        }
        let col = col as u16;
        if back != default_background {
            match row.blocks.last_mut() {
                Some(last) if last.col + last.cells == col && last.color == back => last.cells += 1,
                _ => row.blocks.push(Block {
                    col,
                    cells: 1,
                    color: back,
                }),
            }
        }
        // The second half of a wide character, or an empty cell before one on the next line.
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let underline = underline(flags);
        let has_line = underline != Underline::None || flags.contains(Flags::STRIKEOUT);
        let is_blank = matches!(cell.c, ' ' | '\t' | '\0') || flags.contains(Flags::HIDDEN);
        if is_blank && !has_line {
            // Text goes on after one space, so that a line of words is one run.
            if open_until == Some(col)
                && !flags.contains(Flags::HIDDEN)
                && let Some(last) = row
                    .runs
                    .last_mut()
                    .filter(|run| !run.text.ends_with(' ') && !is_lined(&run.style))
            {
                last.text.push(' ');
                last.cells += 1;
                open_until = Some(col + 1);
                continue;
            }
            open_until = None;
            continue;
        }
        let style = Style {
            color: front,
            bold: flags.contains(Flags::BOLD),
            italic: flags.contains(Flags::ITALIC),
            strikeout: flags.contains(Flags::STRIKEOUT),
            underline,
            underline_color: cell
                .underline_color()
                .map_or(front, |color| palette.color(own, color)),
        };
        let letter = if is_blank { ' ' } else { cell.c };
        let marks = cell.zerowidth().unwrap_or_default();
        let is_plain = letter.is_ascii() && marks.is_empty();
        if is_plain
            && open_until == Some(col)
            && let Some(last) = row.runs.last_mut().filter(|run| run.style == style)
        {
            last.text.push(letter);
            last.cells += 1;
        } else {
            let width = if is_wide(cells, col.into()) { 2 } else { 1 };
            let text = std::iter::once(letter)
                .chain(marks.iter().copied())
                .collect();
            row.runs.push(Run {
                col,
                cells: width,
                text,
                style,
            });
        }
        open_until = is_plain.then_some(col + 1);
    }
    for run in &mut row.runs {
        if run.text.ends_with(' ') && !is_lined(&run.style) {
            run.text.pop();
            run.cells -= 1;
        }
    }
    row
}

/// A line under or through the text, which shows on spaces too.
fn is_lined(style: &Style) -> bool {
    style.underline != Underline::None || style.strikeout
}

fn is_dim_already(color: Color) -> bool {
    matches!(color, Color::Named(name) if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize)
        .contains(&(name as usize)) || name == NamedColor::DimForeground)
}

fn underline(flags: Flags) -> Underline {
    [
        (Flags::UNDERCURL, Underline::Curly),
        (Flags::DOUBLE_UNDERLINE, Underline::Double),
        (Flags::DOTTED_UNDERLINE, Underline::Dotted),
        (Flags::DASHED_UNDERLINE, Underline::Dashed),
        (Flags::UNDERLINE, Underline::Single),
    ]
    .into_iter()
    .find_map(|(flag, underline)| flags.contains(flag).then_some(underline))
    .unwrap_or_default()
}
