//! Runs other programs: a list of arguments and never a shell, no input, a time limit, an output
//! limit and a way to stop. Never call this on the interface thread.

use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// Error texts are for people. Nobody reads more.
const MAX_ERRORS: usize = 64 * 1024;
/// How long to wait for the rest of the output after the program ended. Something that it left
/// running can hold the pipe open forever.
const LAST_OUTPUT: Duration = Duration::from_secs(1);

/// Stops running programs from another thread. All clones are the same one.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub time: Duration,
    /// For the normal output, in bytes.
    pub output: usize,
}

#[derive(Debug)]
pub struct Finished {
    /// `None` when a signal ended the program (not on Windows).
    pub code: Option<i32>,
    pub output: Vec<u8>,
    pub errors: Vec<u8>,
}

#[derive(Debug)]
pub enum RunError {
    /// The program did not start. `NotFound` means that it is not installed.
    Start(io::Error),
    Cancelled,
    TimedOut,
    /// There was more output than allowed. This is the part up to the limit.
    TooMuch(Vec<u8>),
    /// The program ended, but something it left running still holds its output open, so there can
    /// be more. This is what came until now.
    Incomplete(Finished),
}

/// Runs the program to its end, or stops it.
pub fn run(command: &mut Command, limits: Limits, cancel: &Cancel) -> Result<Finished, RunError> {
    run_with(command, Stdio::null(), limits, cancel)
}

/// Like [`run`], for a program that reads something, such as a file.
pub fn run_with(
    command: &mut Command,
    input: Stdio,
    limits: Limits,
    cancel: &Cancel,
) -> Result<Finished, RunError> {
    if cancel.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Without it, each program would open a console window for a moment.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let deadline = Instant::now() + limits.time;
    let mut child = command
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(RunError::Start)?;
    let output = Pipe::read(child.stdout.take(), limits.output);
    let errors = Pipe::read(child.stderr.take(), MAX_ERRORS);

    let mut pause = Duration::from_millis(1);
    let code = loop {
        let problem = if output.is_over() {
            RunError::TooMuch(output.take())
        } else if cancel.is_cancelled() {
            RunError::Cancelled
        } else if Instant::now() >= deadline {
            RunError::TimedOut
        } else {
            match child.try_wait() {
                Ok(Some(status)) => break status.code(),
                Ok(None) => {
                    thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(20));
                    continue;
                }
                Err(error) => RunError::Start(error),
            }
        };
        stop(&mut child);
        return Err(problem);
    };
    let end = Instant::now() + LAST_OUTPUT;
    while !(output.is_complete() && errors.is_complete()) && Instant::now() < end {
        thread::sleep(Duration::from_millis(1));
    }
    if output.is_over() {
        return Err(RunError::TooMuch(output.take()));
    }
    let is_complete = output.is_complete();
    let finished = Finished {
        code,
        output: output.take(),
        errors: errors.take(),
    };
    if is_complete {
        Ok(finished)
    } else {
        Err(RunError::Incomplete(finished))
    }
}

/// Ends the program. On Windows also what it started, such as a hook of Git.
fn stop(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let taskkill = std::path::Path::new(&windows).join(r"System32\taskkill.exe");
        // This has to come first: without the parent, its children cannot be found.
        let taskkill = Command::new(taskkill)
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if let Ok(mut taskkill) = taskkill {
            let end = Instant::now() + Duration::from_secs(5);
            while matches!(taskkill.try_wait(), Ok(None)) {
                if Instant::now() >= end {
                    let _ = taskkill.kill();
                    break;
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The output of a program, read on a thread of its own so that the program never waits for us.
/// Nobody waits for the thread: it ends when the pipe closes, or with the next output after
/// nobody wants it.
struct Pipe(Arc<Mutex<Content>>);

#[derive(Default)]
struct Content {
    bytes: Vec<u8>,
    is_over: bool,
    is_complete: bool,
    is_unwanted: bool,
}

impl Pipe {
    fn read(source: Option<impl Read + Send + 'static>, limit: usize) -> Self {
        let content = Arc::new(Mutex::new(Content::default()));
        let shared = Arc::clone(&content);
        thread::spawn(move || {
            let mut buffer = [0; 16 * 1024];
            let mut source = source;
            // What comes after the limit is read too, and dropped, until the program is stopped.
            while let Some(count) = source.as_mut().and_then(|source| read(source, &mut buffer)) {
                let mut content = shared.lock().unwrap_or_else(PoisonError::into_inner);
                let kept = count.min(limit - content.bytes.len());
                content.bytes.extend_from_slice(&buffer[..kept]);
                content.is_over |= kept < count;
                if content.is_unwanted {
                    return;
                }
            }
            shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_complete = true;
        });
        Self(content)
    }

    fn with<T>(&self, look: impl FnOnce(&mut Content) -> T) -> T {
        look(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn is_over(&self) -> bool {
        self.with(|content| content.is_over)
    }

    fn is_complete(&self) -> bool {
        self.with(|content| content.is_complete)
    }

    fn take(&self) -> Vec<u8> {
        self.with(|content| content.bytes.clone())
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.with(|content| content.is_unwanted = true);
    }
}

/// `None` at the end, also when the pipe breaks.
fn read(source: &mut impl Read, buffer: &mut [u8]) -> Option<usize> {
    loop {
        match source.read(buffer) {
            Ok(0) => return None,
            Ok(count) => return Some(count),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}
