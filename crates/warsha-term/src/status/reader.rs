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

    /// Whether the output is inside a sequence that is over the limit.
    pub(crate) fn is_skipping(&self) -> bool {
        matches!(self.state, State::Skip | State::OscEscape { skip: true })
    }

    /// Reads the next piece of output and gives each event found to `emit`, in order.
    pub fn read(&mut self, mut bytes: &[u8], mut emit: impl FnMut(StatusEvent)) {
        while let Some(&byte) = bytes.first() {
            let used = match self.state {
                State::Text => match memchr::memchr(ESC, bytes) {
                    Some(at) => {
                        self.state = State::Escape;
                        at + 1
                    }
                    None => return,
                },
                State::Osc | State::Skip if !ends_content(byte) => {
                    let content = bytes.iter().position(|b| ends_content(*b));
                    let content = &bytes[..content.unwrap_or(bytes.len())];
                    self.keep(content);
                    content.len()
                }
                _ => {
                    self.step(byte, &mut emit);
                    1
                }
            };
            bytes = &bytes[used..];
        }
    }

    /// Adds to the content, or gives it up when even the shortest end mark would be too much.
    fn keep(&mut self, content: &[u8]) {
        if self.state != State::Osc {
            return;
        }
        if self.body.len() + content.len() + 3 > MAX_SEQUENCE {
            self.body = Vec::new();
            self.state = State::Skip;
        } else {
            self.body.extend_from_slice(content);
        }
    }

    /// Handles one byte that is not text or content.
    fn step(&mut self, byte: u8, emit: &mut impl FnMut(StatusEvent)) {
        self.state = match (self.state, byte) {
            (_, CAN | SUB) => State::Text,
            (State::Escape, b']') => {
                self.body.clear();
                State::Osc
            }
            (State::Escape, b'c') => {
                emit(StatusEvent::Reset);
                State::Text
            }
            // The engine stays in the escape sequence for these too.
            (State::Escape, 0x00..=0x1f | 0x7f..=0xff) => State::Escape,
            (State::Osc, BEL) => self.finish(1, emit),
            (State::Osc, ESC) => State::OscEscape { skip: false },
            (State::Skip, ESC) => State::OscEscape { skip: true },
            (State::OscEscape { skip: false }, b'\\') => self.finish(2, emit),
            (State::OscEscape { skip: true }, b'\\') => State::Text,
            // Not the end after all: the OSC is abandoned and this byte follows a fresh ESC.
            (State::OscEscape { .. }, _) => {
                self.state = State::Escape;
                return self.step(byte, emit);
            }
            (State::Text | State::Escape | State::Osc | State::Skip, _) => State::Text,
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

fn ends_content(byte: u8) -> bool {
    matches!(byte, BEL | CAN | SUB | ESC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_stays_within_the_limit() {
        for piece in [1, 7, 4096, 1 << 20] {
            let mut reader = StatusReader::new();
            for bytes in [&b"\x1b]1337;"[..], &[b'A'; 1 << 20]]
                .concat()
                .chunks(piece)
            {
                reader.read(bytes, |_| {});
                assert!(
                    reader.body.capacity() <= 2 * MAX_SEQUENCE,
                    "pieces of {piece}"
                );
            }
        }
    }
}
