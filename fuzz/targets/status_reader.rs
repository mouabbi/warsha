//! Any output, cut into any pieces, gives the same events and never a crash.
#![no_main]

use libfuzzer_sys::fuzz_target;
use warsha_term::status::StatusReader;

fuzz_target!(|input: (u8, &[u8])| {
    let (size, output) = input;
    let mut whole = Vec::new();
    StatusReader::new().read(output, |e| whole.push(e));

    let mut pieces = Vec::new();
    let mut reader = StatusReader::new();
    for piece in output.chunks(usize::from(size) + 1) {
        reader.read(piece, |e| pieces.push(e));
    }
    assert_eq!(pieces, whole);
});
