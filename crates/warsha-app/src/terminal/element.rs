//! Draws the picture of a terminal: rectangles, text and the cursor.

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::{
    App, BorderStyle, Bounds, Element, ElementId, ElementInputHandler, Entity, Font, FontFeatures,
    FontStyle, FontWeight, GlobalElementId, Hsla, InspectorElementId, LayoutId, PaintQuad, Pixels,
    Point, ShapedLine, SharedString, StrikethroughStyle, Style as LayoutStyle, TextAlign, TextRun,
    UnderlineStyle, Window, fill, font, outline, point, px, relative, rgb, size,
};
use warsha_term::boxes::{self, Area, Corner, Shape};
use warsha_term::engine::Size;
use warsha_term::frame::{Cursor, CursorKind, Frame, Row, Run, Style, Underline};

use super::Terminal;
use crate::config::Config;
use crate::{measure, ui};

/// The first one that is there. The first comes with the app, and the last with every Windows.
const FONTS: [&str; 3] = [ui::TERMINAL_FONT, "Cascadia Mono", "Consolas"];
const LAST: &str = FONTS[2];
/// How much of the accent lies behind selected text.
const SELECTION: f32 = 0.35;
/// And behind all places of the text that the user searches for.
const FOUND: f32 = 0.2;

/// What the settings say about text.
#[derive(Clone, Default, PartialEq)]
struct Look {
    /// It may not be installed.
    font: String,
    size: Pixels,
    /// Around the cells.
    padding: Pixels,
    /// Of a row, compared with the font.
    height: f32,
    /// Whether signs such as `!=` are drawn as one.
    ligatures: bool,
    is_thicker: bool,
    cursor_blinks: bool,
}

impl Look {
    fn get(cx: &App) -> Self {
        let settings = Config::terminal(cx);
        Self {
            font: settings.font.clone(),
            size: px(settings.font_size.into()),
            padding: px(settings.padding.into()),
            height: 1.0 + f32::from(settings.line_height) / 100.0,
            ligatures: settings.ligatures,
            is_thicker: settings.thicker_text,
            cursor_blinks: settings.cursor_blinks,
        }
    }
}

/// The place of the cells on the screen, and the text of the last picture.
#[derive(Default)]
pub struct Grid {
    font: Option<Font>,
    look: Look,
    scale: f32,
    cell: gpui_kit::Size<Pixels>,
    origin: Point<Pixels>,
    /// With the border around the cells.
    bounds: Bounds<Pixels>,
    cursor: Bounds<Pixels>,
    rows: Vec<(Arc<Row>, Vec<Text>)>,
}

struct Text {
    col: u16,
    drawn: Drawn,
}

enum Drawn {
    Line(Box<ShapedLine>),
    /// From the upper left corner of the cell.
    Shapes(Vec<PaintQuad>),
}

impl Grid {
    pub fn cell_height(&self) -> Pixels {
        self.cell.height.max(px(1.0))
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.bounds
    }

    /// Where the cursor is, for the window of an input method.
    pub fn cursor(&self) -> Bounds<Pixels> {
        self.cursor
    }

    pub fn cell_at(&self, position: Point<Pixels>) -> (u16, u16) {
        let place = position - self.origin;
        let cell = |at: Pixels, size: Pixels| (at / size.max(px(1.0))).clamp(0.0, 9999.0) as u16;
        (
            cell(place.x, self.cell.width),
            cell(place.y, self.cell.height),
        )
    }

    /// A place in cells, from the corner of the picture. It can lie outside.
    pub fn place_at(&self, position: Point<Pixels>) -> (f32, i32) {
        let place = position - self.origin;
        (
            place.x / self.cell.width.max(px(1.0)),
            (place.y / self.cell_height()).floor() as i32,
        )
    }

