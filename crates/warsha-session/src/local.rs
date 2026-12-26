//! A shell or program on this PC, in Microsoft's console host (ConPTY). It ends with the app.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{
    self, ChildEvent, EventedPty, EventedReadWrite, Options, Pty, Shell,
};
use polling::{PollMode, Poller};

/// The console host can write the last lines a little after the program ended.
const LAST_OUTPUT: Duration = Duration::from_millis(100);
/// Something else in the console can go on writing forever.
const LAST_OUTPUT_LIMIT: Duration = Duration::from_secs(2);
/// Look for input again after this many full buffers, so that Ctrl+C works in a flood.
const READS_IN_A_ROW: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Program {
    /// A path, or a name to find in PATH.
    pub program: String,
    pub arguments: Vec<String>,
    /// `None` is the folder of the app.
    pub folder: Option<PathBuf>,
    /// Added to the environment of the app.
    pub environment: HashMap<String, String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

impl From<Size> for WindowSize {
    /// The console code ends the app when Windows refuses a size, so none like that gets there.
    fn from(size: Size) -> Self {
        Self {
            num_lines: size.rows.clamp(1, 1000),
            num_cols: size.cols.clamp(2, 2000),
            cell_width: 0,
            cell_height: 0,
        }
    }
}

#[derive(Debug)]
pub enum Event<'a> {
    Output(&'a [u8]),
    /// The program ended with this code, if known. Nothing comes after it.
    Ended(Option<i32>),
}

enum Order {
    Input(Vec<u8>),
    Resize(Size),
}

/// A running program. Dropping it closes its console, and Windows then ends what runs in it.
pub struct Local {
    orders: Option<Sender<Order>>,
    poller: Arc<Poller>,
}

impl Local {
    /// `on_event` runs on a thread of its own. While it works, the program waits with its output.
    /// It returns what the terminal answers to this output, or nothing.
    pub fn start(
        program: &Program,
        size: Size,
        on_event: impl FnMut(Event<'_>) -> Vec<u8> + Send + 'static,
    ) -> io::Result<Self> {
        let pty = tty::new(&options(program)?, size.into(), 0)?;
        let poller = Arc::new(Poller::new()?);
        let (orders, receiver) = mpsc::channel();
        let thread_poller = Arc::clone(&poller);
        thread::Builder::new()
            .name("local shell".into())
            .spawn(move || drive(pty, &thread_poller, &receiver, on_event))?;
        Ok(Self {
            orders: Some(orders),
            poller,
        })
    }

    /// Never waits. Input for a program that ended is dropped.
    pub fn input(&self, bytes: Vec<u8>) {
        self.order(Order::Input(bytes));
    }

    pub fn resize(&self, size: Size) {
        self.order(Order::Resize(size));
    }

    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders
            && orders.send(order).is_ok()
        {
            let _ = self.poller.notify();
        }
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.orders = None;
        let _ = self.poller.notify();
    }
}

/// Everything Windows would misread is refused here.
fn options(program: &Program) -> io::Result<Options> {
    let refuse = |why: String| Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    let folder = std::env::current_exe()?.with_file_name("conpty.dll");
    if !folder.is_file() {
        return refuse(format!(
            "{} is missing. Install the app again.",
            folder.display()
        ));
    }
    let name = &program.program;
    let texts = program
        .environment
        .iter()
        .flat_map(|(name, value)| [name, value]);
    if texts
        .chain(&program.arguments)
        .chain([name])
        .any(|text| text.contains('\0'))
    {
        return refuse("A zero byte cannot be part of a command.".into());
    }
    if name.is_empty() || name.contains('"') {
        return refuse(format!("“{name}” is not a program."));
    }
    if program
        .environment
        .keys()
        .any(|name| name.is_empty() || name.contains('='))
    {
        return refuse("A name in the environment is empty or contains “=”.".into());
    }
    if let Some(folder) = &program.folder
        && !folder.is_dir()
    {
        let why = format!("The folder {} does not exist.", folder.display());
        return Err(io::Error::new(io::ErrorKind::NotFound, why));
    }
    Ok(Options {
        // Without quotes, Windows tries `C:\Program.exe` first for a path in `C:\Program Files`.
        shell: Some(Shell::new(format!("\"{name}\""), program.arguments.clone())),
        working_directory: program.folder.clone(),
        drain_on_exit: true,
        env: program.environment.clone(),
        escape_args: true,
    })
}

fn drive(
    mut pty: Pty,
    poller: &Arc<Poller>,
    orders: &Receiver<Order>,
    mut on_event: impl FnMut(Event<'_>) -> Vec<u8>,
) {
    // Safety: `pty` stays until the end of this function, which takes it out of the poller first.
    let registered = unsafe { pty.register(poller, polling::Event::all(0), PollMode::Level) };
    if registered.is_ok() {
        let ended = exchange(&mut pty, poller, orders, &mut on_event);
        let _ = pty.deregister(poller);
        if let Some(code) = ended {
            // First, so that nobody waits for the console to close.
            on_event(Event::Ended(code));
        }
    } else {
        on_event(Event::Ended(None));
    }
    // `pty` closes here, away from the interface: Windows can take a while.
}

/// Returns the code of a program that ended by itself, or `None` when nobody wants it any more.
fn exchange(
    pty: &mut Pty,
    poller: &Poller,
    orders: &Receiver<Order>,
    on_event: &mut impl FnMut(Event<'_>) -> Vec<u8>,
) -> Option<Option<i32>> {
    let mut events = polling::Events::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut input: Vec<u8> = Vec::new();
    let mut ended: Option<(Option<i32>, Instant)> = None;
    let mut last_output = Instant::now();
    loop {
        loop {
            match orders.try_recv() {
                Ok(Order::Input(bytes)) => input.extend(bytes),
                Ok(Order::Resize(size)) => pty.on_resize(size.into()),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return None,
            }
        }
        // Neither of the two waits. Zero bytes mean "later", and then an event comes.
        while !input.is_empty() {
            match pty.writer().write(&input) {
                Ok(0) | Err(_) => break,
                Ok(count) => drop(input.drain(..count)),
            }
        }
        let (mut is_idle, mut has_answer) = (false, false);
        for _ in 0..READS_IN_A_ROW {
            match pty.reader().read(&mut buffer) {
                Ok(0) | Err(_) => {
                    is_idle = true;
                    break;
                }
                Ok(count) => {
                    let answer = on_event(Event::Output(&buffer[..count]));
                    has_answer |= !answer.is_empty();
                    input.extend(answer);
                    last_output = Instant::now();
                }
            }
        }
        if ended.is_none()
            && let Some(ChildEvent::Exited(status)) = pty.next_child_event()
        {
            ended = Some((status.and_then(|status| status.code()), Instant::now()));
            last_output = Instant::now();
        }
        let mut wait = None;
        if let Some((code, since)) = ended {
            if last_output.elapsed() >= LAST_OUTPUT || since.elapsed() >= LAST_OUTPUT_LIMIT {
                return Some(code);
            }
            wait = Some(LAST_OUTPUT);
        }
        if is_idle && !has_answer {
            events.clear();
            if poller.wait(&mut events, wait).is_err() {
                return Some(None);
            }
        }
    }
}
