//! The status reader against each sequence of SPEC.md section 6.4.

use proptest::prelude::*;
use warsha_term::status::{
    Folder, Kind, MAX_SEQUENCE, ProgramReport, Progress, PromptMark, SUPPORT_REPLY, State,
    StatusEvent, StatusReader,
};

fn read_pieces<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> Vec<StatusEvent> {
    let mut reader = StatusReader::new();
    let mut events = Vec::new();
    for piece in pieces {
        reader.read(piece, |e| events.push(e));
    }
    events
}

fn read(bytes: &[u8]) -> Vec<StatusEvent> {
    read_pieces([bytes])
}

/// The events of one OSC, which must be the same with both end marks.
fn osc(body: &str) -> Vec<StatusEvent> {
    let bel = read(format!("\x1b]{body}\x07").as_bytes());
    let st = read(format!("\x1b]{body}\x1b\\").as_bytes());
    assert_eq!(bel, st, "{body}");
    bel
}

fn folder(host: Option<&str>, path: &str) -> StatusEvent {
    StatusEvent::Folder(Folder {
        host: host.map(Into::into),
        path: path.into(),
    })
}

fn message(title: Option<&str>, body: &str) -> StatusEvent {
    StatusEvent::Notification {
        title: title.map(Into::into),
        body: body.into(),
    }
}

fn report(state: State) -> ProgramReport {
    ProgramReport {
        state,
        id: None,
        app: None,
        title: None,
        message: None,
    }
}

fn program(body: &str) -> Option<ProgramReport> {
    match osc(&format!("7501;{body}")).as_slice() {
        [] => None,
        [StatusEvent::Program(report)] => Some(report.clone()),
        other => panic!("{body}: {other:?}"),
    }
}

#[test]
fn osc_7_gives_the_folder() {
    assert_eq!(
        osc("7;file://box/home/me"),
        [folder(Some("box"), "/home/me")]
    );
    assert_eq!(osc("7;file:///C:/Users/me"), [folder(None, "/C:/Users/me")]);
    assert_eq!(
        osc("7;file://box/a%20b/%C3%A9t%C3%A9"),
        [folder(Some("box"), "/a b/été")]
    );
    // Many shells send the folder without encoding it.
    assert_eq!(
        osc("7;file://box/100% #1? é;x"),
        [folder(Some("box"), "/100% #1? é;x")]
    );
    // Sent as it is by the scripts of Kitty and Ghostty.
    assert_eq!(
        osc("7;kitty-shell-cwd://box/a%20b"),
        [folder(Some("box"), "/a%20b")]
    );
    for bad in [
        "7;",
        "7;/home",
        "7;http://box/a",
        "7;file://box",
        "7;file://box/%0a",
        "7;file://box/%ff",
    ] {
        assert_eq!(osc(bad), [], "{bad}");
    }
}