    /// How many lines to scroll at once while the mouse selects above or below the cells. More
    /// when it is further away, and none when it is near them.
    pub fn lines_beside(&self, position: Point<Pixels>, rows: u16) -> i32 {
        let near = px(10.0);
        let end = self.origin.y + self.cell.height * f32::from(rows);
        let (sign, distance) = if position.y < self.origin.y - near {
            (1, self.origin.y - position.y)
        } else if position.y > end + near {
            (-1, position.y - end)
        } else {
            return 0;
        };
        sign * (distance / self.cell_height()).ceil().clamp(1.0, 10.0) as i32
    }

    /// Measures the font again after a change in the settings, and when the window moves to a
    /// screen with another scale.
    fn measure(&mut self, look: Look, window: &mut Window) {
        let scale = window.scale_factor();
        if self.font.is_some() && self.scale == scale && self.look == look {
            return;
        }
        let text = window.text_system();
        let installed = text.all_font_names();
        // A person can have written the name in the settings.
        let named = |name: &str| {
            installed
                .iter()
                .find(|font| font.eq_ignore_ascii_case(name))
        };
        let [first, second, last] = FONTS;
        let wanted = [look.font.as_str(), first, second, last];
        let family = wanted.into_iter().find_map(named);
        let family = family.map_or(LAST, String::as_str);
        let mut font = font(family.to_owned());
        if !look.ligatures {
            font.features = FontFeatures::disable_ligatures();
        }
        let id = text.resolve_font(&font);
        // Whole pixels of the screen keep box lines without gaps.
        let whole = |length: Pixels| px((f32::from(length) * scale).round().max(1.0) / scale);
        let height = text.ascent(id, look.size) + text.descent(id, look.size).abs();
        let height = height * look.height;
        self.cell = size(whole(text.layout_width(id, look.size, 'M')), whole(height));
        self.font = Some(font);
        self.scale = scale;
        self.look = look;
        self.rows.clear();
    }

    /// The nearest whole pixels of the screen, so that letters and box lines stay sharp.
    fn whole(&self, place: Point<Pixels>) -> Point<Pixels> {
        let scale = self.scale.max(0.1);
        place.map(|length| px((f32::from(length) * scale).round() / scale))
    }

    fn place(&self, col: u16, row: u16) -> Point<Pixels> {
        point(
            self.origin.x + self.cell.width * f32::from(col),
            self.origin.y + self.cell.height * f32::from(row),
        )
    }

    fn area(&self, col: u16, row: u16, cells: u16) -> Bounds<Pixels> {
        Bounds::new(
            self.place(col, row),
            size(self.cell.width * f32::from(cells), self.cell.height),
        )
    }

    fn shape(&self, text: &str, style: &Style, window: &mut Window) -> ShapedLine {
        let mut font = self.font.clone().unwrap_or_else(|| font(LAST));
        if style.bold {
            font.weight = FontWeight::BOLD;
        }
        if style.italic {
            font.style = FontStyle::Italic;
        }
        let run = TextRun {
            len: text.len(),
            font,
            color: color(style.color),
            background_color: None,
            underline: (style.underline != Underline::None).then(|| UnderlineStyle {
                thickness: px(1.0),
                color: Some(color(style.underline_color)),
                wavy: style.underline == Underline::Curly,
            }),
            strikethrough: style.strikeout.then(|| StrikethroughStyle {
                thickness: px(1.0),
                color: Some(color(style.color)),
            }),
        };
        // One character can have several glyphs; only plain text has one for each cell.
        let width = text.is_ascii().then_some(self.cell.width);
        let text = SharedString::from(text.to_owned());
        window
            .text_system()
            .shape_line(text, self.look.size, &[run], width)
    }

