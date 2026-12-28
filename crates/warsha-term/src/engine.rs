//! One terminal: output bytes go in, and answers, events and a picture come out.
//!
//! It does not know where the bytes come from, so local shells and hc use it in the same way.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::Point;
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::{Config, Osc52, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Processor};

use crate::frame::{CursorKind, Frame, Painter, Palette};
use crate::guard::{Budget, Guard};
use crate::keys::{self, Mods};
use crate::select::BETWEEN_WORDS;
use crate::status::{SUPPORT_REPLY, StatusEvent, StatusReader};

/// What came out of the output of a program, in the order to handle it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happened {
    /// The terminal's own answer. Write it to the program at once, as automatic input.
    Reply(Vec<u8>),
    Status(StatusEvent),
    /// A new title. `None` goes back to the default one.
    Title(Option<String>),
    Bell,
}

/// The size in cells, and the size of a cell in pixels for programs that ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Size {
    /// Within what the engine and Windows can handle. More than an 8K screen has, but not so much
    /// that clearing it often takes seconds.
    pub fn clamped(self) -> Self {
        Self {
            cols: self.cols.clamp(2, 1000),
            rows: self.rows.clamp(1, 500),
            ..self
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.rows.into()
    }

    fn columns(&self) -> usize {
        self.cols.into()
    }
}

/// The engine tells its events here while it reads output.
#[derive(Clone, Default)]
pub(crate) struct Events(Arc<Mutex<Vec<Event>>>);

impl Events {
    pub(crate) fn add(&self, event: Event) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }

    fn clear(&self) {
        let mut events = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        events.clear();
    }
}

impl EventListener for Events {
    fn send_event(&self, event: Event) {
        self.add(event);
    }
}

/// Output is read in pieces of this many bytes, so that limits hold inside a large one too.
const PIECE: usize = 4096;

pub struct Engine {
    pub(crate) term: Term<Events>,
    parser: Processor,
    /// The start of a character that is not complete yet.
    cut: Vec<u8>,
    status: StatusReader,
    budget: Budget,
    events: Events,
    size: Size,
    palette: Palette,
    painter: Painter,
    history: usize,
    /// What the user searches for.
    pub(crate) finder: Option<RegexSearch>,
    /// The place of the bracket that a double click took.
    pub(crate) bracket: Option<Point>,
}

impl Engine {
    /// `history` is the number of lines kept above the screen.
    pub fn new(size: Size, history: usize, palette: Palette) -> Self {
        let size = size.clamped();
        let events = Events::default();
        let config = config(history, CursorShape::default());
        Self {
            term: Term::new(config, &size, events.clone()),
            parser: Processor::new(),
            cut: Vec::new(),
            status: StatusReader::new(),
            budget: Budget::new(size),
            events,
            size,
            palette,
            painter: Painter::default(),
            history,
            bracket: None,
            finder: None,
        }
    }

    /// The cursor while the program does not choose one.
    pub fn set_cursor(&mut self, kind: CursorKind) {
        let shape = match kind {
            CursorKind::Block => CursorShape::Block,
            CursorKind::HollowBlock => CursorShape::HollowBlock,
            CursorKind::Underline => CursorShape::Underline,
            CursorKind::Beam => CursorShape::Beam,
            CursorKind::Hidden => CursorShape::Hidden,
        };
        self.term.set_options(config(self.history, shape));
        // The engine tells the title again. It is not from the program.
        self.events.clear();
    }

