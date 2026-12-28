//! What a terminal sends for keys, the mouse wheel and pasted text, as xterm does.
//!
//! Text that a key or an input method makes, also with AltGr, is sent as it is and does not come
//! here.

use std::fmt::Write as _;

pub use alacritty_terminal::term::TermMode as Mode;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key that makes this character without Ctrl and Alt.
    Char(char),
    Enter,
    Tab,
    Backspace,
    Escape,
    Up,
    Down,
    Right,
    Left,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// F1 to F12.
    F(u8),
}

impl Key {
    /// From the name that GPUI gives to a key.
    pub fn named(name: &str) -> Option<Self> {
        let mut letters = name.chars();
        if let (Some(letter), None) = (letters.next(), letters.next()) {
            return Some(Self::Char(letter));
        }
        Some(match name {
            "space" => Self::Char(' '),
            "enter" => Self::Enter,
            "tab" => Self::Tab,
            "backspace" => Self::Backspace,
            "escape" => Self::Escape,
            "up" => Self::Up,
            "down" => Self::Down,
            "right" => Self::Right,
            "left" => Self::Left,
            "home" => Self::Home,
            "end" => Self::End,
            "pageup" => Self::PageUp,
            "pagedown" => Self::PageDown,
            "insert" => Self::Insert,
            "delete" => Self::Delete,
            _ => Self::F(name.strip_prefix('f')?.parse().ok()?),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// `None` for keys that mean nothing to a terminal.
pub fn encode(key: Key, mods: Mods, mode: Mode) -> Option<Vec<u8>> {
    let with_alt = |text: Vec<u8>| {
        if mods.alt {
            [vec![0x1b], text].concat()
        } else {
            text
        }
    };
    let text = match key {
        Key::Char(c) if mods.ctrl => with_alt(vec![control(c)?]),
        Key::Char(c) => with_alt(c.to_string().into_bytes()),
        // Claude Code takes this one, Alt+Enter, as a new line without sending.
        Key::Enter if mods.shift => b"\x1b\r".to_vec(),
        Key::Enter if mode.contains(Mode::LINE_FEED_NEW_LINE) => with_alt(b"\r\n".to_vec()),
        Key::Enter => with_alt(b"\r".to_vec()),
        Key::Tab if mods.shift => b"\x1b[Z".to_vec(),
        Key::Tab => with_alt(b"\t".to_vec()),
        Key::Backspace => with_alt(vec![if mods.ctrl { 0x08 } else { 0x7f }]),
        Key::Escape => with_alt(b"\x1b".to_vec()),
        Key::Up => letter('A', mods, mode),
        Key::Down => letter('B', mods, mode),
        Key::Right => letter('C', mods, mode),
        Key::Left => letter('D', mods, mode),
        Key::Home => letter('H', mods, mode),
        Key::End => letter('F', mods, mode),
        Key::Insert => number(2, mods),
        Key::Delete => number(3, mods),
        Key::PageUp => number(5, mods),
        Key::PageDown => number(6, mods),
        Key::F(n @ 1..=4) => {
            let letter = char::from(b'P' + n - 1);
            match modifier(mods) {
                Some(modifier) => format!("\x1b[1;{modifier}{letter}").into_bytes(),
                None => format!("\x1bO{letter}").into_bytes(),
            }
        }
        Key::F(n @ 5..=12) => {
            let codes = [15, 17, 18, 19, 20, 21, 23, 24];
            number(codes[usize::from(n - 5)], mods)
        }
        Key::F(_) => return None,
    };
    Some(text)
}

/// The control character of a key: Ctrl+C is 3. Keys without one send themselves, as in xterm.
fn control(c: char) -> Option<u8> {
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => c as u8 - b'a' + 1,
        ' ' | '@' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' => 0x1e,
        '_' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        c if c.is_ascii_graphic() => c as u8,
        _ => return None,
    })
}

fn modifier(mods: Mods) -> Option<u8> {
    let sum = u8::from(mods.shift) + 2 * u8::from(mods.alt) + 4 * u8::from(mods.ctrl);
    (sum > 0).then_some(sum + 1)
}

fn letter(letter: char, mods: Mods, mode: Mode) -> Vec<u8> {
    match modifier(mods) {
        Some(modifier) => format!("\x1b[1;{modifier}{letter}"),
        None if mode.contains(Mode::APP_CURSOR) => format!("\x1bO{letter}"),
        None => format!("\x1b[{letter}"),
    }
    .into_bytes()
}

fn number(number: u8, mods: Mods) -> Vec<u8> {
    match modifier(mods) {
        Some(modifier) => format!("\x1b[{number};{modifier}~"),
        None => format!("\x1b[{number}~"),
    }
    .into_bytes()
}

/// What to do when the wheel turns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wheel {
    /// Scroll our own history by these lines.
    Scroll(i32),
    /// The program wants to know.
    Send(Vec<u8>),
}

/// `lines` is positive when the wheel turns up. `col` and `row` are the cell under the mouse,
/// counted from 0. With Shift, the history scrolls also in a program that uses the mouse.
pub fn wheel(lines: i32, col: u16, row: u16, mods: Mods, mode: Mode) -> Wheel {
    // Enough for any wheel, and never a flood of input.
    let lines = lines.clamp(-50, 50);
    let count = lines.unsigned_abs() as usize;
    if wants_mouse(mods, mode) {
        let button =
            if lines > 0 { 64 } else { 65 } + 8 * u8::from(mods.alt) + 16 * u8::from(mods.ctrl);
        return Wheel::Send(report(button, true, col, row, mode).repeat(count));
    }
    if mode.contains(Mode::ALT_SCREEN) {
        if !mode.contains(Mode::ALTERNATE_SCROLL) || mods.shift {
            return Wheel::Scroll(0);
        }
        let arrow = letter(if lines > 0 { 'A' } else { 'B' }, Mods::default(), mode);
        return Wheel::Send(arrow.repeat(count));
    }
    Wheel::Scroll(lines)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    Down(Button),
    Up(Button),
    /// To another cell, with the button that is down.
    Move(Option<Button>),
}

/// Whether the mouse belongs to the program. With Shift it selects text instead.
pub fn wants_mouse(mods: Mods, mode: Mode) -> bool {
    mode.intersects(Mode::MOUSE_MODE) && !mods.shift
}

/// What the program gets, if it asked for this. `col` and `row` are counted from 0.
pub fn mouse(event: Mouse, col: u16, row: u16, mods: Mods, mode: Mode) -> Option<Vec<u8>> {
    let is_wanted = match event {
        Mouse::Down(_) | Mouse::Up(_) => mode.intersects(Mode::MOUSE_MODE),
        Mouse::Move(Some(_)) => mode.intersects(Mode::MOUSE_DRAG | Mode::MOUSE_MOTION),
        Mouse::Move(None) => mode.contains(Mode::MOUSE_MOTION),
    };
    if !is_wanted {
        return None;
    }
    let number = |button| match button {
        Button::Left => 0,
        Button::Middle => 1,
        Button::Right => 2,
    };
    let is_down = !matches!(event, Mouse::Up(_));
    let button = match event {
        Mouse::Down(button) => number(button),
        // Only the newer form can say which one.
        Mouse::Up(button) if mode.contains(Mode::SGR_MOUSE) => number(button),
        Mouse::Up(_) => 3,
        Mouse::Move(button) => 32 + button.map_or(3, number),
    };
    let button =
        button + 4 * u8::from(mods.shift) + 8 * u8::from(mods.alt) + 16 * u8::from(mods.ctrl);
    Some(report(button, is_down, col, row, mode)).filter(|bytes| !bytes.is_empty())
}

fn report(button: u8, is_down: bool, col: u16, row: u16, mode: Mode) -> Vec<u8> {
    let (col, row) = (u32::from(col) + 1, u32::from(row) + 1);
    if mode.contains(Mode::SGR_MOUSE) {
        let mut text = String::new();
        let end = if is_down { 'M' } else { 'm' };
        let _ = write!(text, "\x1b[<{button};{col};{row}{end}");
        return text.into_bytes();
    }
    if mode.contains(Mode::UTF8_MOUSE) {
        let place = |at: u32| char::from_u32(at + 32).filter(|_| at <= 2015);
        return match (place(col), place(row)) {
            (Some(col), Some(row)) => {
                format!("\x1b[M{}{col}{row}", char::from(button + 32)).into_bytes()
            }
            _ => Vec::new(),
        };
    }
    // The old form has one byte for each number.
    match (u8::try_from(col + 32), u8::try_from(row + 32)) {
        (Ok(col), Ok(row)) => vec![0x1b, b'[', b'M', button + 32, col, row],
        _ => Vec::new(),
    }
}

/// The accent that was typed before this key. A key such as `^` or `~` waits for a letter on many
/// keyboards. When Enter comes, the text of that key is the accent and then a control character.
pub fn accent_before(typed: &str) -> Option<&str> {
    let end = typed.find(char::is_control)?;
    (end > 0).then(|| &typed[..end])
}

/// Pasted text as input. It cannot end the paste by itself, and without bracketed paste the
/// program sees it as typed.
pub fn paste(text: &str, mode: Mode) -> Vec<u8> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    let is_safe = |c: &char| !c.is_control() || matches!(c, '\r' | '\t');
    let text: String = text.chars().filter(is_safe).collect();
    if mode.contains(Mode::BRACKETED_PASTE) {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}
