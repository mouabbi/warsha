//! The Program Status Protocol (OSC 7501), revision 0.4 of 2026-10-10:
//! <https://www.superlogical.com/rex/docs/build/program-status>

use base64::Engine as _;
use base64::alphabet::STANDARD;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

use super::StatusEvent;
use super::osc::{number, strict_text};

/// The answer to [`StatusEvent::SupportQuery`]. It never contains anything a program sent.
pub const SUPPORT_REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

const MAX_REPORT: usize = 4096;
const MAX_KEY: usize = 16;
const MAX_MESSAGE: usize = 2732;
const MAX_MESSAGE_DECODED: usize = 2048;
const MAX_TITLE: usize = 256;
const MAX_APP: usize = 32;
const MAX_ID: usize = 128;
const MAX_ID_SEGMENT: usize = 32;
const MAX_ID_LEVELS: usize = 8;

const BASE64: GeneralPurpose = GeneralPurpose::new(
    &STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// One report. It replaces everything known about the record with the same `id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProgramReport {
    pub state: State,
    /// The record, as a path such as `build/test`. `None` is the root record.
    pub id: Option<String>,
    pub app: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Idle,
    /// Without a progress value, the program is busy for an unknown time.
    Working {
        progress: Option<u8>,
    },
    Done,
    /// Waits for the user.
    Blocked {
        kind: Option<Kind>,
        progress: Option<u8>,
    },
    Error,
    /// Not a state: removes the record and all records below it.
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Permission,
    Question,
    Auth,
}

pub(super) fn parse(body: &[u8], sequence_len: usize) -> Option<StatusEvent> {
    // Only a bare `?` is a question. Our own reply, echoed back, must not be answered again.
    if body == b"?" {
        return Some(StatusEvent::SupportQuery);
    }
    if sequence_len > MAX_REPORT {
        return None;
    }
    let mut state = None;
    let mut id = None;
    let mut kind = None;
    let mut progress = None;
    let mut app = None;
    let mut title = None;
    let mut message = None;
    for pair in body.split(|b| *b == b':') {
        let Some(equals) = memchr::memchr(b'=', pair) else {
            if pair.trim_ascii() == b"id" {
                return None;
            }
            continue;
        };
        let key = pair[..equals].trim_ascii();
        let value = pair[equals + 1..].trim_ascii();
        if key.len() > MAX_KEY {
            return None;
        }
        let well_formed = !key.is_empty()
            && key.iter().all(u8::is_ascii_lowercase)
            && value
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || b"_.,+/=-".contains(b));
        if !well_formed {
            // Skipping a bad `id` would make this a report about the root record.
            if key == b"id" {
                return None;
            }
            continue;
        }
        let (slot, limit) = match key {
            b"state" => (&mut state, usize::MAX),
            b"id" => (&mut id, MAX_ID),
            b"kind" => (&mut kind, usize::MAX),
            b"progress" => (&mut progress, usize::MAX),
            b"app" => (&mut app, MAX_APP),
            b"title" => (&mut title, MAX_TITLE),
            b"msg" => (&mut message, MAX_MESSAGE),
            _ => continue,
        };
        if value.len() > limit {
            return None;
        }
        *slot = Some(value);
    }

    let kind = kind.and_then(|k| match k {
        b"permission" => Some(Kind::Permission),
        b"question" => Some(Kind::Question),
        b"auth" => Some(Kind::Auth),
        _ => None,
    });
    let progress = progress
        .and_then(number)
        .and_then(|p| u8::try_from(p).ok())
        .filter(|p| *p <= 100);
    let state = match state? {
        b"idle" => State::Idle,
        b"working" => State::Working { progress },
        b"done" => State::Done,
        b"blocked" => State::Blocked { kind, progress },
        b"error" => State::Error,
        b"clear" => State::Clear,
        _ => return None,
    };
    if id.is_some_and(|id| !valid_id(id)) {
        return None;
    }
    let app = app.filter(|a| !a.is_empty() && a.iter().copied().all(is_name_byte));
    Some(StatusEvent::Program(ProgramReport {
        state,
        id: id.and_then(strict_text),
        app: app.and_then(strict_text),
        title: free_text(title)?,
        message: free_text(message)?,
    }))
}

fn is_name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"_.+-".contains(&b)
}

fn valid_id(id: &[u8]) -> bool {
    id.split(|b| *b == b'/').count() <= MAX_ID_LEVELS
        && id.split(|b| *b == b'/').all(|segment| {
            (1..=MAX_ID_SEGMENT).contains(&segment.len())
                && segment.iter().copied().all(is_name_byte)
        })
}

/// The outer `None` refuses the whole report. An empty text is the same as no text.
fn free_text(value: Option<&[u8]>) -> Option<Option<String>> {
    let Some(value) = value else {
        return Some(None);
    };
    let bytes = BASE64.decode(value).ok()?;
    // Without padding, a message within the encoded limit can be one byte too long. A title cannot.
    if bytes.len() > MAX_MESSAGE_DECODED {
        return None;
    }
    let text = strict_text(&bytes)?;
    Some((!text.is_empty()).then_some(text))
}
