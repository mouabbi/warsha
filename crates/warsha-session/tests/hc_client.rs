//! The client of hc against a fake hc.

mod fake_hc;

use fake_hc::{FakeHc, WINDOW};
use serde_json::{Value, json};
use warsha_session::hc::client::{Attach, Client, ClientError, Event, StreamId};
use warsha_session::hc::wire::{Body, Frame, RPC};

struct Pair {
    client: Client,
    hc: FakeHc,
}

impl Pair {
    fn new(hc: FakeHc) -> Self {
        let mut pair = Self {
            client: Client::default(),
            hc,
        };
        let version = pair.hc.version.to_owned();
        assert_eq!(pair.exchange(), [Event::Ready { version }]);
        pair
    }

    /// Moves bytes both ways until nobody has any left.
    fn exchange(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        loop {
            self.hc.receive(&self.client.outgoing());
            let Some(bytes) = self.hc.next() else {
                return events;
            };
            self.client
                .receive(&bytes, |e| events.push(e))
                .expect("a good connection");
        }
    }

    fn attach(&mut self) -> StreamId {
        self.client.attach(&attach("t7"));
        match self.exchange().as_slice() {
            [
                Event::Answer {
                    stream: Some(stream),
                    result: Ok(_),
                    ..
                },
            ] => *stream,
            other => panic!("{other:?}"),
        }
    }
}

fn attach(terminal: &str) -> Attach {
    let terminal = terminal.into();
    Attach {
        terminal,
        cols: 100,
        rows: 30,
        history: 1000,
        resumed: false,
    }
}

/// How many bytes of a stream came.
fn bytes(events: &[Event], stream: StreamId) -> usize {
    let of_stream = |e: &Event| match e {
        Event::Output(id, bytes) if *id == stream => bytes.len(),
        _ => 0,
    };
    events.iter().map(of_stream).sum()
}

fn params(hc: &FakeHc, method: &str) -> Value {
    let mut calls = hc.received.iter().filter_map(|frame| match &frame.body {
        Body::Data(call) if frame.channel == RPC => serde_json::from_slice::<Value>(call).ok(),
        _ => None,
    });
    calls.rfind(|c| c["method"] == method).expect("a call")["params"].clone()
}

#[test]
fn an_unsuitable_hc_is_refused() {
    let greet = |hc: FakeHc| {
        let (mut client, mut hc) = (Client::default(), hc);
        hc.receive(&client.outgoing());
        client.receive(&hc.next().expect("an answer"), |_| {})
    };
    let fake = FakeHc::default;
    for version in ["0.1.23", "0.1.24", "0.2.0-beta", "1.0.0"] {
        assert_eq!(greet(FakeHc { version, ..fake() }), Ok(()), "{version}");
    }
    for version in ["0.1.22", "0.0.99", "", "new"] {
        let refused = ClientError::TooOld {
            version: version.into(),
        };
        assert_eq!(greet(FakeHc { version, ..fake() }), Err(refused));
    }
    assert_eq!(
        greet(FakeHc {
            generation: 2,
            ..fake()
        }),
        Err(ClientError::Generation(2))
    );
    let plain = greet(FakeHc {
        features: vec!["framed", "attach"],
        ..fake()
    });
    assert!(matches!(plain, Err(ClientError::Unexpected(_))));
    let shell = Client::default().receive(b"bash: hc: command not found\n", |_| {});
    assert_eq!(shell, Err(ClientError::Unexpected("this is not hc")));
}

#[test]
fn options_are_used_only_when_hc_has_them() {
    let mut old = Pair::new(FakeHc {
        features: vec!["attach", "events"],
        ..FakeHc::default()
    });
    let stream = old.attach();
    assert_eq!(params(&old.hc, "terminal.attach").get("size_control"), None);
    old.client.automatic_input(stream, b"\x1b[1;1R");
    old.exchange();
    let sent = &old.hc.received.last().expect("a frame").body;
    assert_eq!(
        *sent,
        Body::Data(b"\x1b[1;1R".to_vec()),
        "an old hc loses the other kind"
    );

    let features = vec!["attach", "events", "automatic_input", "size_control"];
    let mut new = Pair::new(FakeHc {
        features,
        ..FakeHc::default()
    });
    let stream = new.attach();
    assert_eq!(params(&new.hc, "terminal.attach")["size_control"], true);
    new.client.automatic_input(stream, b"\x1b[1;1R");
    new.hc.control(
        1,
        Body::SizeControl {
            cols: 90,
            rows: 25,
            leads: true,
        },
    );
    assert_eq!(
        new.exchange(),
        [Event::Size {
            stream,
            cols: 90,
            rows: 25,
            leads: true
        }]
    );
    let sent = &new.hc.received.last().expect("a frame").body;
    assert_eq!(*sent, Body::AutomaticInput(b"\x1b[1;1R".to_vec()));
}

