//! Any output, cut into any pieces, gives the same events and never a crash.
#![no_main]

use libfuzzer_sys::fuzz_target;
use warsha_term::status::{StatusEvent, StatusReader};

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
    for event in whole {
        check(event);
    }
});

/// What the documentation of the events promises.
fn check(event: StatusEvent) {
    let texts = match event {
        StatusEvent::Folder(folder) => vec![folder.host, Some(folder.path)],
        StatusEvent::Notification { title, body } => vec![title, Some(body)],
        StatusEvent::Program(report) => {
            let length = |text: &Option<String>| text.as_ref().map_or(0, String::len);
            assert!(length(&report.id) <= 128);
            assert!(length(&report.app) <= 32);
            assert!(length(&report.title) <= 192);
            assert!(length(&report.message) <= 2048);
            vec![report.id, report.app, report.title, report.message]
        }
        _ => vec![],
    };
    assert!(
        !texts
            .into_iter()
            .flatten()
            .any(|text| text.contains(char::is_control))
    );
}