    /// Reads output of the program, cut anywhere.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Happened> {
        let mut happened = Vec::new();
        for piece in bytes.chunks(PIECE) {
            self.feed_piece(piece, &mut happened);
        }
        happened
    }

    fn feed_piece(&mut self, bytes: &[u8], happened: &mut Vec<Happened>) {
        let was_skipping = self.status.is_skipping();
        // Before the engine: programs take an answer of the engine that comes first as "no".
        self.status.read(bytes, |event| {
            if event == StatusEvent::SupportQuery {
                happened.push(Happened::Reply(SUPPORT_REPLY.to_vec()));
            } else {
                happened.push(Happened::Status(event));
            }
        });
        // The engine would keep all of an endless sequence.
        if was_skipping && self.status.is_skipping() {
            self.cut.clear();
            // It can be the start of the end, `ESC \`, whose other half comes next.
            if bytes.last() == Some(&0x1b) {
                let (parser, mut guard) = self.guarded();
                parser.advance(&mut guard, b"\x1b");
                self.collect(happened);
            }
            return;
        }
        // vte 0.15 loses the letter after a character that comes in two pieces, so give it
        // whole characters only.
        let mut whole = std::mem::take(&mut self.cut);
        whole.extend_from_slice(bytes);
        self.cut = whole.split_off(whole.len() - cut_len(&whole));
        self.budget.add(whole.len());
        let (parser, mut guard) = self.guarded();
        parser.advance(&mut guard, &whole);
        self.collect(happened);
    }

    fn guarded(&mut self) -> (&mut Processor, Guard<'_>) {
        let guard = Guard {
            term: &mut self.term,
            events: &self.events,
            budget: &mut self.budget,
            palette: &self.palette,
            size: self.size,
        };
        (&mut self.parser, guard)
    }

    /// While a program holds its picture back until it is complete, the time to show it anyway.
    /// Call [`show_held`](Self::show_held) then.
    pub fn held_until(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    pub fn show_held(&mut self) -> Vec<Happened> {
        let (parser, mut guard) = self.guarded();
        parser.stop_sync(&mut guard);
        let mut happened = Vec::new();
        self.collect(&mut happened);
        happened
    }

    /// After each output that the engine read.
    fn collect(&mut self, happened: &mut Vec<Happened>) {
        // When a part of the screen scrolls while the user reads the history, the engine goes
        // further up than there are lines, and fails later. This brings it back.
        self.term.scroll_display(Scroll::Delta(0));
        let events =
            std::mem::take(&mut *self.events.0.lock().unwrap_or_else(PoisonError::into_inner));
        happened.extend(events.into_iter().filter_map(|event| match event {
            Event::PtyWrite(text) => Some(Happened::Reply(text.into_bytes())),
            Event::Title(title) => Some(Happened::Title(Some(title))),
            Event::ResetTitle => Some(Happened::Title(None)),
            Event::Bell => Some(Happened::Bell),
            _ => None,
        }));
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// Returns the size that is used, for the program.
    pub fn resize(&mut self, size: Size) -> Size {
        let size = size.clamped();
        if (size.cols, size.rows) != (self.size.cols, self.size.rows) {
            self.term.resize(size);
        }
        self.size = size;
        size
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
        self.painter = Painter::default();
    }

    /// Scrolls the history. More lines are further up.
    pub fn scroll(&mut self, lines: i32) {
        self.term.scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to_end(&mut self) {
        self.term.scroll_display(Scroll::Bottom);
    }

    /// The modes that decide how keys, wheel and pasted text are sent.
    pub fn mode(&self) -> TermMode {
        *self.term.mode()
    }

    /// Whether the mouse belongs to the program. With Shift it selects text instead, and so it does
    /// in the history, which the program does not know.
    pub fn wants_mouse(&self, mods: Mods) -> bool {
        let is_scrolled = self.term.grid().display_offset() > 0;
        !is_scrolled && keys::wants_mouse(mods, self.mode())
    }

    /// The picture now. Rows that did not change since the last one are the same `Arc`.
    pub fn frame(&mut self) -> Frame {
        let mut frame = self.painter.paint(&mut self.term, &self.palette);
        frame.selected = self.selected();
        frame.found = self.found();
        frame
    }
}

fn config(history: usize, shape: CursorShape) -> Config {
    Config {
        scrolling_history: history,
        // A program may not read or write the clipboard (SPEC.md, section 10).
        osc52: Osc52::Disabled,
        semantic_escape_chars: BETWEEN_WORDS.to_owned(),
        default_cursor_style: CursorStyle {
            shape,
            blinking: false,
        },
        ..Config::default()
    }
}

/// The number of bytes at the end that are the start of a longer character.
fn cut_len(bytes: &[u8]) -> usize {
    (1..=bytes.len().min(3))
        .find(|len| {
            let end = &bytes[bytes.len() - len..];
            std::str::from_utf8(end)
                .is_err_and(|error| error.valid_up_to() == 0 && error.error_len().is_none())
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line};
    use proptest::prelude::*;

    use super::*;

    /// At least one for each function of the handler that changes the screen or answers.
    const SEQUENCES: &[&str] = &[
        "\x1b#8",
        "\x1b[3;4H",
        "\x1b[2d",
        "\x1b[5G",
        "\x1b[2@",
        "\x1b[A",
        "\x1b[2B",
        "\x1b[2C",
        "\x1b[D",
        "\x1b[c",
        "\x1b[>c",
        "\x1b[?u",
        "\x1b[>1u",
        "\x1b[<u",
        "\x1b[=5;1u",
        "\x1b[5n",
        "\x1b[6n",
        "\x1b[2E",
        "\x1b[F",
        "\t",
        "\x08",
        "\r",
        "\n",
        "\x07",
        "\x1a",
        "\x1bE",
        "\x1bH",
        "\x1b[2S",
        "\x1b[T",
        "\x1b[L",
        "\x1b[2M",
        "\x1b[3X",
        "\x1b[2P",
        "\x1b[Z",
        "\x1b[I",
        "\x1b7",
        "\x1b8",
        "\x1b[K",
        "\x1b[1K",
        "\x1b]4;1;#010203\x07",
        "\x1b]104;1\x07",
        "\x1b[J",
        "\x1b[2J",
        "\x1b[3J",
        "\x1b[g",
        "\x1b[3g",
        "\x1bc",
        "\x1bM",
        "\x1b]8;id=1;http://a\x07",
        "\x1b]8;;\x07",
        "\x1b[1;4;31m",
        "\x1b[7m",
        "\x1b[m",
        "\x1b[?1049h",
        "\x1b[?1049l",
        "\x1b[?6h",
        "\x1b[?6l",
        "\x1b[?7l",
        "\x1b[?7h",
        "\x1b[?25l",
        "\x1b[?2004$p",
        "\x1b[4h",
        "\x1b[4l",
        "\x1b[20h",
        "\x1b[4$p",
        "\x1b[2;4r",
        "\x1b[r",
        "\x1b=",
        "\x1b>",
        "\x1b(0",
        "\x1b(B",
        "\x0e",
        "\x0f",
        "\x1b)0",
        "\x1b[3 q",
        "\x1b[0 q",
        "\x1b]0;title\x07",
        "\x1b[22t",
        "\x1b[23t",
        "\x1b[18t",
        "\x1b[3b",
        "\x1b[?2026h",
        "\x1b[?2026l",
        "\x1b]50;CursorShape=1\x07",
        "a",
        "bc d",
        "é",
        "漢",
        "e\u{301}",
        "👩\u{200d}💻",
    ];

    fn size() -> Size {
        Size {
            cols: 9,
            rows: 5,
            cell_width: 8,
            cell_height: 16,
        }
    }

    fn palette() -> Palette {
        Palette {
            foreground: 1,
            background: 2,
            cursor: 3,
            ansi: [4; 16],
            keep_readable: false,
        }
    }

    fn cells(term: &Term<Events>) -> String {
        let lines = term.topmost_line().0..=term.bottommost_line().0;
        let cells = lines.flat_map(|line| (0..term.columns()).map(move |column| (line, column)));
        let cells: Vec<_> = cells
            .map(|(line, column)| &term.grid()[Line(line)][Column(column)])
            .collect();
        let cursor = (term.grid().cursor.point, term.cursor_style(), term.mode());
        format!("{cursor:?} {:?} {cells:?}", term.colors()[1])
    }

    proptest! {
        /// The guard only stops what is too much.
        #[test]
        fn the_guard_changes_nothing_else(picks in prop::collection::vec(prop::sample::select(SEQUENCES), 1..60)) {
            let output = picks.concat();
            let mut engine = Engine::new(size(), 20, palette());
            let answers = engine.feed(output.as_bytes());
            let events = Events::default();
            let config = Config { scrolling_history: 20, osc52: Osc52::Disabled, ..Config::default() };
            let mut term = Term::new(config, &size(), events.clone());
            let mut parser: Processor = Processor::new();
            parser.advance(&mut term, output.as_bytes());
            prop_assert_eq!(cells(&engine.term), cells(&term));
            let mut expected = Vec::new();
            for event in events.0.lock().unwrap().drain(..) {
                expected.extend(match event {
                    Event::PtyWrite(text) => Some(Happened::Reply(text.into_bytes())),
                    Event::Title(title) => Some(Happened::Title(Some(title))),
                    Event::ResetTitle => Some(Happened::Title(None)),
                    Event::Bell => Some(Happened::Bell),
                    _ => None,
                });
            }
            let answers: Vec<_> = answers.into_iter().filter(|a| !matches!(a, Happened::Status(_))).collect();
            prop_assert_eq!(answers, expected);
        }
    }
}