#[test]
fn heavy_output_in_one_session_does_not_slow_another() {
    let mut pair = Pair::new(FakeHc::default());
    let (heavy, light) = (pair.attach(), pair.attach());
    pair.hc.output(1, &vec![b'x'; 3 << 20]);
    let events = pair.exchange();
    assert_eq!(bytes(&events, heavy), WINDOW, "hc waits for us");

    // The heavy one is stuck, and nothing else is.
    pair.hc.output(2, b"hello");
    let call = pair.client.call("terminal.list", json!({}));
    let events = pair.exchange();
    assert_eq!(bytes(&events, light), 5);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Answer { call: c, .. } if *c == call))
    );

    // It goes on where it stopped, as fast as we handle it.
    let mut total = WINDOW;
    let mut last = WINDOW;
    while last > 0 {
        pair.client.consumed(heavy, last);
        last = bytes(&pair.exchange(), heavy);
        total += last;
    }
    assert_eq!((total, pair.hc.repaints), (3 << 20, 0));
}

#[test]
fn a_terminal_that_fell_behind_gets_a_new_picture() {
    let mut pair = Pair::new(FakeHc::default());
    let stream = pair.attach();
    for _ in 0..100 {
        pair.hc.output(1, &[b'x'; 100_000]);
        pair.exchange();
    }
    assert!(pair.hc.repaints > 0);
    pair.hc.output(1, b"after");
    let (mut last, mut all) = (WINDOW, Vec::new());
    while last > 0 {
        pair.client.consumed(stream, last);
        last = 0;
        for event in pair.exchange() {
            if let Event::Output(_, bytes) = event {
                last += bytes.len();
                all.extend(bytes);
            }
        }
    }
    let picture = all
        .windows(13)
        .position(|w| w == b"[new picture]")
        .expect("a new picture");
    assert_eq!(
        all[picture - 1],
        0x18,
        "it first cancels a sequence that was cut"
    );
    assert!(
        all.ends_with(b"after") && all.len() < 5 << 20,
        "{}",
        all.len()
    );
}

#[test]
fn output_is_confirmed_in_steps_and_never_twice() {
    let mut pair = Pair::new(FakeHc::default());
    let stream = pair.attach();
    pair.hc.output(1, &[b'x'; 65_536]);
    pair.exchange();
    pair.client.consumed(stream, 65_535);
    assert!(pair.client.outgoing().is_empty());
    pair.client.consumed(stream, 1_000_000);
    let mut credit = Vec::new();
    Frame::new(1, Body::Credit(65_536))
        .write(&mut credit)
        .unwrap();
    assert_eq!(pair.client.outgoing(), credit);
    pair.client.consumed(stream, 65_536);
    assert!(pair.client.outgoing().is_empty());
}

#[test]
fn a_flood_without_permission_ends_the_connection() {
    let mut pair = Pair::new(FakeHc::default());
    pair.attach();
    let mut flood = Vec::new();
    Frame::new(1, Body::Data(vec![0; WINDOW + 1]))
        .write(&mut flood)
        .unwrap();
    let result = pair.client.receive(&flood, |_| {});
    assert_eq!(
        result,
        Err(ClientError::Unexpected("more output than we allowed"))
    );
}

#[test]
fn closing_is_quiet_and_an_end_has_its_reason() {
    let mut pair = Pair::new(FakeHc::default());
    let (first, second) = (pair.attach(), pair.attach());
    // Output that was on its way when we closed the stream is dropped.
    let mut late = Vec::new();
    Frame::new(1, Body::Data(b"late".to_vec()))
        .write(&mut late)
        .unwrap();
    pair.client.close(first);
    pair.client.close(first);
    pair.client.input(first, b"x");
    pair.client.receive(&late, |e| panic!("{e:?}")).unwrap();
    assert_eq!(pair.exchange(), [Event::Closed(first, Value::Null)]);
    let closes = pair.hc.received.iter().filter(|f| f.channel == 1).count();
    assert_eq!(closes, 1);

    pair.hc
        .close(2, r#"{"reason":"exited","exit_code":3,"signal":null}"#);
    let reason = json!({ "reason": "exited", "exit_code": 3, "signal": null });
    assert_eq!(pair.exchange(), [Event::Closed(second, reason)]);
    pair.client.input(second, b"x");
    assert!(pair.client.outgoing().is_empty());
}

#[test]
fn a_refused_call_says_why() {
    let mut pair = Pair::new(FakeHc::default());
    let call = pair.client.attach(&attach("t999"));
    let events = pair.exchange();
    let [
        Event::Answer {
            call: answered,
            result: Err(error),
            stream: None,
        },
    ] = events.as_slice()
    else {
        panic!("{events:?}");
    };
    assert_eq!(*answered, call);
    assert_eq!(
        (error.kind.as_str(), error.message.as_str()),
        ("not_found", "no terminal t999")
    );
    assert_eq!(error.hint.as_deref(), Some("hc ls"));
}

#[test]
fn a_big_paste_arrives_whole_and_in_pieces() {
    let mut pair = Pair::new(FakeHc::default());
    let stream = pair.attach();
    let paste: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
    pair.client.input(stream, &paste);
    pair.exchange();
    let pieces: Vec<_> = pair.hc.received.iter().filter(|f| f.channel == 1).collect();
    assert_eq!(pieces.len(), 4);
    let data = |f: &&Frame| match &f.body {
        Body::Data(bytes) => bytes.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(pieces.iter().flat_map(data).collect::<Vec<_>>(), paste);
}
