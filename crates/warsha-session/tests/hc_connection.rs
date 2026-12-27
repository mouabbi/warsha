//! The connection to hc over real pipes, and with `HC_PROGRAM=<file>` to a real hc.

#[allow(dead_code, reason = "the other test file uses the rest")]
mod fake_hc;

use std::io::{PipeReader, PipeWriter, Read, Write, pipe};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use fake_hc::FakeHc;
use serde_json::{Value, json};
use warsha_session::hc::client::{Attach, Event, StreamId};
use warsha_session::hc::connection::{Connection, READY, Update};
use warsha_session::hc::wire::Body;

const LIMIT: Duration = Duration::from_secs(60);

struct Session {
    connection: Connection,
    updates: Receiver<Update>,
    seen: String,
}

impl Session {
    fn start(command: &mut Command) -> Self {
        Self::start_within(READY, command)
    }

    fn start_within(ready: Duration, command: &mut Command) -> Self {
        let (sender, updates) = channel();
        let connection = Connection::start(command, ready, move |_, update| {
            let _ = sender.send(update);
            Vec::new()
        });
        Self {
            connection: connection.expect("the program starts"),
            updates,
            seen: String::new(),
        }
    }

    fn next(&mut self) -> Update {
        let update = self.updates.recv_timeout(LIMIT);
        let update = update.unwrap_or_else(|error| panic!("{error}: {:?}", self.seen));
        if let Update::Hc(Event::Output(_, bytes)) = &update {
            self.seen += &String::from_utf8_lossy(bytes);
        }
        update
    }

    fn ready(&mut self) {
        let update = self.next();
        assert!(
            matches!(update, Update::Hc(Event::Ready { .. })),
            "{update:?}"
        );
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let link = self.connection.link().clone();
        let call = link.with(|client| client.call(method, params));
        self.answer(call.expect("a short call")).0
    }

    fn attach(&mut self, terminal: &str) -> StreamId {
        let attach = Attach {
            terminal: terminal.into(),
            cols: 90,
            rows: 20,
            history: 1000,
            resumed: false,
        };
        let link = self.connection.link().clone();
        let call = link.with(|client| client.attach(&attach));
        self.answer(call.expect("a short call"))
            .1
            .expect("a stream")
    }

    fn answer(&mut self, wanted: warsha_session::hc::client::CallId) -> (Value, Option<StreamId>) {
        loop {
            if let Update::Hc(Event::Answer {
                call,
                result,
                stream,
            }) = self.next()
                && call == wanted
            {
                return (result.expect("a good answer"), stream);
            }
        }
    }

    fn wait_for(&mut self, text: &str) {
        while !self.seen.contains(text) {
            let update = self.next();
            assert!(
                !matches!(update, Update::Lost(_)),
                "{update:?} {:?}",
                self.seen
            );
        }
    }

    /// The lines of the stream `events` start here, because nothing else reads them.
    fn wait_for_event(&mut self, events: StreamId, is_wanted: impl Fn(&Value) -> bool) {
        let mut text = Vec::new();
        let mut done = 0;
        let end = Instant::now() + LIMIT;
        loop {
            assert!(
                Instant::now() < end,
                "no such event in {}",
                String::from_utf8_lossy(&text)
            );
            if let Update::Hc(Event::Output(stream, bytes)) = self.next()
                && stream == events
            {
                text.extend(bytes);
            }
            while let Some(length) = text[done..].iter().position(|byte| *byte == b'\n') {
                let line = &text[done..done + length];
                done += length + 1;
                // The first line can be the rest of an older message.
                if serde_json::from_slice(line).is_ok_and(|event| is_wanted(&event)) {
                    return;
                }
            }
        }
    }

    fn type_in(&self, stream: StreamId, text: &str) {
        let link = self.connection.link();
        assert!(link.with(|client| client.input(stream, text.as_bytes())));
    }
}

