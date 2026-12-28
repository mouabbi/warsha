//! Turns the content of one OSC sequence into an event.

use super::{Folder, Progress, PromptMark, StatusEvent, program};

/// `body` is everything between `ESC ]` and the end mark.
pub(super) fn parse(body: &[u8], sequence_len: usize) -> Option<StatusEvent> {
    let (number, rest) = split(body)?;
    match number {
        b"7" => folder_url(rest).map(StatusEvent::Folder),
        b"9" => osc_9(rest),
        b"133" => prompt(rest).map(StatusEvent::Prompt),
        b"777" => osc_777(rest),
        b"7501" => program::parse(rest, sequence_len),
        _ => None,
    }
}

/// Splits at the first `;`.
fn split(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let at = memchr::memchr(b';', bytes)?;
    Some((&bytes[..at], &bytes[at + 1..]))
}

fn split_or_all(bytes: &[u8]) -> (&[u8], &[u8]) {
    split(bytes).unwrap_or((bytes, b""))
}

pub(crate) fn folder_url(url: &[u8]) -> Option<Folder> {
    // Ghostty's and Kitty's shell scripts use the second form, which is never encoded.
    let (rest, encoded) = match url.strip_prefix(b"file://") {
        Some(rest) => (rest, true),
        None => (url.strip_prefix(b"kitty-shell-cwd://")?, false),
    };
    let slash = memchr::memchr(b'/', rest)?;
    let host = strict_text(&rest[..slash])?;
    // `?` and `#` stay in the path: many shells send the folder without encoding it.
    let path = &rest[slash..];
    let path = if encoded {
        strict_text(&percent_decode(path))?
    } else {
        strict_text(path)?
    };
    Some(Folder {
        host: (!host.is_empty()).then_some(host),
        path,
    })
}

fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let hex = |b: u8| char::from(b).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if let [b'%', high, low, ..] = bytes[i..]
            && let (Some(high), Some(low)) = (hex(high), hex(low))
        {
            out.push(high * 16 + low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

/// OSC 9 is a message, except when it starts with one of ConEmu's command numbers.
fn osc_9(rest: &[u8]) -> Option<StatusEvent> {
    let (first, args) = split_or_all(rest);
    match first {
        b"4" => progress(args).map(StatusEvent::Progress),
        b"9" => {
            let path = args
                .strip_prefix(b"\"")
                .and_then(|a| a.strip_suffix(b"\""))
                .unwrap_or(args);
            let path = strict_text(path).filter(|p| !p.is_empty())?;
            Some(StatusEvent::Folder(Folder { host: None, path }))
        }
        b"1" | b"2" | b"3" | b"5" | b"6" | b"7" | b"8" | b"10" | b"11" | b"12" => None,
        _ => notification(None, rest),
    }
}

fn progress(args: &[u8]) -> Option<Progress> {
    let (state, value) = split_or_all(args);
    let (value, _) = split_or_all(value);
    let value = number(value).map(|n| n.min(100) as u8);
    match state {
        b"0" => Some(Progress::Remove),
        b"1" => Some(Progress::Set(value.unwrap_or(0))),
        b"2" => Some(Progress::Error(value)),
        b"3" => Some(Progress::Indeterminate),
        b"4" => Some(Progress::Paused(value)),
        _ => None,
    }
}

fn osc_777(rest: &[u8]) -> Option<StatusEvent> {
    let (command, rest) = split(rest)?;
    if command != b"notify" {
        return None;
    }
    let (title, body) = split_or_all(rest);
    notification(Some(title), body)
}

fn notification(title: Option<&[u8]>, body: &[u8]) -> Option<StatusEvent> {
    let title = title.map(loose_text).filter(|t| !t.is_empty());
    let body = loose_text(body);
    (title.is_some() || !body.is_empty()).then_some(StatusEvent::Notification { title, body })
}

fn prompt(rest: &[u8]) -> Option<PromptMark> {
    let (mark, args) = split_or_all(rest);
    match mark {
        // Continuation and right-hand prompts are part of the prompt already shown.
        b"A" if args
            .split(|b| *b == b';')
            .any(|a| matches!(a, b"k=c" | b"k=s" | b"k=r")) =>
        {
            None
        }
        b"A" => Some(PromptMark::PromptStart),
        b"B" => Some(PromptMark::InputStart),
        b"C" => Some(PromptMark::OutputStart),
        b"D" => {
            let (code, _) = split_or_all(args);
            let exit = str::from_utf8(code).ok().and_then(|c| c.parse().ok());
            Some(PromptMark::CommandEnd { exit })
        }
        _ => None,
    }
}

/// Digits only, without a sign. Very large numbers become `u32::MAX`.
pub(super) fn number(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(bytes.iter().fold(0u32, |n, b| {
        n.saturating_mul(10).saturating_add(u32::from(b - b'0'))
    }))
}

/// Text that is refused when it is not UTF-8 or has a control character.
pub(super) fn strict_text(bytes: &[u8]) -> Option<String> {
    let text = str::from_utf8(bytes).ok()?;
    (!text.contains(char::is_control)).then(|| text.to_owned())
}

/// Text to show, without its control characters.
fn loose_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .filter(|c| !c.is_control())
        .collect()
}