    /// Lines and blocks that the font would draw with gaps.
    fn shapes(&self, run: &Run) -> Option<Vec<PaintQuad>> {
        let mut letters = run.text.chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            return None;
        };
        if run.style.underline != Underline::None || run.style.strikeout {
            return None;
        }
        let pixels = |length: Pixels| (f32::from(length) * self.scale).round() as u16;
        let (width, height) = (pixels(self.cell.width), pixels(self.cell.height));
        let thin = pixels(self.look.size / 14.0).max(1);
        let shapes = boxes::shapes(letter, width, height, thin)?;
        let length = |pixels: u16| px(f32::from(pixels) / self.scale.max(0.1));
        let bounds = |area: Area| {
            Bounds::new(
                point(length(area.x), length(area.y)),
                size(length(area.width), length(area.height)),
            )
        };
        let tint = color(run.style.color);
        let draw = |shape| match shape {
            Shape::Fill(area) => fill(bounds(area), tint),
            Shape::Shade(part) => fill(
                Bounds::new(Point::default(), self.cell),
                tint.opacity(f32::from(part) / 255.0),
            ),
            Shape::Round { area, corner } => {
                let mut quad = fill(bounds(area), gpui_kit::transparent_black());
                quad.border_color = tint;
                // GPUI cuts a corner in the middle of the quad. With more than this, it is seen.
                let round = length(area.width.min(area.height)) * 0.7;
                let line = length(thin.min(width.min(height) / 3).max(1));
                let (radii, borders) = (&mut quad.corner_radii, &mut quad.border_widths);
                match corner {
                    Corner::TopLeft => radii.top_left = round,
                    Corner::TopRight => radii.top_right = round,
                    Corner::BottomRight => radii.bottom_right = round,
                    Corner::BottomLeft => radii.bottom_left = round,
                }
                match corner {
                    Corner::TopLeft | Corner::TopRight => borders.top = line,
                    Corner::BottomLeft | Corner::BottomRight => borders.bottom = line,
                }
                match corner {
                    Corner::TopLeft | Corner::BottomLeft => borders.left = line,
                    Corner::TopRight | Corner::BottomRight => borders.right = line,
                }
                quad
            }
        };
        Some(shapes.into_iter().map(draw).collect())
    }

    /// Only rows that changed are shaped again.
    fn shape_rows(&mut self, frame: &Frame, window: &mut Window) {
        self.rows.truncate(frame.rows.len());
        for (at, row) in frame.rows.iter().enumerate() {
            if self
                .rows
                .get(at)
                .is_some_and(|(shaped, _)| Arc::ptr_eq(shaped, row))
            {
                continue;
            }
            let shape = |run: &Run| Text {
                col: run.col,
                drawn: match self.shapes(run) {
                    Some(shapes) => Drawn::Shapes(shapes),
                    None => Drawn::Line(Box::new(self.shape(&run.text, &run.style, window))),
                },
            };
            let texts = row.runs.iter().map(shape).collect();
            let row = (Arc::clone(row), texts);
            match self.rows.get_mut(at) {
                Some(place) => *place = row,
                None => self.rows.push(row),
            }
        }
    }
}

/// How far beside itself thicker text is drawn once more.
const THICKER: Pixels = px(0.4);

/// Everything to paint, in this order.
#[derive(Default)]
pub struct Picture {
    began: Option<Instant>,
    blocks: Vec<PaintQuad>,
    /// Lines and blocks that programs draw with letters.
    shapes: Vec<PaintQuad>,
    texts: Vec<(Point<Pixels>, ShapedLine)>,
    cursor: Vec<PaintQuad>,
    /// The letter on a full cursor, and what an input method shows.
    on_top: Vec<(Point<Pixels>, ShapedLine)>,
}

pub struct TerminalElement {
    terminal: Entity<Terminal>,
}

