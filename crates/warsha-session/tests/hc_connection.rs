//! The connection to hc over real pipes, and with `HC_PROGRAM=<file>` to a real hc.

#[allow(dead_code, reason = "the other test file uses the rest")]
mod fake_hc;

use std::io::{Read, Write, pipe};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use fake_hc::FakeHc;
use serde_json::{Value, json};
use warsha_session::hc::client::{Attach, Event, StreamId};
use warsha_session::hc::connection::{Connection, Update};

const LIMIT: Duration = Duration::from_secs(60);

struct Session {
    connection: Connection,
    updates: Receiver<Update>,
    seen: String,
}

impl Session {
    fn start(command: &mut Command) -> Self {
        let (sender, updates) = channel();
        let connection = Connection::start(command, move |_, update| {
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

    fn type_in(&self, stream: StreamId, text: &str) {
        let link = self.connection.link();
        assert!(link.with(|client| client.input(stream, text.as_bytes())));
    }
}

/// A fake hc behind two pipes. It writes `output` when a terminal is attached.
fn fake(output: Vec<u8>) -> (std::io::PipeReader, std::io::PipeWriter) {
    let (mut from_client, to_hc) = pipe().expect("a pipe");
    let (from_hc, mut to_client) = pipe().expect("a pipe");
    std::thread::spawn(move || {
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
                if to_client.write_all(&bytes).is_err() {
                    return;
                }
            }
        }
    });
    (from_hc, to_hc)
}

#[test]
fn a_flood_arrives_whole_because_it_is_confirmed() {
    // Three times what hc sends without a confirmation.
    let flood = vec![b'x'; 3 * fake_hc::WINDOW];
    let (from_hc, to_hc) = fake(flood.clone());
    let (sender, received) = channel();
    let attach = Attach {
        terminal: "t7".into(),
        cols: 80,
        rows: 24,
        history: 0,
        resumed: false,
    };
    let connection = Connection::over(from_hc, to_hc, None, move |link, update| {
        match update {
            // Calls are fine from inside.
            Update::Hc(Event::Ready { .. }) => {
                link.with(|client| client.attach(&attach)).expect("a call");
            }
            Update::Hc(Event::Output(_, bytes)) => sender.send(bytes.len()).expect("a test"),
            _ => {}
        }
        Vec::new()
    });
    let _connection = connection.expect("two threads");
    let mut count = 0;
    while count < flood.len() {
        count += received.recv_timeout(LIMIT).expect("more output");
    }
    assert_eq!(count, flood.len());
}

#[cfg(unix)]
#[test]
fn the_reason_of_a_lost_connection_is_told() {
    let reason = |script: &str| {
        let mut session = Session::start(Command::new("sh").args(["-c", script]));
        session.next()
    };
    assert_eq!(
        reason("echo 'Permission denied (publickey).' >&2; exit 255"),
        Update::Lost("Permission denied (publickey).".into())
    );
    assert_eq!(
        reason("exit 1"),
        Update::Lost("The connection to hc ended.".into())
    );
    // Something else that talks and talks.
    let Update::Lost(reason) = reason("yes") else {
        panic!("this is not hc");
    };
    assert_eq!(reason, "unexpected answer from hc: this is not hc");
}

#[cfg(unix)]
#[test]
fn closing_ends_the_command_also_when_it_does_not_listen() {
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("id");
    let script = format!("echo $$ >'{}'; exec sleep 600", file.display());
    let session = Session::start(Command::new("sh").args(["-c", &script]));
    let wait = |done: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(std::time::Instant::now() < end, "too long");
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

/// Tasks T04.2, T04.3 and T04.8 with a real hc. The workflow `hc` runs it.
#[test]
#[ignore = "needs HC_PROGRAM, the file of a real hc"]
fn a_program_of_a_real_hc_outlives_the_connection() {
    let program = std::env::var_os("HC_PROGRAM").expect("HC_PROGRAM");
    let connect = || {
        let mut session = Session::start(Command::new(&program).arg("connect"));
        session.ready();
        session
    };
    let mut session = connect();
    let shell = if cfg!(windows) { "cmd.exe" } else { "sh" };
    let ran = session.call("terminal.run", json!({ "argv": [shell] }));
    let find = |value: &Value| {
        let id = value["id"].as_str().or(value["terminal"]["id"].as_str());
        id.map(str::to_owned)
    };
    let id = find(&ran).unwrap_or_else(|| panic!("{ran}"));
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
    // The window closes, and the program does not know.
    drop(session);

    let mut session = connect();
    let list = session.call("terminal.list", json!({}));
    let terminals = list["terminals"].as_array().expect("a list");
    assert!(terminals.iter().any(|one| one["id"] == *id), "{list}");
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
