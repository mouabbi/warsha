//! Stands before the engine, so that a little output cannot take much memory or time, and answers
//! some questions better.

use alacritty_terminal::Term;
use alacritty_terminal::event::Event;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{
    Attr, CharsetIndex, ClearMode, CursorShape, CursorStyle, Handler, Hyperlink, KeyboardModes,
    KeyboardModesApplyBehavior, LineClearMode, Mode, NamedPrivateMode, PrivateMode, Rgb,
    StandardCharset, TabulationClearMode,
};
use unicode_width::UnicodeWidthChar;

use crate::engine::{Events, Size};
use crate::frame::Palette;

/// Enough for every script. One cell could collect millions of marks otherwise.
const MOST_MARKS: usize = 16;
/// The engine keeps up to 4096 older titles.
const LONGEST_TITLE: usize = 512;
/// Cells keep their link. Browsers do not open longer ones either.
pub(crate) const LONGEST_LINK: usize = 2083;
/// `ESC [ 65535 b` repeats a letter 65535 times. This many letters for each byte of output are
/// enough for lines across a wide screen.
const LETTERS_PER_BYTE: usize = 64;
/// For output that the engine held back and reads at once.
const MOST_LETTERS: usize = 16 * 1024 * 1024;

const BLINKING: PrivateMode = PrivateMode::Named(NamedPrivateMode::BlinkingCursor);

/// How many letters may still come.
#[derive(Debug)]
pub(crate) struct Budget(usize);

impl Budget {
    /// The first line can be the longest.
    pub(crate) fn new(size: Size) -> Self {
        Self(usize::from(size.cols) * usize::from(size.rows))
    }

    pub(crate) fn add(&mut self, bytes: usize) {
        self.0 = (self.0 + bytes * LETTERS_PER_BYTE).min(MOST_LETTERS);
    }
}

pub(crate) struct Guard<'a> {
    pub(crate) term: &'a mut Term<Events>,
    pub(crate) events: &'a Events,
    pub(crate) budget: &'a mut Budget,
    pub(crate) palette: &'a Palette,
    pub(crate) size: Size,
}

impl Guard<'_> {
    /// Whether the cell that the next mark would go to has room. The engine finds the cell in the
    /// same way.
    fn has_room_for_mark(&self) -> bool {
        let grid = self.term.grid();
        let mut column = grid.cursor.point.column;
        if !grid.cursor.input_needs_wrap {
            column.0 = column.0.saturating_sub(1);
        }
        let row = &grid[grid.cursor.point.line];
        if row[column].flags.contains(Flags::WIDE_CHAR_SPACER) {
            column.0 = column.0.saturating_sub(1);
        }
        row[column].zerowidth().map_or(0, <[char]>::len) < MOST_MARKS
    }
}

macro_rules! pass_on {
    ($(fn $name:ident($($argument:ident: $kind:ty),*);)*) => {
        $(fn $name(&mut self, $($argument: $kind),*) {
            Handler::$name(self.term, $($argument),*);
        })*
    };
}