impl TerminalElement {
    pub fn new(terminal: Entity<Terminal>) -> Self {
        Self { terminal }
    }
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = Picture;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = LayoutStyle::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Picture {
        let began = Instant::now();
        let mut picture = self.terminal.update(cx, |terminal, cx| {
            terminal.is_drawn = true;
            terminal.grid.measure(Look::get(cx), window);
            let padding = terminal.grid.look.padding;
            terminal.grid.origin = terminal.grid.whole(bounds.origin + point(padding, padding));
            terminal.grid.bounds = bounds;
            terminal.fit(cells(bounds, &terminal.grid));
            let frame = terminal.engine().frame();
            terminal.show_held_later(cx);
            terminal.grid.shape_rows(&frame, window);
            let is_focused = terminal.focus.is_focused(window) && window.is_window_active();
            let accent = ui::Colors::get(cx).accent;
            let mut picture = picture(terminal, &frame, bounds, is_focused, accent, window);
            let blinks = is_focused && terminal.grid.look.cursor_blinks;
            let blinks = blinks && !picture.cursor.is_empty();
            // What an input method shows stays.
            match frame
                .cursor
                .filter(|_| blinks && terminal.composing.is_empty())
            {
                Some(cursor) => {
                    if !terminal.blink((cursor.col, cursor.row), cx) {
                        picture.cursor.clear();
                        picture.on_top.clear();
                    }
                }
                None => terminal.stop_blinking(),
            }
            picture
        });
        picture.began = Some(began);
        picture
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        picture: &mut Picture,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.terminal.read(cx).focus.clone();
        let handler = ElementInputHandler::new(bounds, self.terminal.clone());
        window.handle_input(&focus, handler, cx);
        Terminal::follow_mouse(&self.terminal, window);
        let grid = &self.terminal.read(cx).grid;
        let (height, is_thicker) = (grid.cell.height, grid.look.is_thicker);
        let mut write = |texts: &[(Point<Pixels>, ShapedLine)], window: &mut Window| {
            for (place, line) in texts {
                // A letter that cannot be drawn is not worth more than its own absence.
                let _ = line.paint(*place, height, TextAlign::Left, None, window, cx);
                let mut glyphs = line.runs.iter().flat_map(|run| &run.glyphs);
                // A picture would be seen twice.
                if is_thicker && !glyphs.any(|glyph| glyph.is_emoji) {
                    // Works for each font, also for one without a thicker kind.
                    let beside = point(place.x + THICKER, place.y);
                    let _ = line.paint(beside, height, TextAlign::Left, None, window, cx);
                }
            }
        };
        for block in picture.blocks.drain(..).chain(picture.shapes.drain(..)) {
            window.paint_quad(block);
        }
        write(&picture.texts, window);
        for block in picture.cursor.drain(..) {
            window.paint_quad(block);
        }
        write(&picture.on_top, window);
        if let Some(began) = picture.began {
            measure::painted(began);
        }
    }
}

/// How many cells there is room for.
fn cells(bounds: Bounds<Pixels>, grid: &Grid) -> Size {
    let room = |length: Pixels, cell: Pixels| {
        ((length - grid.look.padding * 2.0) / cell).clamp(1.0, 9999.0) as u16
    };
    let pixels = |length: Pixels| (f32::from(length) * grid.scale).round() as u16;
    Size {
        cols: room(bounds.size.width, grid.cell.width),
        rows: room(bounds.size.height, grid.cell.height),
        cell_width: pixels(grid.cell.width),
        cell_height: pixels(grid.cell.height),
    }
}

