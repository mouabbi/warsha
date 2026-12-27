//! Runs `hc connect`, here or through `ssh`, and moves the bytes between it and [`Client`].

use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use super::client::{Client, Event};

/// How long to wait for the first answer. `ssh` can take a while, and hc may have to start.
pub const READY: Duration = Duration::from_secs(30);
/// What still waits is sent before the connection closes, but not for longer.
const LAST_INPUT: Duration = Duration::from_secs(2);
/// How long to wait for the rest of the output and the messages after the program ended.
/// Something that `ssh` left behind can hold them open forever.
const LAST_OUTPUT: Duration = Duration::from_millis(500);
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

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    child: Mutex<Option<Child>>,
}

#[derive(Default)]
struct State {
    client: Client,
    is_closing: bool,
    is_over: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Link {
    /// Uses the client, and sends what it has to send. Never waits for the network. Do not call it
    /// inside itself.
    pub fn with<T>(&self, use_client: impl FnOnce(&mut Client) -> T) -> T {
        let result = use_client(&mut lock(&self.0.state).client);
        self.0.changed.notify_all();
        result
    }

    fn set(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.0.state));
        self.0.changed.notify_all();
    }

    fn is_closing(&self) -> bool {
        lock(&self.0.state).is_closing
    }

    fn has_ended(&self) -> bool {
        let mut child = lock(&self.0.child);
        child
            .as_mut()
            .is_some_and(|child| !matches!(child.try_wait(), Ok(None)))
    }

    /// Ends the command if it does not end by itself in this time.
    fn end(&self, wait: Duration) {
        let limit = Instant::now() + wait;
        while Instant::now() < limit && lock(&self.0.child).is_some() && !self.has_ended() {
            thread::sleep(Duration::from_millis(10));
        }
        let child = lock(&self.0.child).take();
        if let Some(mut child) = child {
            if matches!(child.try_wait(), Ok(None)) {
                stop(&mut child);
            }
            let _ = child.wait();
        }
    }
}

/// What the other threads tell the one that talks to the app.
enum Piece {
    Output(Vec<u8>),
    /// The end of the output, with an error if there was one.
    End(Option<String>),
    /// The command does not take input any more.
    InputBroken,
    Closing,
}

/// Closes the connection when dropped, without waiting. The programs in hc keep running.
pub struct Connection {
    link: Link,
    pieces: SyncSender<Piece>,
}

impl Connection {
    /// Starts a command that speaks hc's protocol on its input and output, without a console
    /// window. `on_update` runs on a thread of its own. While it works, hc waits with its output.
    /// For output, it returns what the terminal answers, or nothing.
    ///
    /// It always ends with [`Update::Lost`], unless the app closes it. Without an answer in the
    /// time `ready`, usually [`READY`], that is the reason.
    pub fn start(
        command: &mut Command,
        ready: Duration,
        on_update: impl FnMut(&Link, Update) -> Vec<u8> + Send + 'static,
    ) -> io::Result<Self> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide(command);
        let mut child = command.spawn()?;
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let link = Link(Arc::default());
        *lock(&link.0.child) = Some(child);
        let (Some(input), Some(output), Some(errors)) = pipes else {
            link.end(Duration::ZERO);
            return Err(io::Error::other("a pipe is missing"));
        };
        let messages = Messages::default();
        let collected = messages.clone();
        let started = thread::Builder::new()
            .name("hc messages".into())
            .spawn(move || collected.collect(errors));
        if let Err(error) = started {
            link.end(Duration::ZERO);
            return Err(error);
        }
        Self::run(link, output, input, messages, ready, on_update)
    }

    /// The same over any two pipes.
    pub fn over(
        output: impl Read + Send + 'static,
        input: impl Write + Send + 'static,
        ready: Duration,
        on_update: impl FnMut(&Link, Update) -> Vec<u8> + Send + 'static,
    ) -> io::Result<Self> {
        let messages = Messages::default();
        lock(&messages.0).is_complete = true;
        let link = Link(Arc::default());
        Self::run(link, output, input, messages, ready, on_update)
    }

    fn run(
        link: Link,
        output: impl Read + Send + 'static,
        input: impl Write + Send + 'static,
        messages: Messages,
        ready: Duration,
        on_update: impl FnMut(&Link, Update) -> Vec<u8> + Send + 'static,
    ) -> io::Result<Self> {
        // Few, so that a slow app makes hc wait.
        let (pieces, received) = sync_channel(2);
        // First, so that everything ends when one of the threads cannot start.
        let connection = Self {
            link: link.clone(),
            pieces: pieces.clone(),
        };
        let start = |name: &str| thread::Builder::new().name(name.into());
        let (writer, broken) = (link.clone(), pieces.clone());
        start("hc input").spawn(move || {
            if write(&writer, input).is_err() {
                let _ = broken.send(Piece::InputBroken);
            }
        })?;
        start("hc output").spawn(move || read(output, &pieces))?;
        start("hc").spawn(move || serve(&link, &received, &messages, ready, on_update))?;
        Ok(connection)
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// Closes the connection and waits until everything was sent, for 2 seconds at most. For the
    /// end of the app: without the wait, the last input can be lost.
    pub fn close(self) {
        self.begin_close();
        self.link.end(LAST_INPUT);
    }

    fn begin_close(&self) {
        self.link.set(|state| state.is_closing = true);
        // When it is full, the other thread is awake and looks by itself.
        let _ = self.pieces.try_send(Piece::Closing);
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.begin_close();
        if lock(&self.link.0.child).is_none() {
            return;
        }
        // The end of its input ends hc. When the network stands still, that never arrives.
        let link = self.link.clone();
        let started = thread::Builder::new()
            .name("hc end".into())
            .spawn(move || link.end(LAST_INPUT));
        if started.is_err() {
            self.link.end(Duration::ZERO);
        }
    }
}

