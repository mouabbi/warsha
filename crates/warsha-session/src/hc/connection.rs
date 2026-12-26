//! Runs `hc connect`, here or through `ssh`, and moves the bytes between it and [`Client`].

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::client::{Client, Event};

/// `ssh` can take a while, and hc may have to start.
const READY: Duration = Duration::from_secs(30);
/// What still waits is sent before the connection closes, but not for longer.
const LAST_INPUT: Duration = Duration::from_secs(2);
/// The end of the messages of `ssh` or hc, which tells what is wrong.
const MESSAGES: usize = 4096;

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Hc(Event),
    /// The connection is over, with the reason for the user. Nothing comes after it. The programs
    /// in hc keep running.
    Lost(String),
}

/// Talks to hc from any thread.
#[derive(Clone)]
pub struct Link(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    client: Client,
    is_ready: bool,
    is_closing: bool,
    is_over: bool,
    /// Why we ended it.
    failure: Option<String>,
}

impl Link {
    /// Uses the client, and sends what it has to send. Never waits for the network. Do not call it
    /// inside itself.
    pub fn with<T>(&self, use_client: impl FnOnce(&mut Client) -> T) -> T {
        let result = use_client(&mut self.lock().client);
        self.0.changed.notify_all();
        result
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.lock());
        self.0.changed.notify_all();
    }
}

/// Closes the connection when dropped. The programs in hc keep running.
pub struct Connection {
    link: Link,
    child: Option<Child>,
}

impl Connection {
    /// Starts a command that speaks hc's protocol on its input and output. `on_update` runs on a
    /// thread of its own. While it works, hc waits with its output. For output, it returns what
    /// the terminal answers, or nothing.
    pub fn start(
        command: &mut Command,
        on_update: impl FnMut(&Link, Update) -> Vec<u8> + Send + 'static,
    ) -> io::Result<Self> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let missing = || io::Error::other("a pipe is missing");
        let input = child.stdin.take().ok_or_else(missing)?;
        let output = child.stdout.take().ok_or_else(missing)?;
        let errors = child.stderr.take().ok_or_else(missing)?;
        let started = messages(errors)
            .and_then(|messages| Self::over(output, input, Some(messages), on_update));
        match started {
            Ok(mut connection) => {
                connection.child = Some(child);
                Ok(connection)
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }

    /// The same over any two pipes.
    pub fn over(
        output: impl Read + Send + 'static,
        input: impl Write + Send + 'static,
        messages: Option<Receiver<String>>,
        on_update: impl FnMut(&Link, Update) -> Vec<u8> + Send + 'static,
    ) -> io::Result<Self> {
        let link = Link(Arc::new(Shared {
            state: Mutex::default(),
            changed: Condvar::new(),
        }));
        // First, so that the thread below ends when the second one cannot start.
        let connection = Self {
            link: link.clone(),
            child: None,
        };
        let writer = link.clone();
        thread::Builder::new()
            .name("hc input".into())
            .spawn(move || write(&writer, input))?;
        thread::Builder::new()
            .name("hc output".into())
            .spawn(move || read(&link, output, messages, on_update))?;
        Ok(connection)
    }

    pub fn link(&self) -> &Link {
        &self.link
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.link.set(|state| state.is_closing = true);
        let Some(mut child) = self.child.take() else {
            return;
        };
        // The end of its input ends hc. When the network stands still, that never arrives.
        let end = move || {
            let limit = Instant::now() + LAST_INPUT;
            while Instant::now() < limit {
                if !matches!(child.try_wait(), Ok(None)) {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        };
        let _ = thread::Builder::new().name("hc end".into()).spawn(end);
    }
}

fn write(link: &Link, mut input: impl Write) {
    let ready_until = Instant::now() + READY;
    let mut state = link.lock();
    while !state.is_over {
        if let Some(bytes) = state.client.outgoing() {
            drop(state);
            if input
                .write_all(&bytes)
                .and_then(|()| input.flush())
                .is_err()
            {
                // The other thread sees the end of the output, and has the reason.
                return;
            }
            state = link.lock();
        } else if state.is_closing {
            return;
        } else if state.is_ready {
            state = link
                .0
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        } else {
            let left = ready_until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let failure = format!("hc did not answer within {} seconds.", READY.as_secs());
                state.failure = Some(failure);
                // Its input ends here, and then its output.
                return;
            }
            let waited = link.0.changed.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

fn read(
    link: &Link,
    mut output: impl Read,
    messages: Option<Receiver<String>>,
    mut on_update: impl FnMut(&Link, Update) -> Vec<u8>,
) {
    let mut buffer = vec![0; 64 * 1024];
    let mut events = Vec::new();
    let failure = loop {
        let count = match output.read(&mut buffer) {
            Ok(0) | Err(_) => break None,
            Ok(count) => count,
        };
        let result = link.with(|client| client.receive(&buffer[..count], |e| events.push(e)));
        for event in events.drain(..) {
            if link.lock().is_closing {
                break;
            }
            if matches!(event, Event::Ready { .. }) {
                link.set(|state| state.is_ready = true);
            }
            let handled = match &event {
                Event::Output(stream, bytes) => Some((*stream, bytes.len())),
                _ => None,
            };
            let answer = on_update(link, Update::Hc(event));
            if let Some((stream, length)) = handled {
                link.with(|client| {
                    client.automatic_input(stream, &answer);
                    client.consumed(stream, length);
                });
            }
        }
        if let Err(error) = result {
            break Some(error.to_string());
        }
    };
    let (was_closing, ours) = {
        let mut state = link.lock();
        state.is_over = true;
        (state.is_closing, state.failure.take())
    };
    link.0.changed.notify_all();
    if was_closing {
        return;
    }
    // A program that `ssh` left behind can keep this pipe open.
    let told = messages.and_then(|messages| messages.recv_timeout(Duration::from_millis(500)).ok());
    let told = told.filter(|told| !told.is_empty());
    let reason = failure
        .or(ours)
        .or(told)
        .unwrap_or_else(|| "The connection to hc ended.".into());
    on_update(link, Update::Lost(reason));
}

/// Collects the end of what a program says, until it says nothing more.
fn messages(mut errors: impl Read + Send + 'static) -> io::Result<Receiver<String>> {
    let (sender, receiver) = mpsc::channel();
    thread::Builder::new()
        .name("hc messages".into())
        .spawn(move || {
            let mut last = VecDeque::new();
            let mut buffer = [0; 1024];
            while let Ok(count @ 1..) = errors.read(&mut buffer) {
                last.extend(&buffer[..count]);
                last.drain(..last.len().saturating_sub(MESSAGES));
            }
            let text = String::from_utf8_lossy(last.make_contiguous())
                .trim()
                .into();
            let _ = sender.send(text);
        })?;
    Ok(receiver)
}
