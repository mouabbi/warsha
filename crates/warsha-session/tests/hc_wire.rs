//! The framed protocol of hc, without hc.

use std::collections::BTreeMap;

use proptest::prelude::*;
use warsha_session::hc::wire::{Body, Frame, MAX_PAYLOAD, RPC, Reader, WireError};

fn bytes(frames: &[Frame]) -> Vec<u8> {
    let mut out = Vec::new();
    for frame in frames {
        frame.write(&mut out).expect("a payload that fits");
    }
    out
}

fn frames(reader: &mut Reader) -> Vec<Frame> {
    std::iter::from_fn(|| reader.frame().expect("valid frames")).collect()
}

#[test]
fn frames_have_the_documented_bytes() {
    for (body, expected) in [
        (Body::Data(b"hi".to_vec()), &[0, 2, 0, 0, 0, b'h', b'i'][..]),
        (Body::Credit(0x0403_0201), &[1, 4, 0, 0, 0, 1, 2, 3, 4]),
        (Body::Close(vec![]), &[2, 0, 0, 0, 0]),
        (
            Body::Resize {
                cols: 300,
                rows: 40,
            },
            &[3, 4, 0, 0, 0, 44, 1, 40, 0],
        ),
        (Body::Focus(true), &[4, 1, 0, 0, 0, 1]),
        (Body::Facts(b"{}".to_vec()), &[5, 2, 0, 0, 0, b'{', b'}']),
        (Body::AutomaticInput(vec![7]), &[6, 1, 0, 0, 0, 7]),
        (
            Body::SizeControl {
                cols: 300,
                rows: 40,
                leads: true,
            },
            &[7, 5, 0, 0, 0, 44, 1, 40, 0, 1],
        ),
    ] {
        let frame = Frame::new(0x0102, body);
        let written = bytes(std::slice::from_ref(&frame));
        assert_eq!(written, [&[2, 1, 0, 0], expected].concat(), "{frame:?}");
        let mut reader = Reader::default();
        reader.push(&written);
        assert_eq!(frames(&mut reader), [frame]);
        assert!(!reader.has_rest());
    }
}

#[test]
fn the_first_frames_can_come_with_the_hello_line() {
    let frame = Frame::new(RPC, Body::Data(b"{\n}".to_vec()));
    let mut all = b"{\"id\":0}\r\n".to_vec();
    all.extend(bytes(&[frame.clone(), frame.clone()]));
    for cut in 0..=all.len() {
        let mut reader = Reader::default();
        let (mut line, mut got) = (None, Vec::new());
        for part in [&all[..cut], &all[cut..]] {
            reader.push(part);
            if line.is_none() {
                line = reader.line().unwrap();
            }
            if line.is_some() {
                got.extend(frames(&mut reader));
            }
        }
        assert_eq!(line.as_deref(), Some(&b"{\"id\":0}"[..]), "cut at {cut}");
        assert_eq!(got, [frame.clone(), frame.clone()], "cut at {cut}");
        assert!(!reader.has_rest());
    }
}

#[test]
fn what_a_newer_hc_adds_is_no_error() {
    let mut reader = Reader::default();
    reader.push(&[5, 0, 0, 0, 99, 2, 0, 0, 0, 1, 2]);
    reader.push(&[5, 0, 0, 0, 7, 7, 0, 0, 0, 80, 0, 24, 0, 0b110, 9, 9]);
    let size = Body::SizeControl {
        cols: 80,
        rows: 24,
        leads: false,
    };
    assert_eq!(
        frames(&mut reader),
        [Frame::new(5, Body::Unknown(99)), Frame::new(5, size)]
    );
}

#[test]
fn a_frame_that_is_too_short_is_ignored() {
    let mut reader = Reader::default();
    for (kind, length) in [(1, 3), (3, 3), (4, 0), (7, 4)] {
        reader.push(&[1, 0, 0, 0, kind, length, 0, 0, 0]);
        reader.push(&vec![0; length.into()]);
        assert_eq!(frames(&mut reader), [Frame::new(1, Body::Unknown(kind))]);
    }
}

#[test]
fn a_long_line_in_small_pieces_is_not_searched_again_and_again() {
    let mut reader = Reader::default();
    for _ in 0..MAX_PAYLOAD / 1024 {
        reader.push(&[b'x'; 1024]);
        assert_eq!(reader.line(), Ok(None));
    }
    reader.push(b"\n");
    assert_eq!(
        reader.line().unwrap().map(|line| line.len()),
        Some(MAX_PAYLOAD)
    );
}