/// Sends until the connection closes or is over. Its input ends with this thread.
fn write(link: &Link, mut input: impl Write) -> io::Result<()> {
    let mut state = lock(&link.0.state);
    while !state.is_over {
        if let Some(bytes) = state.client.outgoing() {
            drop(state);
            input.write_all(&bytes)?;
            input.flush()?;
            state = lock(&link.0.state);
        } else if state.is_closing {
            break;
        } else {
            let woken = link.0.changed.wait(state);
            state = woken.unwrap_or_else(PoisonError::into_inner);
        }
    }
    Ok(())
}

fn read(mut output: impl Read, pieces: &SyncSender<Piece>) {
    let mut buffer = vec![0; 64 * 1024];
    let error = loop {
        match output.read(&mut buffer) {
            Ok(0) => break None,
            // When nobody wants it any more, it is read and dropped: the command could not take
            // the last input otherwise.
            Ok(count) => drop(pieces.send(Piece::Output(buffer[..count].to_vec()))),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => break Some(error.to_string()),
        }
    };
    let _ = pieces.send(Piece::End(error));
}

/// Gives the updates to the app. It never waits for the command without a limit before hc
/// answered, or after the command ended.
fn serve(
    link: &Link,
    pieces: &Receiver<Piece>,
    messages: &Messages,
    ready: Duration,
    mut on_update: impl FnMut(&Link, Update) -> Vec<u8>,
) {
    let ready_until = Instant::now() + ready;
    let mut is_ready = false;
    // Set when the command ended or takes no input.
    let mut last_until: Option<Instant> = None;
    let mut ours = None;
    let mut error = None;
    loop {
        let limit = last_until.or((!is_ready).then_some(ready_until));
        let piece = if let Some(limit) = limit {
            let left = limit.saturating_duration_since(Instant::now());
            if left.is_zero() {
                if last_until.is_none() {
                    let seconds = ready.as_secs();
                    ours = Some(format!("hc did not answer within {seconds} seconds."));
                }
                break;
            }
            match pieces.recv_timeout(left.min(Duration::from_millis(100))) {
                Ok(piece) => piece,
                Err(RecvTimeoutError::Timeout) => {
                    if last_until.is_none() && link.has_ended() {
                        last_until = Some(Instant::now() + LAST_OUTPUT);
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => Piece::End(None),
            }
        } else {
            pieces.recv().unwrap_or(Piece::End(None))
        };
        if link.is_closing() {
            return;
        }
        let bytes = match piece {
            Piece::Output(bytes) => bytes,
            Piece::End(why) => {
                error = why;
                break;
            }
            Piece::InputBroken => {
                last_until.get_or_insert(Instant::now() + LAST_OUTPUT);
                continue;
            }
            Piece::Closing => return,
        };
        let mut events = Vec::new();
        let result = link.with(|client| client.receive(&bytes, |event| events.push(event)));
        for event in events {
            if link.is_closing() {
                return;
            }
            is_ready |= matches!(event, Event::Ready { .. });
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
            ours = Some(error.to_string());
            break;
        }
    }
    link.set(|state| state.is_over = true);
    let told = messages.text();
    if !link.is_closing() {
        let reason = match (ours, told) {
            (Some(ours), Some(told)) => format!("{ours}\n{told}"),
            (ours, told) => ours
                .or(told)
                .or(error)
                .unwrap_or_else(|| "The connection to hc ended.".into()),
        };
        on_update(link, Update::Lost(reason));
    }
    link.end(Duration::ZERO);
}

/// The end of what a program says.
#[derive(Clone, Default)]
struct Messages(Arc<Mutex<Said>>);

#[derive(Default)]
struct Said {
    bytes: Vec<u8>,
    is_complete: bool,
}

impl Messages {
    fn collect(&self, mut errors: impl Read) {
        let mut buffer = [0; 1024];
        loop {
            match errors.read(&mut buffer) {
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(0) | Err(_) => break,
                Ok(count) => {
                    let bytes = &mut lock(&self.0).bytes;
                    bytes.extend_from_slice(&buffer[..count]);
                    let too_many = bytes.len().saturating_sub(MESSAGES);
                    bytes.drain(..too_many);
                }
            }
        }
        lock(&self.0).is_complete = true;
    }

    /// Waits a moment for the end.
    fn text(&self) -> Option<String> {
        let limit = Instant::now() + LAST_OUTPUT;
        while !lock(&self.0).is_complete && Instant::now() < limit {
            thread::sleep(Duration::from_millis(5));
        }
        let text = String::from_utf8_lossy(&lock(&self.0).bytes)
            .trim()
            .to_owned();
        Some(text).filter(|text| !text.is_empty())
    }
}

#[cfg(windows)]
fn hide(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide(_: &mut Command) {}

/// Ends the command. On Windows also what it started, such as another `ssh` on the way.
fn stop(child: &mut Child) {
    #[cfg(windows)]
    {
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let taskkill = std::path::Path::new(&windows).join(r"System32\taskkill.exe");
        let mut taskkill = Command::new(taskkill);
        taskkill
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide(&mut taskkill);
        // This has to come first: without the parent, its children cannot be found.
        if let Ok(mut taskkill) = taskkill.spawn() {
            let limit = Instant::now() + Duration::from_secs(5);
            while matches!(taskkill.try_wait(), Ok(None)) && Instant::now() < limit {
                thread::sleep(Duration::from_millis(5));
            }
            let _ = taskkill.kill();
        }
    }
    let _ = child.kill();
}