/// A fake hc behind two pipes. It writes `output` when a terminal is attached.
fn fake(output: Vec<u8>) -> (PipeReader, PipeWriter, JoinHandle<FakeHc>) {
    let (mut from_client, to_hc) = pipe().expect("a pipe");
    let (from_hc, mut to_client) = pipe().expect("a pipe");
    let thread = std::thread::spawn(move || {
        let mut hc = FakeHc::default();
        let mut buffer = [0; 4096];
        let mut output = Some(output);
        while let Ok(count @ 1..) = from_client.read(&mut buffer) {
            hc.receive(&buffer[..count]);
            if hc.last_channel == 1
                && let Some(output) = output.take()
            {
                hc.output(1, &output);
            }
            while let Some(bytes) = hc.next() {
                // When the app is gone, the rest of its input still counts.
                let _ = to_client.write_all(&bytes);
            }
        }
        hc
    });
    (from_hc, to_hc, thread)
}

fn attach() -> Attach {
    Attach {
        terminal: "t7".into(),
        cols: 80,
        rows: 24,
        history: 0,
        resumed: false,
    }
}

/// What the terminal got from the app, and what of it was typed by nobody.
fn input(hc: &FakeHc) -> (Vec<u8>, Vec<u8>) {
    let (mut typed, mut automatic) = (Vec::new(), Vec::new());
    for frame in hc.received.iter().filter(|frame| frame.channel == 1) {
        match &frame.body {
            Body::Data(bytes) => typed.extend(bytes),
            Body::AutomaticInput(bytes) => automatic.extend(bytes),
            _ => {}
        }
    }
    (typed, automatic)
}

#[test]
fn everything_arrives_in_order_both_ways() {
    // Three times what hc sends without a confirmation.
    let numbers = |count: u32| -> Vec<u8> { (0..count).flat_map(u32::to_le_bytes).collect() };
    let flood = numbers(3 * fake_hc::WINDOW as u32 / 4);
    let (from_hc, to_hc, hc) = fake(flood.clone());
    let (sender, received) = channel();
    let connection = Connection::over(from_hc, to_hc, READY, move |link, update| match update {
        // Calls are fine from inside.
        Update::Hc(Event::Ready { .. }) => {
            link.with(|client| client.attach(&attach()))
                .expect("a call");
            Vec::new()
        }
        Update::Hc(Event::Output(stream, bytes)) => {
            sender.send((stream, bytes)).expect("a test");
            b"!".to_vec()
        }
        _ => Vec::new(),
    });
    let connection = connection.expect("three threads");
    let mut output = Vec::new();
    let mut pieces = 0;
    let mut last = None;
    while output.len() < flood.len() {
        let (stream, bytes) = received.recv_timeout(LIMIT).expect("more output");
        output.extend(bytes);
        pieces += 1;
        last = Some(stream);
    }
    assert!(output == flood);
    // A paste, and the window closes at once.
    let paste = numbers(200_000);
    let stream = last.expect("a stream");
    let link = connection.link().clone();
    assert!(link.with(|client| client.input(stream, &paste)));
    drop(connection);
    let (typed, automatic) = input(&hc.join().expect("a good end"));
    assert!(typed == paste, "{} of {}", typed.len(), paste.len());
    // The last answer can come after the end.
    assert!(
        automatic.len() + 1 >= pieces,
        "{} of {pieces}",
        automatic.len()
    );
}

/// Runs a line in the shell of the system.
fn shell(script: &str) -> Command {
    let (shell, option) = if cfg!(windows) {
        ("cmd.exe", "/c")
    } else {
        ("sh", "-c")
    };
    let mut command = Command::new(shell);
    command.args([option, script]);
    command
}

fn lost(ready: Duration, command: &mut Command) -> (String, Duration) {
    let start = Instant::now();
    match Session::start_within(ready, command).next() {
        Update::Lost(reason) => (reason, start.elapsed()),
        update => panic!("{update:?}"),
    }
}

#[test]
fn the_reason_of_a_lost_connection_is_told() {
    let reason = |script| lost(READY, &mut shell(script)).0;
    assert_eq!(
        reason("echo Permission denied 1>&2&& exit 255"),
        "Permission denied"
    );
    assert_eq!(reason("exit 1"), "The connection to hc ended.");
}