#[test]
fn nonsense_ends_the_connection() {
    // Refused at the header, before the bytes are collected.
    let mut reader = Reader::default();
    reader.push(&[1, 0, 0, 0, 0]);
    reader.push(&(MAX_PAYLOAD as u32 + 1).to_le_bytes());
    assert_eq!(reader.frame(), Err(WireError::TooLong));

    let mut reader = Reader::default();
    reader.push(&vec![b'x'; MAX_PAYLOAD]);
    assert_eq!(reader.line(), Ok(None));
    reader.push(b"x");
    assert_eq!(reader.line(), Err(WireError::TooLong));
    let mut reader = Reader::default();
    reader.push(&vec![b'x'; MAX_PAYLOAD + 1]);
    reader.push(b"\n");
    assert_eq!(reader.line(), Err(WireError::TooLong));

    let mut out = vec![1];
    let long = Frame::new(1, Body::Data(vec![0; MAX_PAYLOAD + 1]));
    assert_eq!(long.write(&mut out), Err(WireError::TooLong));
    assert_eq!(out, [1], "nothing is written of a frame that is refused");
}

/// What hc 0.1.23 sent to `scripts/record-hc.py` on GitHub's runners: a program starts, is
/// resized, gets a line of input, prints 400 lines and exits with code 3.
#[test]
fn recorded_sessions_are_read_completely() {
    for (system, recorded) in [
        ("Linux", &include_bytes!("data/hc-0.1.23-ubuntu.bin")[..]),
        ("Windows", &include_bytes!("data/hc-0.1.23-windows.bin")[..]),
    ] {
        for size in [1, 7, 1000, recorded.len()] {
            let mut reader = Reader::default();
            let (mut hello, mut answers, mut closed) = (None, 0, None);
            let mut streams = BTreeMap::<u32, Vec<u8>>::new();
            for part in recorded.chunks(size) {
                reader.push(part);
                if hello.is_none() {
                    hello = reader.line().unwrap();
                }
                if hello.is_none() {
                    continue;
                }
                for frame in frames(&mut reader) {
                    match frame.body {
                        Body::Data(message) if frame.channel == RPC => {
                            assert!(message.starts_with(b"{") && message.ends_with(b"}"));
                            answers += 1;
                        }
                        Body::Data(bytes) => {
                            streams.entry(frame.channel).or_default().extend(bytes)
                        }
                        Body::Close(reason) => closed = Some((frame.channel, reason)),
                        other => panic!("{system}: {other:?}"),
                    }
                }
            }
            assert!(!reader.has_rest(), "{system}");
            assert!(
                hello.expect("a hello").starts_with(br#"{"id":0,"#),
                "{system}"
            );
            assert_eq!(answers, 5, "{system}");
            let (channel, reason) = closed.expect("an end");
            assert!(reason.starts_with(br#"{"exit_code":3,"#), "{system}");
            let output = String::from_utf8_lossy(&streams[&channel]);
            assert!(output.contains("ready \u{e9}\u{4e16}\u{1f600}"), "{system}");
            assert!(
                (0..400).all(|n| output.contains(&format!("\n{n} \x1b[3"))),
                "{system}"
            );
            assert!(output.contains("bye Warsha"), "{system}");
        }
    }
}

fn body() -> impl Strategy<Value = Body> {
    let some = || prop::collection::vec(any::<u8>(), 0..300);
    prop_oneof![
        some().prop_map(Body::Data),
        any::<u32>().prop_map(Body::Credit),
        some().prop_map(Body::Close),
        any::<(u16, u16)>().prop_map(|(cols, rows)| Body::Resize { cols, rows }),
        any::<bool>().prop_map(Body::Focus),
        some().prop_map(Body::Facts),
        some().prop_map(Body::AutomaticInput),
        any::<(u16, u16, bool)>().prop_map(|(cols, rows, leads)| Body::SizeControl {
            cols,
            rows,
            leads
        }),
    ]
}

proptest! {
    /// Frames are the same however the connection cuts them.
    #[test]
    fn frames_survive_any_cut(
        sent in prop::collection::vec((any::<u32>(), body()), 0..12),
        sizes in prop::collection::vec(1usize..200, 1..40),
    ) {
        let sent: Vec<_> = sent.into_iter().map(|(c, b)| Frame::new(c, b)).collect();
        let all = bytes(&sent);
        let mut reader = Reader::default();
        let (mut got, mut rest) = (Vec::new(), &all[..]);
        for size in sizes.iter().cycle() {
            if rest.is_empty() {
                break;
            }
            let (part, after) = rest.split_at(rest.len().min(*size));
            reader.push(part);
            got.extend(frames(&mut reader));
            rest = after;
        }
        prop_assert_eq!(got, sent);
        prop_assert!(!reader.has_rest());
    }

    /// Any bytes give frames, a wait or an error, and never a panic.
    #[test]
    fn random_bytes_are_harmless(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let mut reader = Reader::default();
        reader.push(&bytes);
        let _ = reader.line();
        while let Ok(Some(_)) = reader.frame() {}
    }
}
