//! hc's framed protocol, generation 1, as bytes only: no files, pipes or threads here.
//!
//! A connection starts with JSON-RPC messages of one line each. After the reply to `hello` with
//! `"framed": true`, both sides send frames: `[channel u32][kind u8][length u32][payload]`, with
//! little-endian numbers. Channel 0 carries JSON-RPC, the others one terminal or event stream
//! each. See <https://github.com/herdrdev/herdr-core/blob/main/schema/README.md>.

/// The largest payload of a frame, and the largest line we accept.
pub const MAX_PAYLOAD: usize = 16 << 20;
const HEADER: usize = 9;

/// The channel of JSON-RPC messages.
pub const RPC: u32 = 0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub channel: u32,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// One JSON-RPC message on channel [`RPC`], stream bytes on others.
    Data(Vec<u8>),
    /// So many bytes were consumed, and as many more may be sent.
    Credit(u32),
    /// The channel is over. hc gives a reason as JSON; a client gives none.
    Close(Vec<u8>),
    /// The size of the grid.
    Resize { cols: u16, rows: u16 },
    /// Whether the terminal has the focus.
    Focus(bool),
    /// Colours and cell size, as JSON.
    Facts(Vec<u8>),
    /// A reply that the terminal wrote by itself. Only for a stream where hc confirmed
    /// `automatic_input`: others lose it.
    AutomaticInput(Vec<u8>),
    /// The size of the grid from this place in the stream on, and whether we decide it.
    SizeControl { cols: u16, rows: u16, leads: bool },
    /// A kind from a newer hc. Ignore it, as hc does.
    Unknown(u8),
}

/// The connection makes no sense any more and must be closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireError {
    /// A frame or line longer than [`MAX_PAYLOAD`].
    TooLong,
    /// A frame of this kind with a payload that is too short.
    Malformed(u8),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong => write!(f, "hc sent a message of more than 16 MiB"),
            Self::Malformed(kind) => write!(f, "hc sent an incomplete frame of kind {kind}"),
        }
    }
}

impl std::error::Error for WireError {}

impl Frame {
    pub fn new(channel: u32, body: Body) -> Self {
        Self { channel, body }
    }

    /// Adds the frame to `out`. A payload over [`MAX_PAYLOAD`] adds nothing and is an error;
    /// input for a terminal can be cut into several frames at any byte.
    pub fn write(&self, out: &mut Vec<u8>) -> Result<(), WireError> {
        let (kind, payload): (u8, &[u8]) = match &self.body {
            Body::Data(bytes) => (0, bytes),
            Body::Credit(bytes) => (1, &bytes.to_le_bytes()),
            Body::Close(reason) => (2, reason),
            Body::Resize { cols, rows } => (3, &size(*cols, *rows)),
            Body::Focus(focused) => (4, &[u8::from(*focused)]),
            Body::Facts(json) => (5, json),
            Body::AutomaticInput(bytes) => (6, bytes),
            Body::SizeControl { cols, rows, leads } => {
                let [a, b, c, d] = size(*cols, *rows);
                (7, &[a, b, c, d, u8::from(*leads)])
            }
            Body::Unknown(kind) => (*kind, &[]),
        };
        if payload.len() > MAX_PAYLOAD {
            return Err(WireError::TooLong);
        }
        out.extend_from_slice(&self.channel.to_le_bytes());
        out.push(kind);
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        Ok(())
    }
}

fn size(cols: u16, rows: u16) -> [u8; 4] {
    let ([a, b], [c, d]) = (cols.to_le_bytes(), rows.to_le_bytes());
    [a, b, c, d]
}

impl Body {
    fn read(kind: u8, payload: &[u8]) -> Result<Self, WireError> {
        let malformed = WireError::Malformed(kind);
        // Longer payloads are accepted, as a newer hc may add to them.
        Ok(match kind {
            0 => Self::Data(payload.to_vec()),
            1 => Self::Credit(u32::from_le_bytes(*payload.first_chunk().ok_or(malformed)?)),
            2 => Self::Close(payload.to_vec()),
            3 => {
                let &[a, b, c, d] = payload.first_chunk().ok_or(malformed)?;
                Self::Resize {
                    cols: u16::from_le_bytes([a, b]),
                    rows: u16::from_le_bytes([c, d]),
                }
            }
            4 => Self::Focus(*payload.first().ok_or(malformed)? != 0),
            5 => Self::Facts(payload.to_vec()),
            6 => Self::AutomaticInput(payload.to_vec()),
            7 => {
                let &[a, b, c, d, flags] = payload.first_chunk().ok_or(malformed)?;
                Self::SizeControl {
                    cols: u16::from_le_bytes([a, b]),
                    rows: u16::from_le_bytes([c, d]),
                    leads: flags & 1 != 0,
                }
            }
            _ => Self::Unknown(kind),
        })
    }
}

/// Collects received bytes, and gives lines and then frames as they are complete.
///
/// The caller decides which one comes next, because the first frame can arrive together with
/// the line before it. After an error, close the connection.
#[derive(Debug, Default)]
pub struct Reader {
    bytes: Vec<u8>,
    /// Where the unread bytes start.
    start: usize,
    /// How many unread bytes are known to have no line end.
    searched: usize,
}

impl Reader {
    pub fn push(&mut self, bytes: &[u8]) {
        // Only here, so that many small frames in one push cost one move and not one each.
        self.bytes.drain(..self.start);
        self.start = 0;
        self.bytes.extend_from_slice(bytes);
    }

    /// The next line without its end, or `None` until more bytes come.
    pub fn line(&mut self) -> Result<Option<Vec<u8>>, WireError> {
        let unread = &self.bytes[self.start..];
        let Some(end) = unread[self.searched..].iter().position(|b| *b == b'\n') else {
            self.searched = unread.len();
            return if unread.len() > MAX_PAYLOAD {
                Err(WireError::TooLong)
            } else {
                Ok(None)
            };
        };
        let end = self.searched + end;
        if end > MAX_PAYLOAD {
            return Err(WireError::TooLong);
        }
        let line = &unread[..end];
        let line = line.strip_suffix(b"\r").unwrap_or(line).to_vec();
        self.start += end + 1;
        self.searched = 0;
        Ok(Some(line))
    }

    /// The next frame, or `None` until more bytes come.
    pub fn frame(&mut self) -> Result<Option<Frame>, WireError> {
        self.searched = 0;
        let unread = &self.bytes[self.start..];
        let Some((header, rest)) = unread.split_first_chunk::<HEADER>() else {
            return Ok(None);
        };
        let &[a, b, c, d, kind, e, f, g, h] = header;
        let length = u32::from_le_bytes([e, f, g, h]) as usize;
        if length > MAX_PAYLOAD {
            return Err(WireError::TooLong);
        }
        let Some(payload) = rest.get(..length) else {
            return Ok(None);
        };
        let body = Body::read(kind, payload)?;
        self.start += HEADER + length;
        Ok(Some(Frame {
            channel: u32::from_le_bytes([a, b, c, d]),
            body,
        }))
    }

    /// Whether bytes are left that are no complete line or frame. At the end of the connection,
    /// it means that something was cut.
    pub fn has_rest(&self) -> bool {
        self.start < self.bytes.len()
    }
}
