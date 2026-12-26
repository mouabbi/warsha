use super::{StatusEvent, osc};

/// The longest sequence that is read, from `ESC ]` to its end. Longer ones are skipped.
pub const MAX_SEQUENCE: usize = 8 * 1024;

const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
const ESC: u8 = 0x1b;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    #[default]
    Text,
    Escape,
    /// Inside an OSC whose content is kept.
    Osc,
    /// Inside an OSC that is over the limit.
    Skip,
    /// After an ESC inside an OSC: the first half of its end, or a new sequence.
    OscEscape {
        skip: bool,
    },
}

/// Finds status sequences in a stream of output that can be cut at any byte.
#[derive(Debug, Default)]
pub struct StatusReader {
    state: State,
    body: Vec<u8>,
}

impl StatusReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads the next piece of output and gives each event found to `emit`, in order.
    pub fn read(&mut self, mut bytes: &[u8], mut emit: impl FnMut(StatusEvent)) {
        while !bytes.is_empty() {
            if self.state == State::Text {
                let Some(at) = memchr::memchr(ESC, bytes) else {
                    return;
                };
                self.state = State::Escape;
                bytes = &bytes[at + 1..];
                continue;
            }
            self.step(bytes[0], &mut emit);
            bytes = &bytes[1..];
        }
    }

    fn step(&mut self, byte: u8, emit: &mut impl FnMut(StatusEvent)) {
        self.state = match (self.state, byte) {
            (State::Escape, b']') => {
                self.body.clear();
                State::Osc
            }
            (State::Escape, ESC) => State::Escape,
            (_, CAN | SUB) => State::Text,
            // The engine runs other control characters without leaving the escape sequence.
            (State::Escape, 0x00..=0x1f) => State::Escape,
            (State::Escape | State::Text, _) => State::Text,

            (State::Osc, BEL) => self.finish(1, emit),
            (State::Skip, BEL) => State::Text,
            (State::Osc, ESC) => State::OscEscape { skip: false },
            (State::Skip, ESC) => State::OscEscape { skip: true },
            (State::Osc, _) if self.body.len() + 3 >= MAX_SEQUENCE => {
                self.body = Vec::new();
                State::Skip
            }
            (State::Osc, _) => {
                self.body.push(byte);
                State::Osc
            }
            (State::Skip, _) => State::Skip,

            (State::OscEscape { skip: false }, b'\\') => self.finish(2, emit),
            (State::OscEscape { skip: true }, b'\\') => State::Text,
            // Not the end after all: the OSC is abandoned and this byte follows a fresh ESC.
            (State::OscEscape { .. }, _) => {
                self.state = State::Escape;
                return self.step(byte, emit);
            }
        };
    }

    fn finish(&mut self, end_len: usize, emit: &mut impl FnMut(StatusEvent)) -> State {
        let sequence_len = 2 + self.body.len() + end_len;
        if sequence_len <= MAX_SEQUENCE
            && let Some(event) = osc::parse(&self.body, sequence_len)
        {
            emit(event);
        }
        State::Text
    }
}