fn picture(
    terminal: &mut Terminal,
    frame: &Frame,
    bounds: Bounds<Pixels>,
    is_focused: bool,
    accent: Hsla,
    window: &mut Window,
) -> Picture {
    let mut picture = Picture::default();
    picture.blocks.push(fill(bounds, rgb(frame.background)));
    for (at, (row, texts)) in terminal.grid.rows.iter().enumerate() {
        let at = at as u16;
        for block in &row.blocks {
            picture.blocks.push(fill(
                terminal.grid.area(block.col, at, block.cells),
                rgb(block.color),
            ));
        }
        for text in texts {
            let place = terminal.grid.place(text.col, at);
            match &text.drawn {
                Drawn::Line(line) => picture.texts.push((place, ShapedLine::clone(line))),
                Drawn::Shapes(shapes) => picture.shapes.extend(placed(shapes, place)),
            }
        }
    }
    let found = frame.found.iter().map(|cells| (cells, FOUND));
    let selected = frame.selected.iter().map(|cells| (cells, SELECTION));
    for (cells, part) in found.chain(selected) {
        let area = terminal.grid.area(cells.col, cells.row, cells.cells);
        picture.blocks.push(fill(area, accent.opacity(part)));
    }
    for cells in terminal.pointing.cells() {
        let area = terminal.grid.area(cells.col, cells.row, cells.cells);
        let thin = px(1.0);
        let place = point(area.origin.x, area.origin.y + area.size.height - thin);
        let line = Bounds::new(place, size(area.size.width, thin));
        picture.shapes.push(fill(line, accent));
    }
    let Some(cursor) = frame.cursor else {
        return picture;
    };
    let area = terminal.grid.area(cursor.col, cursor.row, cursor.cells);
    terminal.grid.cursor = area;
    if !terminal.composing.is_empty() {
        let style = Style {
            color: cursor.color,
            bold: false,
            italic: false,
            strikeout: false,
            underline: Underline::Single,
            underline_color: cursor.color,
        };
        let line = terminal.grid.shape(&terminal.composing, &style, window);
        let behind = Bounds::new(area.origin, size(line.width(), area.size.height));
        picture.cursor.push(fill(behind, rgb(frame.background)));
        picture.on_top.push((area.origin, line));
        return picture;
    }
    let thin = px(2.0);
    let mut letter_shapes = Vec::new();
    let shape = match cursor.kind {
        CursorKind::Hidden => return picture,
        _ if !is_focused => outline(area, rgb(cursor.color), BorderStyle::Solid),
        CursorKind::HollowBlock => outline(area, rgb(cursor.color), BorderStyle::Solid),
        CursorKind::Block => {
            if let Some((letter, style)) = letter_at(frame, &cursor) {
                let style = Style {
                    color: frame.background,
                    ..style
                };
                let run = Run {
                    col: cursor.col,
                    cells: cursor.cells,
                    text: letter,
                    style,
                };
                if let Some(shapes) = terminal.grid.shapes(&run) {
                    letter_shapes = placed(&shapes, area.origin).collect();
                } else {
                    let line = terminal.grid.shape(&run.text, &run.style, window);
                    picture.on_top.push((area.origin, line));
                }
            }
            fill(area, rgb(cursor.color))
        }
        CursorKind::Beam => fill(
            Bounds::new(area.origin, size(thin, area.size.height)),
            rgb(cursor.color),
        ),
        CursorKind::Underline => {
            let place = point(area.origin.x, area.origin.y + area.size.height - thin);
            fill(
                Bounds::new(place, size(area.size.width, thin)),
                rgb(cursor.color),
            )
        }
    };
    picture.cursor.push(shape);
    picture.cursor.append(&mut letter_shapes);
    picture
}

fn placed(shapes: &[PaintQuad], place: Point<Pixels>) -> impl Iterator<Item = PaintQuad> {
    shapes.iter().map(move |shape| {
        let mut shape = shape.clone();
        shape.bounds.origin += place;
        shape
    })
}

fn letter_at(frame: &Frame, cursor: &Cursor) -> Option<(String, Style)> {
    let runs = &frame.rows.get(usize::from(cursor.row))?.runs;
    let run = runs
        .iter()
        .find(|run| (run.col..run.col + run.cells).contains(&cursor.col))?;
    let letter = if run.text.is_ascii() {
        let at = usize::from(cursor.col - run.col);
        run.text.get(at..=at)?.to_owned()
    } else {
        run.text.clone()
    };
    Some((letter, run.style))
}

fn color(value: u32) -> Hsla {
    rgb(value).into()
}