#[test]
fn osc_9_9_gives_the_windows_folder() {
    assert_eq!(
        osc(r#"9;9;"C:\Program Files""#),
        [folder(None, r"C:\Program Files")]
    );
    assert_eq!(osc(r"9;9;C:\a;b"), [folder(None, r"C:\a;b")]);
    assert_eq!(osc("9;9;"), []);
}

#[test]
fn osc_9_4_gives_progress() {
    for (body, expected) in [
        ("0", Progress::Remove),
        ("0;0", Progress::Remove),
        ("1;42", Progress::Set(42)),
        ("1;42;", Progress::Set(42)),
        ("1", Progress::Set(0)),
        ("1;99999999999", Progress::Set(100)),
        ("2", Progress::Error(None)),
        ("2;80", Progress::Error(Some(80))),
        ("3", Progress::Indeterminate),
        ("3;0", Progress::Indeterminate),
        ("4;10", Progress::Paused(Some(10))),
    ] {
        assert_eq!(
            osc(&format!("9;4;{body}")),
            [StatusEvent::Progress(expected)],
            "{body}"
        );
    }
    for bad in ["9;4", "9;4;", "9;4;5", "9;4;x;1"] {
        assert_eq!(osc(bad), [], "{bad}");
    }
}

#[test]
fn osc_9_and_777_give_messages() {
    assert_eq!(
        osc("9;Build done; 3 warnings"),
        [message(None, "Build done; 3 warnings")]
    );
    assert_eq!(osc("9;4 tests failed"), [message(None, "4 tests failed")]);
    assert_eq!(
        osc("777;notify;Claude;Needs you; now"),
        [message(Some("Claude"), "Needs you; now")]
    );
    assert_eq!(osc("777;notify;Claude"), [message(Some("Claude"), "")]);
    assert_eq!(osc("777;notify;;text"), [message(None, "text")]);
    assert_eq!(osc("9;a\tb\u{9b}c"), [message(None, "abc")]);
    // ConEmu commands are not messages.
    for silent in [
        "9;",
        "9;1;100",
        "9;2;box",
        "9;12",
        "777;",
        "777;other;a;b",
        "777;notify;;",
    ] {
        assert_eq!(osc(silent), [], "{silent}");
    }
}

#[test]
fn osc_133_gives_prompt_marks() {
    for (body, expected) in [
        ("A", PromptMark::PromptStart),
        ("A;k=i;aid=1", PromptMark::PromptStart),
        ("B", PromptMark::InputStart),
        ("C", PromptMark::OutputStart),
        ("D", PromptMark::CommandEnd { exit: None }),
        ("D;0", PromptMark::CommandEnd { exit: Some(0) }),
        (
            "D;-1073741510;aid=1",
            PromptMark::CommandEnd {
                exit: Some(-1073741510),
            },
        ),
        ("D;aid=1", PromptMark::CommandEnd { exit: None }),
    ] {
        assert_eq!(
            osc(&format!("133;{body}")),
            [StatusEvent::Prompt(expected)],
            "{body}"
        );
    }
    // A second prompt line does not mean that the program ended.
    for silent in [
        "133;",
        "133;Z",
        "133;AB",
        "133;A;k=s",
        "133;A;k=r",
        "133;A;aid=1;k=c",
    ] {
        assert_eq!(osc(silent), [], "{silent}");
    }
}

#[test]
fn program_reports_follow_the_published_examples() {
    assert_eq!(
        program(
            "state=blocked:kind=permission:app=terraform:msg=QXBwbHkgMyB0byBhZGQsIDEgdG8gY2hhbmdlLCAwIHRvIGRlc3Ryb3k/"
        ),
        Some(ProgramReport {
            app: Some("terraform".into()),
            message: Some("Apply 3 to add, 1 to change, 0 to destroy?".into()),
            ..report(State::Blocked {
                kind: Some(Kind::Permission),
                progress: None
            })
        })
    );
    assert_eq!(
        program("state=working:id=us-east:title=VVMgRWFzdA==:progress=40:msg=UHVzaGluZyBpbWFnZQ=="),
        Some(ProgramReport {
            id: Some("us-east".into()),
            title: Some("US East".into()),
            message: Some("Pushing image".into()),
            ..report(State::Working { progress: Some(40) })
        })
    );
    assert_eq!(
        program("state=clear:id=eu-west"),
        Some(ProgramReport {
            id: Some("eu-west".into()),
            ..report(State::Clear)
        })
    );
}

#[test]
fn program_reports_are_read_with_care() {
    let working = |progress| Some(report(State::Working { progress }));
    // Malformed pairs and unknown keys are skipped, spaces removed, and the last value wins.
    assert_eq!(
        program("junk:=x:UP=1:new=1: state = done :state=working:progress=5"),
        working(Some(5))
    );
    assert_eq!(program("state=working:state=a b"), working(None));
    // Bad progress is the same as none.
    for bad in ["101", "-1", "+5", "x", ""] {
        assert_eq!(
            program(&format!("state=working:progress={bad}")),
            working(None),
            "{bad}"
        );
    }
    // `kind` and `progress` only count where they mean something.
    assert_eq!(
        program("state=done:kind=auth:progress=5"),
        Some(report(State::Done))
    );
    assert_eq!(
        program("state=blocked:kind=new"),
        Some(report(State::Blocked {
            kind: None,
            progress: None
        }))
    );
    // Padding is optional.
    let titled = Some(ProgramReport {
        title: Some("US East".into()),
        ..report(State::Idle)
    });
    assert_eq!(program("state=idle:title=VVMgRWFzdA"), titled);
    assert_eq!(program("state=idle:app=a/b"), Some(report(State::Idle)));
    // A byte outside the allowed set only skips its own pair.
    assert_eq!(program("state=done:msg=****"), Some(report(State::Done)));

    for refused in [
        "",
        "app=x",
        "state=paused",
        "state=",
        "state=done:id=",
        "state=done:id=a//b",
        "state=done:id=/a",
        "state=done:id=a,b",
        // Skipping only the bad pair would change the root record, or another one.
        "state=clear:id",
        "state=clear:id=a b",
        "state=done:id=é",
        "state=done:id=ok:id=a b",
        "state=done:msg=a",      // not base64
        "state=done:msg=YWI-",   // the other base64 alphabet
        "state=done:msg=YQpi",   // holds a new line
        "state=done:title=wps=", // holds U+009B
        "state=done:title=/w==", // not UTF-8
    ] {
        assert_eq!(program(refused), None, "{refused}");
    }
}

#[test]
fn program_report_limits() {
    let segment = "a".repeat(32);
    let levels = |n: usize| vec!["a"; n].join("/");
    let accepted = |body: String| program(&format!("state=done:{body}")).is_some();
    assert!(accepted(format!("id={segment}")));
    assert!(!accepted(format!("id={segment}a")));
    assert!(accepted(format!("id={}", levels(8))));
    assert!(!accepted(format!("id={}", levels(9))));
    let id = |last: usize| format!("id={0}/{0}/{0}/{1}", segment, "a".repeat(last));
    assert!(accepted(id(29))); // 128 bytes
    assert!(!accepted(id(30)));
    assert!(accepted(format!("app={segment}")));
    assert!(!accepted(format!("app={segment}a")));
    assert!(accepted(format!("title={}", "QUFB".repeat(64))));
    assert!(!accepted(format!("title={}", "QUFB".repeat(65))));
    assert!(accepted(format!("msg={}", "QUFB".repeat(682) + "QUE"))); // 2,048 bytes of text
    assert!(!accepted(format!("msg={}", "QUFB".repeat(683)))); // 2,049
    assert!(!accepted(format!("msg={}", "QUFB".repeat(684))));
    assert!(accepted(format!("{}=1", "k".repeat(16))));
    assert!(!accepted(format!("{}=1", "k".repeat(17))));

    // The whole sequence, with its two-byte end mark, may be 4096 bytes long.
    let start = "\x1b]7501;state=done:x=";
    let sized = |len: usize| format!("{start}{}\x1b\\", "1".repeat(len - start.len() - 2));
    assert_eq!(read(sized(4096).as_bytes()).len(), 1);
    assert_eq!(read(sized(4097).as_bytes()).len(), 0);
}

#[test]
fn the_support_question_is_answered_once() {
    assert_eq!(osc("7501;?"), [StatusEvent::SupportQuery]);
    assert_eq!(
        SUPPORT_REPLY,
        b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\"
    );
    // A terminal line that echoes the reply must not start an endless exchange.
    assert_eq!(read(SUPPORT_REPLY), []);
}

#[test]
fn a_sequence_ends_where_the_engine_ends_it() {
    let last = [message(None, "b")];
    // CAN and SUB stop a sequence, so the text after them is no message.
    assert_eq!(read(b"\x1b]9;a\x18text\x07"), []);
    assert_eq!(read(b"\x1b]9;a\x1atext\x07\x1b]9;b\x07"), last);
    assert_eq!(read(b"\x1b\x18]9;a\x07"), []);
    // An escape in a sequence starts the next one.
    assert_eq!(read(b"\x1b]9;a\x1b]9;b\x07"), last);
    assert_eq!(read(b"\x1b]9;a\x1b\x1b]9;b\x07"), last);
    // These do not leave the escape.
    for byte in [0x00, 0x07, 0x0a, 0x1f, 0x7f, 0x80, 0x9d, 0xff] {
        assert_eq!(
            read(&[&b"\x1b"[..], &[byte], b"]9;b\x07"].concat()),
            last,
            "{byte:#x}"
        );
    }
    // These do.
    for byte in *b" ([P\\~" {
        assert_eq!(
            read(&[&b"\x1b"[..], &[byte], b"]9;b\x07"].concat()),
            [],
            "{byte:#x}"
        );
    }
}

#[test]
fn a_full_reset_is_reported() {
    assert_eq!(read(b"\x1bc"), [StatusEvent::Reset]);
    assert_eq!(read(b"\x1b]9;a\x1bc"), [StatusEvent::Reset]);
    // A soft reset is not one, and neither is a query or a character set.
    assert_eq!(read(b"\x1b[!p\x1b[c\x1b(c"), []);
}

/// Every kind of sequence, mixed with text, other sequences and broken ones.
const MIXED: &str = "é\x1b[1;31mred\x1b]0;title\x07\x1b]7;file://h/a%20b\x1b\\text\x1b]9;4;1;50\x07\
    \x1b]133;D;1\x07\x1b]133;A\x1b\\$ \x1b]777;notify;t;b\x07\x1b]9;hé\x1b\\\x1bP1$r0m\x1b\\\
    \x1b]7501;?\x1b\\\x1b]7501;state=blocked:kind=auth:id=a/b:msg=w6k=\x07\x1b]9;cut\x1b[0m\
    \x1b]9;stop\x18\x1b\x1b]9;last\x07";

fn mixed_events() -> Vec<StatusEvent> {
    vec![
        folder(Some("h"), "/a b"),
        StatusEvent::Progress(Progress::Set(50)),
        StatusEvent::Prompt(PromptMark::CommandEnd { exit: Some(1) }),
        StatusEvent::Prompt(PromptMark::PromptStart),
        message(Some("t"), "b"),
        message(None, "hé"),
        StatusEvent::SupportQuery,
        StatusEvent::Program(ProgramReport {
            id: Some("a/b".into()),
            message: Some("é".into()),
            ..report(State::Blocked {
                kind: Some(Kind::Auth),
                progress: None,
            })
        }),
        message(None, "last"),
    ]
}

#[test]
fn sequences_can_be_cut_at_every_byte() {
    let bytes = MIXED.as_bytes();
    assert_eq!(read(bytes), mixed_events());
    assert_eq!(read_pieces(bytes.chunks(1)), mixed_events());
    for cut in 0..=bytes.len() {
        let (a, b) = bytes.split_at(cut);
        assert_eq!(read_pieces([a, b]), mixed_events(), "cut at {cut}");
    }
}

#[test]
fn long_sequences_are_skipped_and_reading_continues() {
    let sized = |len: usize, end: &str| format!("\x1b]9;{}{end}", "x".repeat(len - 4 - end.len()));
    for end in ["\x07", "\x1b\\"] {
        assert_eq!(read(sized(MAX_SEQUENCE, end).as_bytes()).len(), 1);
        let long = sized(MAX_SEQUENCE + 1, end) + "\x1b]9;next\x07";
        assert_eq!(read(long.as_bytes()), [message(None, "next")]);
    }
    // Such as an image.
    let huge = format!("\x1b]1337;File=:{}\x07\x1b]9;next\x07", "A".repeat(1 << 20));
    assert_eq!(read(huge.as_bytes()), [message(None, "next")]);
}

/// Pieces that reach deeper than plain random bytes.
fn output() -> impl Strategy<Value = Vec<u8>> {
    let piece = prop_oneof![
        prop::collection::vec(any::<u8>(), 0..40),
        prop::sample::select(vec![
            "\x1b",
            "\x1b]",
            "\x07",
            "\x1b\\",
            "\x18",
            "7;file://",
            "9;",
            "9;4;",
            "9;9;",
            "133;",
            "777;notify;",
            "7501;",
            "7501;?",
            "state=",
            "working",
            "blocked",
            ":",
            ";",
            "=",
            "id=",
            "msg=",
            "%",
            "/",
        ])
        .prop_map(|s| s.as_bytes().to_vec()),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
}

proptest! {
    /// Any input, in any pieces, gives the same events, and all of them respect the promises.
    #[test]
    fn random_output(bytes in output(), sizes in prop::collection::vec(1usize..50, 1..20)) {
        let whole = read(&bytes);
        let mut rest = bytes.as_slice();
        let mut pieces = Vec::new();
        for size in sizes.iter().cycle() {
            if rest.is_empty() { break; }
            let (piece, after) = rest.split_at((*size).min(rest.len()));
            pieces.push(piece);
            rest = after;
        }
        prop_assert_eq!(&read_pieces(pieces), &whole);
        for event in whole {
            let texts = match event {
                StatusEvent::Folder(f) => vec![f.host, Some(f.path)],
                StatusEvent::Notification { title, body } => vec![title, Some(body)],
                StatusEvent::Program(r) => vec![r.id, r.app, r.title, r.message],
                _ => vec![],
            };
            prop_assert!(!texts.into_iter().flatten().any(|t| t.contains(char::is_control)));
        }
    }
}
