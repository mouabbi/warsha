//! One terminal: output bytes go in, and answers, events and a picture come out.
//!
//! It does not know where the bytes come from, so local shells and hc use it in the same way.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use alacritty_terminal::Term;
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::{Config, Osc52, TermMode};
use alacritty_terminal::vte::ansi::{Processor, Rgb as EngineRgb};

use crate::frame::{Frame, Painter, Palette};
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
    /// Within what the engine and Windows can handle.
    pub fn clamped(self) -> Self {
        Self {
            cols: self.cols.clamp(2, 2000),
            rows: self.rows.clamp(1, 1000),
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

impl EventListener for Events {
    fn send_event(&self, event: Event) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }
}

pub struct Engine {
    term: Term<Events>,
    parser: Processor,
    /// The start of a character that is not complete yet.
    cut: Vec<u8>,
    status: StatusReader,
    events: Events,
    size: Size,
    palette: Palette,
    painter: Painter,
}

impl Engine {
    /// `history` is the number of lines kept above the screen.
    pub fn new(size: Size, history: usize, palette: Palette) -> Self {
        let size = size.clamped();
        let events = Events::default();
        let config = Config {
            scrolling_history: history,
            // A program may not read or write the clipboard (SPEC.md, section 10).
            osc52: Osc52::Disabled,
            ..Config::default()
        };
        Self {
            term: Term::new(config, &size, events.clone()),
            parser: Processor::new(),
            cut: Vec::new(),
            status: StatusReader::new(),
            events,
            size,
            palette,
            painter: Painter::default(),
        }
    }

    /// Reads output of the program, cut anywhere.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Happened> {
        let mut happened = Vec::new();
        // Before the engine: programs take an answer of the engine that comes first as "no".
        self.status.read(bytes, |event| {
            if event == StatusEvent::SupportQuery {
                happened.push(Happened::Reply(SUPPORT_REPLY.to_vec()));
            } else {
                happened.push(Happened::Status(event));
            }
        });
        // vte 0.15 loses the letter after a character that comes in two pieces, so give it
        // whole characters only.
        let mut whole = std::mem::take(&mut self.cut);
        whole.extend_from_slice(bytes);
        self.cut = whole.split_off(whole.len() - cut_len(&whole));
        self.parser.advance(&mut self.term, &whole);
        self.collect(&mut happened);
        happened
    }

    /// While a program holds its picture back until it is complete, the time to show it anyway.
    /// Call [`show_held`](Self::show_held) then.
    pub fn held_until(&self) -> Option<Instant> {
        self.parser.sync_timeout().sync_timeout()
    }

    pub fn show_held(&mut self) -> Vec<Happened> {
        self.parser.stop_sync(&mut self.term);
        let mut happened = Vec::new();
        self.collect(&mut happened);
        happened
    }

    fn collect(&mut self, happened: &mut Vec<Happened>) {
        let events =
            std::mem::take(&mut *self.events.0.lock().unwrap_or_else(PoisonError::into_inner));
        happened.extend(events.into_iter().filter_map(|event| match event {
            Event::PtyWrite(text) => Some(Happened::Reply(text.into_bytes())),
            Event::ColorRequest(index, format) => {
                let color = self.palette.number(self.term.colors(), index)?;
                let [_, r, g, b] = color.to_be_bytes();
                Some(Happened::Reply(format(EngineRgb { r, g, b }).into_bytes()))
            }
            Event::TextAreaSizeRequest(format) => {
                let size = WindowSize {
                    num_lines: self.size.rows,
                    num_cols: self.size.cols,
                    cell_width: self.size.cell_width,
                    cell_height: self.size.cell_height,
                };
                Some(Happened::Reply(format(size).into_bytes()))
            }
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

    /// The picture now. Rows that did not change since the last one are the same `Arc`.
    pub fn frame(&mut self) -> Frame {
        self.painter.paint(&mut self.term, &self.palette)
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