#[test]
fn a_command_that_never_answers_has_a_limit() {
    // It does not look at its input, and says something.
    let silent = if cfg!(windows) {
        "echo Trying 1>&2&& ping -n 60 127.0.0.1 >nul"
    } else {
        "echo Trying >&2; sleep 60"
    };
    let (reason, time) = lost(Duration::from_secs(2), &mut shell(silent));
    assert_eq!(reason, "hc did not answer within 2 seconds.\nTrying");
    assert!(time < Duration::from_secs(20), "{time:?}");
}

#[cfg(unix)]
#[test]
fn something_else_than_hc_is_noticed() {
    let (reason, _) = lost(READY, &mut shell("yes"));
    assert_eq!(reason, "unexpected answer from hc: this is not hc");
    // Something that the command left behind holds its output open.
    let (reason, time) = lost(READY, &mut shell("echo denied >&2; sleep 30 & exit 255"));
    assert_eq!(reason, "denied");
    assert!(time < Duration::from_secs(20), "{time:?}");
    // It answers, and then takes no more input.
    let hello = r#"{"jsonrpc":"2.0","id":0,"result":{"generation":1,"version":"0.1.23","framed":true,"core":{},"methods":[],"features":["framed","attach","events"]}}"#;
    let script = format!("read line; echo '{hello}'; exec <&-; exec sleep 30");
    let mut session = Session::start(&mut shell(&script));
    session.ready();
    std::thread::sleep(Duration::from_millis(300));
    let link = session.connection.link().clone();
    link.with(|client| client.call("terminal.list", json!({})))
        .expect("a short call");
    assert!(matches!(session.next(), Update::Lost(_)));
}

#[cfg(unix)]
#[test]
fn closing_waits_for_the_last_input() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("input");
    let script = format!("sleep 0.3; cat >'{}'", file.display());
    let session = Session::start(&mut shell(&script));
    session.connection.close();
    let input = std::fs::read_to_string(&file).expect("the input");
    assert!(input.contains("hello"), "{input}");
}

#[cfg(unix)]
#[test]
fn closing_ends_the_command_also_when_it_does_not_listen() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("id");
    let script = format!("echo $$ >'{}'; exec sleep 600", file.display());
    let session = Session::start(Command::new("sh").args(["-c", &script]));
    let wait = |done: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "too long");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let id = || {
        std::fs::read_to_string(&file)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    wait(&|| !id().is_empty());
    let runs = || {
        let mut kill = Command::new("kill");
        let kill = kill.args(["-0", &id()]).stderr(std::process::Stdio::null());
        kill.status().expect("kill runs").success()
    };
    assert!(runs());
    drop(session);
    wait(&|| !runs());
}

/// `hc connect` here, or with `HC_SSH=<ssh config>` on its host `warsha-test`.
fn connect_to(program: &std::ffi::OsStr) -> Command {
    let Some(config) = std::env::var_os("HC_SSH") else {
        let mut command = Command::new(program);
        command.arg("connect");
        return command;
    };
    let mut command = Command::new("ssh");
    command.arg("-T").arg("-F").arg(config).arg("warsha-test");
    command.arg(format!("'{}' connect", program.display()));
    command
}

/// The first connection starts hc. It is then stopped by force, because the app does not take the
/// output any more.
fn a_forced_end_spares_the_programs(program: &std::ffi::OsStr) {
    let flood: &[&str] = if cfg!(windows) {
        &[
            "cmd.exe",
            "/c",
            "for /l %i in (0,0,1) do @echo xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
        ]
    } else {
        &["yes"]
    };
    let (sender, updates) = channel();
    let (release, released) = channel::<()>();
    let connection = Connection::start(&mut connect_to(program), READY, {
        move |_, update| {
            let is_output = matches!(update, Update::Hc(Event::Output(..)));
            let _ = sender.send(update);
            if is_output {
                let _ = released.recv();
            }
            Vec::new()
        }
    });
    let mut session = Session {
        connection: connection.expect("hc starts"),
        updates,
        seen: String::new(),
    };
    session.ready();
    let ran = session.call("terminal.run", json!({ "argv": flood }));
    let id = ran["address"].as_str().expect("an address").to_owned();
    session.attach(&id);
    while !matches!(session.next(), Update::Hc(Event::Output(..))) {}
    // Enough time to fill every pipe on the way.
    std::thread::sleep(Duration::from_secs(3));
    let start = Instant::now();
    session.connection.close();
    let time = start.elapsed();
    println!("closed after {time:?}");
    // It ended by itself otherwise, and this test would prove nothing.
    assert!(time >= Duration::from_secs(2), "{time:?}");
    drop(release);

    let mut session = Session::start(&mut connect_to(program));
    session.ready();
    let list = session.call("terminal.list", json!({}));
    let terminals = list["terminals"].as_array().expect("a list");
    let is_alive = |one: &Value| one["address"] == *id && one["state"] == "live";
    assert!(terminals.iter().any(is_alive), "{list}");
    session.call("terminal.kill", json!({ "terminal": id }));
}