/// All functions that `Term` has. A test in `engine` compares the result with and without this.
impl Handler for Guard<'_> {
    fn input(&mut self, c: char) {
        let Some(left) = self.budget.0.checked_sub(1) else {
            return;
        };
        self.budget.0 = left;
        if c.is_ascii() || c.width() != Some(0) || self.has_room_for_mark() {
            self.term.input(c);
        }
    }

    fn set_title(&mut self, title: Option<String>) {
        self.term.set_title(title.map(|mut title| {
            title.truncate(title.floor_char_boundary(LONGEST_TITLE));
            title
        }));
    }

    fn set_hyperlink(&mut self, link: Option<Hyperlink>) {
        let fits = |link: &Hyperlink| {
            link.uri.len() <= LONGEST_LINK
                && link.id.as_ref().is_none_or(|id| id.len() <= LONGEST_TITLE)
        };
        self.term.set_hyperlink(link.filter(fits));
    }

    // Blinking is for the user to choose, and the engine would keep the shape of now for the program.
    fn set_private_mode(&mut self, mode: PrivateMode) {
        if mode != BLINKING {
            self.term.set_private_mode(mode);
        }
    }

    fn unset_private_mode(&mut self, mode: PrivateMode) {
        if mode != BLINKING {
            self.term.unset_private_mode(mode);
        }
    }

    fn report_private_mode(&mut self, mode: PrivateMode) {
        if mode == BLINKING {
            let answer = "\x1b[?12;2$y".to_owned();
            self.events.add(Event::PtyWrite(answer));
        } else {
            self.term.report_private_mode(mode);
        }
    }

    /// Answered now: the program can change the color with its next letters.
    fn dynamic_color_sequence(&mut self, prefix: String, index: usize, end: &str) {
        if let Some(color) = self.palette.number(self.term.colors(), index) {
            let [_, r, g, b] = color.to_be_bytes();
            self.events.add(Event::PtyWrite(format!(
                "\x1b]{prefix};rgb:{r:02x}{r:02x}/{g:02x}{g:02x}/{b:02x}{b:02x}{end}"
            )));
        }
    }

    /// The engine counts in 16 bits.
    fn text_area_size_pixels(&mut self) {
        let height = u32::from(self.size.rows) * u32::from(self.size.cell_height);
        let width = u32::from(self.size.cols) * u32::from(self.size.cell_width);
        self.events
            .add(Event::PtyWrite(format!("\x1b[4;{height};{width}t")));
    }

    // Without tab stops, the engine reads the whole line for each one of the count.
    fn move_backward_tabs(&mut self, count: u16) {
        self.term.move_backward_tabs(count.min(self.size.cols));
    }

    fn move_forward_tabs(&mut self, count: u16) {
        self.term.move_forward_tabs(count.min(self.size.cols));
    }

    fn put_tab(&mut self, count: u16) {
        self.term.put_tab(count.min(self.size.cols));
    }

    pass_on! {
        fn decaln();
        fn goto(line: i32, col: usize);
        fn goto_line(line: i32);
        fn goto_col(col: usize);
        fn insert_blank(count: usize);
        fn move_up(lines: usize);
        fn move_down(lines: usize);
        fn move_forward(cols: usize);
        fn move_backward(cols: usize);
        fn identify_terminal(intermediate: Option<char>);
        fn report_keyboard_mode();
        fn push_keyboard_mode(mode: KeyboardModes);
        fn pop_keyboard_modes(to_pop: u16);
        fn set_keyboard_mode(mode: KeyboardModes, apply: KeyboardModesApplyBehavior);
        fn device_status(arg: usize);
        fn move_down_and_cr(lines: usize);
        fn move_up_and_cr(lines: usize);
        fn backspace();
        fn carriage_return();
        fn linefeed();
        fn bell();
        fn substitute();
        fn newline();
        fn set_horizontal_tabstop();
        fn scroll_up(lines: usize);
        fn scroll_down(lines: usize);
        fn insert_blank_lines(lines: usize);
        fn delete_lines(lines: usize);
        fn erase_chars(count: usize);
        fn delete_chars(count: usize);
        fn save_cursor_position();
        fn restore_cursor_position();
        fn clear_line(mode: LineClearMode);
        fn set_color(index: usize, color: Rgb);
        fn reset_color(index: usize);
        fn clipboard_store(clipboard: u8, base64: &[u8]);
        fn clipboard_load(clipboard: u8, terminator: &str);
        fn clear_screen(mode: ClearMode);
        fn clear_tabs(mode: TabulationClearMode);
        fn reset_state();
        fn reverse_index();
        fn terminal_attribute(attr: Attr);
        fn set_mode(mode: Mode);
        fn unset_mode(mode: Mode);
        fn report_mode(mode: Mode);
        fn set_scrolling_region(top: usize, bottom: Option<usize>);
        fn set_keypad_application_mode();
        fn unset_keypad_application_mode();
        fn configure_charset(index: CharsetIndex, charset: StandardCharset);
        fn set_active_charset(index: CharsetIndex);
        fn set_cursor_style(style: Option<CursorStyle>);
        fn set_cursor_shape(shape: CursorShape);
        fn push_title();
        fn pop_title();
        fn text_area_size_chars();
    }
}
