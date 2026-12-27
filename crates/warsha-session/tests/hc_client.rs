//! The client of hc against a fake hc.

mod fake_hc;

use fake_hc::{FakeHc, WINDOW};
use serde_json::{Value, json};
use warsha_session::hc::client::{Attach, Client, ClientError, Event, StreamId};
use warsha_session::hc::wire::{Body, Frame, MAX_PAYLOAD, RPC, WireError};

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
            while let Some(bytes) = self.client.outgoing() {
                self.hc.receive(&bytes);
            }
            let Some(bytes) = self.hc.next() else {
                return events;
            };
            self.client
                .receive(&bytes, |e| events.push(e))
                .expect("a good connection");
        }
    }

    fn attach(&mut self) -> StreamId {
        self.client.attach(&attach("t7")).expect("a short call");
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

/// All bytes that the client has to send.
fn drain(client: &mut Client) -> Vec<u8> {
    std::iter::from_fn(|| client.outgoing()).flatten().collect()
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
        hc.receive(&drain(&mut client));
        let sent: Vec<u8> = std::iter::from_fn(|| hc.next()).flatten().collect();
        client.receive(&sent, |_| {})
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
    let Err(ClientError::Refused(error)) = greet(FakeHc {
        generation: 2,
        ..fake()
    }) else {
        panic!("accepted");
    };
    assert_eq!(
        (error.kind.as_str(), error.message.as_str()),
        ("unsupported_generation", "another generation")
    );
    let plain = greet(FakeHc {
        features: vec!["framed", "attach"],
        ..fake()
    });
    assert!(matches!(plain, Err(ClientError::Unexpected(_))));

    let answer = |result: &str| {
        let line = format!("{{\"id\":0,\"result\":{result}}}\n");
        Client::default().receive(line.as_bytes(), |_| {})
    };
    let features = r#""features":["attach","events"]"#;
    let other = answer(&format!(
        r#"{{"generation":2,"version":"9.0.0","framed":true,{features}}}"#
    ));
    assert_eq!(other, Err(ClientError::Generation(2)));
    let lines = answer(&format!(
        r#"{{"generation":1,"version":"9.0.0","framed":false,{features}}}"#
    ));
    assert_eq!(lines, Err(ClientError::Unexpected("no framed mode")));
}

#[test]
fn a_login_shell_may_print_something_first() {
    let banner = "Welcome!\n{\"id\": 7}\n\nLast login: today\r\n";
    Pair::new(FakeHc {
        banner,
        ..FakeHc::default()
    });

    let banner = "\x1b]0;title\x07{hi} {\"git\": main} {\"a\": 1} $ ";
    Pair::new(FakeHc {
        banner,
        ..FakeHc::default()
    });

    // Something else than hc does not get endless attention.
    let mut client = Client::default();
    let results: Vec<_> = (0..100)
        .map(|_| client.receive(&b"yes\n".repeat(500), |_| {}))
        .collect();
    assert!(results.contains(&Err(ClientError::Unexpected("this is not hc"))));
}

#[test]
fn options_are_used_only_when_hc_has_them() {
    let sent = |pair: &Pair| pair.hc.received.last().expect("a frame").body.clone();
    let size = || Body::SizeControl {
        cols: 90,
        rows: 25,
        leads: true,
    };
    let reply = b"\x1b[1;1R";

    let mut old = Pair::new(FakeHc {
        features: vec!["attach", "events"],
        ..FakeHc::default()
    });
    let stream = old.attach();
    assert_eq!(params(&old.hc, "terminal.attach").get("size_control"), None);
    old.client.automatic_input(stream, reply);
    old.hc.control(1, size());
    assert_eq!(old.exchange(), [], "a size that was not agreed on");
    assert_eq!(
        sent(&old),
        Body::Data(reply.to_vec()),
        "an old hc loses the other kind"
    );

    let features = vec!["attach", "events", "automatic_input", "size_control"];
    let mut new = Pair::new(FakeHc {
        features,
        ..FakeHc::default()
    });
    let stream = new.attach();
    assert_eq!(params(&new.hc, "terminal.attach")["size_control"], true);
    new.client.automatic_input(stream, reply);
    new.hc.control(1, size());
    assert_eq!(
        new.exchange(),
        [Event::Size {
            stream,
            cols: 90,
            rows: 25,
            leads: true
        }]
    );
    assert_eq!(sent(&new), Body::AutomaticInput(reply.to_vec()));

    // Between us and the terminal, a second and older hc may not have the option.
    new.client.attach(&attach("old/t7")).unwrap();
    let bytes = drain(&mut new.client);
    assert!(!bytes.is_empty());
    let answer = json!({ "id": 2, "result": { "channel": 9, "automatic_input": false } });
    let mut frame = Vec::new();
    Frame::new(RPC, Body::Data(answer.to_string().into()))
        .write(&mut frame)
        .unwrap();
    let mut far = None;
    new.client
        .receive(&frame, |event| {
            if let Event::Answer { stream, .. } = event {
                far = stream;
            }
        })
        .unwrap();
    new.client.automatic_input(far.expect("a stream"), b"x");
    let mut expected = Vec::new();
    Frame::new(9, Body::Data(b"x".to_vec()))
        .write(&mut expected)
        .unwrap();
    assert_eq!(drain(&mut new.client), expected);
}

#[test]
fn an_event_before_the_answer_is_not_lost() {
    let event = br#"{"method":"event","params":{"seq":1,"type":"finished"}}"#;
    let mut pair = Pair::new(FakeHc {
        early_event: Some(event),
        ..FakeHc::default()
    });
    let terminal = pair.client.attach(&attach("t7")).unwrap();
    let events = pair.client.subscribe().unwrap();
    let got = pair.exchange();
    let [
        Event::Answer { call: first, .. },
        Event::Answer {
            call,
            stream: Some(stream),
            ..
        },
        Event::Output(from, bytes),
    ] = got.as_slice()
    else {
        panic!("{got:?}");
    };
    assert_eq!(
        (*first, *call, from, bytes.as_slice()),
        (terminal, events, stream, &event[..])
    );

    // What nobody asked for is no output of ours.
    let mut frame = Vec::new();
    Frame::new(50, Body::Data(b"?".to_vec()))
        .write(&mut frame)
        .unwrap();
    pair.client.receive(&frame, |e| panic!("{e:?}")).unwrap();

    // And there is a limit.
    pair.client.subscribe().unwrap();
    let mut flood = Vec::new();
    Frame::new(50, Body::Data(vec![0; WINDOW + 1]))
        .write(&mut flood)
        .unwrap();
    assert!(pair.client.receive(&flood, |_| {}).is_err());
}

fn frame(channel: u32, body: Body) -> Vec<u8> {
    let mut bytes = Vec::new();
    Frame::new(channel, body)
        .write(&mut bytes)
        .expect("a short frame");
    bytes
}

#[test]
fn early_events_keep_their_order_and_use_credit() {
    let mut pair = Pair::new(FakeHc::default());
    pair.client.subscribe().unwrap();
    let mut outputs = Vec::new();
    let mut receive = |bytes: Vec<u8>| {
        pair.client.receive(&bytes, |event| {
            if let Event::Output(_, bytes) = event {
                outputs.push((bytes[0], bytes.len()));
            }
        })
    };
    receive(frame(50, Body::Data(vec![1; 100_000]))).unwrap();
    receive(frame(50, Body::Data(vec![2; 50_000]))).unwrap();
    let answer = json!({ "id": 1, "result": { "channel": 50 } });
    receive(frame(RPC, Body::Data(answer.to_string().into()))).unwrap();
    receive(frame(50, Body::Data(vec![3; WINDOW - 150_000]))).unwrap();
    assert!(receive(frame(50, Body::Data(vec![4]))).is_err());
    assert_eq!(outputs, [(1, 100_000), (2, 50_000), (3, WINDOW - 150_000)]);
}

#[test]
fn typing_goes_on_during_an_upload() {
    let mut pair = Pair::new(FakeHc::default());
    let stream = pair.attach();
    assert_eq!(pair.client.queued(), 0);
    for _ in 0..8 {
        pair.client
            .call("terminal.put_chunk", json!({ "data": "x".repeat(1 << 20) }))
            .unwrap();
    }
    assert!(pair.client.input(stream, b"y"));
    assert!(pair.client.queued() > 8 << 20);
    let first_two: usize = (0..2)
        .filter_map(|_| pair.client.outgoing())
        .map(|bytes| bytes.len())
        .sum();
    assert!(first_two < 2 << 20, "the key waits for one piece at most");
    let rest: usize = std::iter::from_fn(|| pair.client.outgoing())
        .map(|bytes| bytes.len())
        .sum();
    assert!(rest > 6 << 20);
    assert_eq!(pair.client.queued(), 0);
}

#[test]
fn a_request_of_hc_is_no_answer() {
    let mut pair = Pair::new(FakeHc::default());
    pair.client.call("terminal.list", json!({})).unwrap();
    let request = json!({ "id": 1, "method": "ping", "params": {} });
    let bytes = frame(RPC, Body::Data(request.to_string().into()));
    pair.client
        .receive(&bytes, |event| panic!("{event:?}"))
        .unwrap();
    assert!(matches!(pair.exchange().as_slice(), [Event::Answer { .. }]));
}

#[test]
fn of_many_sizes_only_the_last_is_sent() {
    let mut pair = Pair::new(FakeHc::default());
    let stream = pair.attach();
    pair.hc.received.clear();
    for cols in 1..=100 {
        pair.client.resize(stream, cols, 5);
    }
    assert!(pair.client.input(stream, b"a"));
    pair.client.resize(stream, 7, 5);
    pair.exchange();
    let bodies: Vec<_> = pair
        .hc
        .received
        .iter()
        .map(|frame| frame.body.clone())
        .collect();
    let size = |cols| Body::Resize { cols, rows: 5 };
    assert_eq!(bodies, [size(100), Body::Data(b"a".to_vec()), size(7)]);
}

#[test]
fn calls_and_sizes_reach_hc_as_they_are() {
    let mut pair = Pair::new(FakeHc::default());
    let stream = pair.attach();
    let expected =
        json!({ "terminal": "t7", "cols": 100, "rows": 30, "history": 1000, "resumed": false });
    assert_eq!(params(&pair.hc, "terminal.attach"), expected);
    pair.client
        .attach(&Attach {
            resumed: true,
            ..attach("t7")
        })
        .unwrap();
    pair.exchange();
    assert_eq!(params(&pair.hc, "terminal.attach")["resumed"], true);
    pair.client.subscribe().unwrap();
    pair.exchange();
    assert_eq!(params(&pair.hc, "events.subscribe"), json!({}));

    pair.hc.received.clear();
    pair.client.resize(stream, 90, 25);
    pair.client.focus(stream, true);
    pair.client.focus(stream, false);
    pair.exchange();
    let bodies: Vec<_> = pair.hc.received.iter().map(|f| f.body.clone()).collect();
    let resize = Body::Resize { cols: 90, rows: 25 };
    assert_eq!(bodies, [resize, Body::Focus(true), Body::Focus(false)]);
}

#[test]
fn wrong_channels_end_the_connection() {
    for channel in [json!(0), json!(1), json!(null), json!(1u64 << 32)] {
        let mut pair = Pair::new(FakeHc::default());
        pair.attach();
        pair.client.subscribe().unwrap();
        let answer = json!({ "id": 2, "result": { "channel": channel } }).to_string();
        let mut frame = Vec::new();
        Frame::new(RPC, Body::Data(answer.into()))
            .write(&mut frame)
            .unwrap();
        let result = pair.client.receive(&frame, |_| {});
        assert!(
            matches!(result, Err(ClientError::Unexpected(_))),
            "{channel}"
        );
    }
}

#[test]
fn a_call_that_is_too_long_is_refused_and_the_rest_goes_on() {
    let mut pair = Pair::new(FakeHc::default());
    let long = json!({ "text": "x".repeat(MAX_PAYLOAD) });
    assert_eq!(pair.client.call("doc.set", long), Err(WireError::TooLong));
    pair.attach();
}

#[test]
fn a_stream_of_an_old_connection_is_not_one_of_the_new() {
    let mut old = Pair::new(FakeHc::default());
    let before = old.attach();
    let mut new = Pair::new(FakeHc::default());
    let after = new.attach();
    assert_ne!(before, after);
    assert!(
        !new.client.input(before, b"rm -r x\r"),
        "the app must know that nobody got it"
    );
    assert_eq!(drain(&mut new.client), b"");
    assert!(new.client.input(after, b"ls\r"));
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
    let call = pair.client.call("terminal.list", json!({})).unwrap();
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
    assert_eq!(pair.client.outgoing(), None);
    pair.client.consumed(stream, 1_000_000);
    let mut credit = Vec::new();
    Frame::new(1, Body::Credit(65_536))
        .write(&mut credit)
        .unwrap();
    assert_eq!(drain(&mut pair.client), credit);
    pair.client.consumed(stream, 65_536);
    assert_eq!(pair.client.outgoing(), None);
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
    let features = vec!["attach", "events", "size_control"];
    let mut pair = Pair::new(FakeHc {
        features,
        ..FakeHc::default()
    });
    let (first, second) = (pair.attach(), pair.attach());
    // What was on its way when we closed the stream is dropped.
    let mut late = Vec::new();
    Frame::new(1, Body::Data(b"late".to_vec()))
        .write(&mut late)
        .unwrap();
    Frame::new(
        1,
        Body::SizeControl {
            cols: 1,
            rows: 1,
            leads: true,
        },
    )
    .write(&mut late)
    .unwrap();
    pair.client.close(first);
    pair.client.close(first);
    assert!(!pair.client.input(first, b"x"));
    pair.client.receive(&late, |e| panic!("{e:?}")).unwrap();
    assert_eq!(pair.exchange(), [Event::Closed(first, Value::Null)]);
    let closes = pair.hc.received.iter().filter(|f| f.channel == 1).count();
    assert_eq!(closes, 1);

    pair.hc.output(2, b"bye");
    pair.hc
        .exit(2, r#"{"reason":"exited","exit_code":3,"signal":null}"#);
    let reason = json!({ "reason": "exited", "exit_code": 3, "signal": null });
    let bye = Event::Output(second, b"bye".to_vec());
    assert_eq!(pair.exchange(), [bye, Event::Closed(second, reason)]);
    assert!(!pair.client.input(second, b"x"));
    assert_eq!(pair.client.outgoing(), None);
}

#[test]
fn a_refused_call_says_why() {
    let mut pair = Pair::new(FakeHc::default());
    let call = pair.client.attach(&attach("t999")).unwrap();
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
fn a_big_paste_arrives_whole_and_lets_others_through() {
    let mut pair = Pair::new(FakeHc::default());
    let (pasted, typed) = (pair.attach(), pair.attach());
    let paste: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
    pair.hc.received.clear();
    assert!(pair.client.input(pasted, &paste));
    assert!(pair.client.input(pasted, b"\r"));
    assert!(pair.client.input(typed, b"y"));
    pair.client.call("terminal.list", json!({})).unwrap();
    pair.exchange();
    let channels: Vec<_> = pair.hc.received.iter().map(|f| f.channel).collect();
    let call = channels.iter().position(|c| *c == RPC).expect("the call");
    assert!(call <= 2, "{channels:?}");
    let key = channels.iter().position(|c| *c == 2).expect("the key");
    assert!(
        key <= 2,
        "the key waits for one piece at most: {channels:?}"
    );
    let data = |f: &Frame| match &f.body {
        Body::Data(bytes) if f.channel == 1 => bytes.clone(),
        _ => vec![],
    };
    let got: Vec<u8> = pair.hc.received.iter().flat_map(data).collect();
    assert_eq!(got, [&paste[..], b"\r"].concat());
}

/// What a real hc sent: see `hc_wire.rs`.
#[test]
fn recorded_sessions_give_the_right_events() {
    for recorded in [
        &include_bytes!("data/hc-0.1.23-ubuntu.bin")[..],
        &include_bytes!("data/hc-0.1.23-windows.bin")[..],
    ] {
        let mut client = Client::default();
        let line = recorded.iter().position(|b| *b == b'\n').expect("a line") + 1;
        let mut events = Vec::new();
        client
            .receive(&recorded[..line], |e| events.push(e))
            .unwrap();
        // The calls of the recorder, in its order.
        client.subscribe().unwrap();
        client.call("terminal.run", json!({})).unwrap();
        client.attach(&attach("t1")).unwrap();
        client.attach(&attach("t999")).unwrap();
        client.call("terminal.list", json!({})).unwrap();
        client
            .receive(&recorded[line..], |e| events.push(e))
            .unwrap();
        assert_eq!(
            events[0],
            Event::Ready {
                version: "0.1.23".into()
            }
        );
        let answers = events.iter().filter_map(|e| match e {
            Event::Answer { result, stream, .. } => Some((result.is_ok(), stream.is_some())),
            _ => None,
        });
        let expected = [
            (true, true),
            (true, false),
            (true, true),
            (false, false),
            (true, false),
        ];
        assert_eq!(answers.collect::<Vec<_>>(), expected);
        let ends = events.iter().filter_map(|e| match e {
            Event::Closed(_, reason) => Some(reason["exit_code"].clone()),
            _ => None,
        });
        assert_eq!(ends.collect::<Vec<_>>(), [3]);
    }
}