/// Tasks T04.2, T04.3 and T04.8 with a real hc. The workflow `hc` runs it.
#[test]
#[ignore = "needs HC_PROGRAM, the file of a real hc"]
fn a_program_of_a_real_hc_outlives_the_connection() {
    let program = std::env::var_os("HC_PROGRAM").expect("HC_PROGRAM");
    let connect = || {
        let mut session = Session::start(&mut connect_to(&program));
        session.ready();
        session
    };
    a_forced_end_spares_the_programs(&program);

    let mut session = connect();
    let shell = if cfg!(windows) { "cmd.exe" } else { "sh" };
    let ran = session.call("terminal.run", json!({ "argv": [shell] }));
    let id = ran["address"].as_str().expect("an address").to_owned();
    let events = {
        let link = session.connection.link().clone();
        let call = link.with(|client| client.subscribe()).expect("a call");
        session.answer(call).1.expect("a stream")
    };
    let stream = session.attach(&id);
    assert_ne!(events, stream);
    session.type_in(stream, "echo first-%OS%-$((40+2))\r");
    let answer = if cfg!(windows) {
        "first-Windows_NT"
    } else {
        "-42"
    };
    session.wait_for(answer);
    if cfg!(unix) {
        // What a program reports comes as an event. hc writes one JSON message on each line.
        session.type_in(stream, "printf '\\033]7501;state=working\\033\\\\'\r");
        session.wait_for_event(events, |event| {
            event["params"]["type"] == "status" && event.to_string().contains("working")
        });
    }
    // The window closes, and the program does not know.
    drop(session);

    let mut session = connect();
    let list = session.call("terminal.list", json!({}));
    let terminals = list["terminals"].as_array().expect("a list");
    assert!(terminals.iter().any(|one| one["address"] == *id), "{list}");
    session.seen.clear();
    let stream = session.attach(&id);
    // The old screen comes back, and the shell goes on.
    session.wait_for(answer);
    session.type_in(stream, "exit 7\r");
    loop {
        if let Update::Hc(Event::Closed(closed, reason)) = session.next()
            && closed == stream
        {
            assert_eq!(reason["reason"], "exited", "{reason}");
            break;
        }
    }
}

/// Task T04.7: a file of 5 MB goes up in pieces while someone types in the same terminal.
#[test]
#[ignore = "needs HC_PROGRAM, the file of a real hc"]
fn typing_goes_on_while_a_file_goes_to_a_real_hc() {
    let program = std::env::var_os("HC_PROGRAM").expect("HC_PROGRAM");
    let mut session = Session::start(&mut connect_to(&program));
    session.ready();
    // Both show what is typed.
    let shell = if cfg!(windows) { "cmd.exe" } else { "cat" };
    let ran = session.call("terminal.run", json!({ "argv": [shell] }));
    let id = ran["address"].as_str().expect("an address").to_owned();
    let stream = session.attach(&id);
    session.type_in(stream, "start");
    session.wait_for("start");

    let file: Vec<u8> = (0..5_000_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
        .collect();
    let transfer = "00112233445566778899aabbccddeeff";
    session.call(
        "terminal.put_begin",
        json!({ "terminal": id, "name": "a b é.bin", "bytes": file.len(), "transfer": transfer }),
    );
    let start = Instant::now();
    let mut waits = Vec::new();
    for (number, piece) in file.chunks(64 * 1024).enumerate() {
        let params = json!({
            "transfer": transfer,
            "offset": number * 64 * 1024,
            "data": BASE64_STANDARD.encode(piece),
        });
        let link = session.connection.link().clone();
        let call = link.with(|client| client.call("terminal.put_chunk", params));
        let call = call.expect("a short call");
        session.seen.clear();
        // Letters that control sequences do not use.
        let typed = ["Q", "W", "Y", "V"][number % 4];
        let sent = Instant::now();
        session.type_in(stream, typed);
        let (mut is_shown, mut is_written) = (false, false);
        while !(is_shown && is_written) {
            if let Update::Hc(Event::Answer {
                call: answered,
                result,
                ..
            }) = session.next()
                && answered == call
            {
                result.expect("the piece is written");
                is_written = true;
            }
            if !is_shown && session.seen.contains(typed) {
                waits.push(sent.elapsed());
                is_shown = true;
            }
        }
    }
    let put = session.call("terminal.put_finish", json!({ "transfer": transfer }));
    waits.sort();
    println!(
        "5 MB in {:?}; a key was shown after {:?} (median), {:?} (longest)",
        start.elapsed(),
        waits[waits.len() / 2],
        waits[waits.len() - 1]
    );
    // Also with `HC_SSH`, the host is this computer.
    let path = put["path"].as_str().expect("a path");
    assert!(std::fs::read(path).expect("the file") == file, "{path}");
    session.call("terminal.kill", json!({ "terminal": id }));
}

/// Task T04.5 without a real network: the other end of the SSH connection stands still during
/// output, goes on, and is then gone.
#[cfg(unix)]
#[test]
#[ignore = "needs HC_PROGRAM and HC_SSH"]
fn a_frozen_and_a_lost_ssh_connection() {
    let program = std::env::var_os("HC_PROGRAM").expect("HC_PROGRAM");
    let config = std::env::var_os("HC_SSH").expect("HC_SSH");
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("server");
    // The parent of the command is the SSH server of this connection.
    let script = format!(
        "echo $PPID >'{}'; exec '{}' connect",
        file.display(),
        program.display()
    );
    let mut command = Command::new("ssh");
    command.arg("-T").arg("-F").arg(config);
    let mut session = Session::start(command.args(["warsha-test", &script]));
    session.ready();
    let server = std::fs::read_to_string(&file).expect("the server's id");
    let signal = |name: &str| {
        let mut kill = Command::new("kill");
        let status = kill.args([name, server.trim()]).status();
        assert!(status.expect("kill runs").success(), "{name} {server}");
    };
    let count = "i=0; while :; do i=$((i+1)); echo line-$i; sleep 0.01; done";
    let ran = session.call("terminal.run", json!({ "argv": ["sh", "-c", count] }));
    let id = ran["address"].as_str().expect("an address").to_owned();
    session.attach(&id);
    session.wait_for("line-100\r");
    let before = Instant::now();

    signal("-STOP");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if let Ok(update) = session.updates.recv_timeout(Duration::from_secs(1)) {
            assert!(!matches!(update, Update::Lost(_)), "{update:?}");
        }
    }
    signal("-CONT");
    session.seen.clear();
    let start = Instant::now();
    session.wait_for("line-");
    println!(
        "after 60 s with the SSH server stopped, output came back in {:?}",
        start.elapsed()
    );
    session.wait_for("line-8000\r");
    // Each line takes at least 10 ms. A program that stood still too would need 79 s from here.
    println!("line 8000 came {:?} after line 100", before.elapsed());
    assert!(start.elapsed() < Duration::from_secs(75), "it stood still");

    signal("-KILL");
    let start = Instant::now();
    let reason = loop {
        if let Update::Lost(reason) = session.next() {
            break reason;
        }
    };
    println!("lost after {:?}: {reason:?}", start.elapsed());
    let mut session = Session::start(&mut connect_to(&program));
    session.ready();
    session.attach(&id);
    session.wait_for("line-9000\r");
    session.call("terminal.kill", json!({ "terminal": id }));
}
