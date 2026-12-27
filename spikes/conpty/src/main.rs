//! Which status codes of a program pass through the console host, and does our answer reach the
//! program? With `conpty.dll` and `OpenConsole.exe` beside it, this uses Microsoft's newer host,
//! otherwise the one of Windows. `run.ps1` does both and makes a table.

use std::io::{Read, Write};
use std::time::{Duration, Instant};

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite, Options, Shell};
use windows_sys::Win32::System::Console::{
    ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
    GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
};

/// What Warsha reads, with its name.
const CODES: [(&str, &str); 9] = [
    ("title (OSC 2)", "\x1b]2;a title\x07"),
    ("folder (OSC 7)", "\x1b]7;file:///C:/a\x07"),
    ("notification (OSC 9)", "\x1b]9;hello\x07"),
    ("progress (OSC 9;4)", "\x1b]9;4;1;50\x07"),
    ("prompt mark (OSC 133)", "\x1b]133;A\x07"),
    ("notification (OSC 777)", "\x1b]777;notify;a;b\x07"),
    ("status (OSC 7501)", "\x1b]7501;state=working\x1b\\"),
    ("support question (OSC 7501)", "\x1b]7501;?\x1b\\"),
    ("bell", "x\x07y"),
];
const ANSWER: &str = "\x1b]7501;?:states=idle,working,done,blocked,error\x1b\\";
const LIMIT: Duration = Duration::from_secs(20);

fn main() {
    if std::env::args().nth(1).as_deref() == Some("child") {
        return child();
    }
    let this = std::env::current_exe().expect("the path of this program");
    let options = Options {
        shell: Some(Shell::new(
            this.to_string_lossy().into_owned(),
            vec!["child".into()],
        )),
        escape_args: true,
        ..Options::default()
    };
    let size = WindowSize {
        num_lines: 30,
        num_cols: 200,
        cell_width: 8,
        cell_height: 16,
    };
    let mut pty = tty::new(&options, size, 0).expect("a console");
    let mut seen = Vec::new();
    let mut input = Vec::new();
    let mut buffer = [0; 4096];
    let (mut is_answered, mut is_greeted, mut ended) = (false, false, None);
    let start = Instant::now();
    while start.elapsed() < LIMIT && ended.is_none_or(|at: Instant| at.elapsed().as_secs() < 1) {
        let count = pty.reader().read(&mut buffer).unwrap_or(0);
        seen.extend_from_slice(&buffer[..count]);
        // The console host asks what kind of terminal this is, and may wait for the answer.
        if !is_greeted && contains(&seen, "\x1b[c") {
            input.extend(b"\x1b[?62;22c");
            is_greeted = true;
        }
        if !is_answered && contains(&seen, "ready") {
            // The last sign ends the reading of the program.
            input.extend(format!("{ANSWER}!").as_bytes());
            is_answered = true;
        }
        // Zero or an error means "later".
        let written = pty.writer().write(&input).unwrap_or(0);
        input.drain(..written);
        if ended.is_none() && matches!(pty.next_child_event(), Some(ChildEvent::Exited(_))) {
            ended = Some(Instant::now());
        }
        if count == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert!(
        is_answered,
        "the program did not start: {:?}",
        String::from_utf8_lossy(&seen)
    );
    for (name, code) in CODES {
        // A host may write the other of the two allowed ends.
        let body = code.trim_end_matches(['\x07', '\\', '\x1b']);
        let passed = if name == "bell" {
            contains(&seen, "\x07")
        } else if name.starts_with("title") {
            // OSC 0 sets the title too.
            contains(&seen, "\x1b]2;a title") || contains(&seen, "\x1b]0;a title")
        } else {
            contains(&seen, &format!("{body}\x07")) || contains(&seen, &format!("{body}\x1b\\"))
        };
        println!("{name}={}", if passed { "yes" } else { "no" });
    }
    let answer = contains(&seen, &format!("got:{}:", hex(ANSWER.as_bytes())));
    println!(
        "our answer reaches the program={}",
        if answer { "yes" } else { "no" }
    );
    eprintln!("{:?}", String::from_utf8_lossy(&seen));
    // The library waits for the console host when it is dropped.
    std::process::exit(0);
}

fn contains(bytes: &[u8], text: &str) -> bool {
    bytes
        .windows(text.len())
        .any(|part| part == text.as_bytes())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The program in the console. It prepares the console as Node does for Claude Code.
fn child() {
    // SAFETY: Both handles are those of this program, and the call only reads numbers.
    unsafe {
        SetConsoleMode(
            GetStdHandle(STD_OUTPUT_HANDLE),
            ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        );
        SetConsoleMode(
            GetStdHandle(STD_INPUT_HANDLE),
            ENABLE_VIRTUAL_TERMINAL_INPUT,
        );
    }
    let mut output = std::io::stdout();
    for (_, code) in CODES {
        output.write_all(code.as_bytes()).expect("the console");
        output.flush().expect("the console");
        std::thread::sleep(Duration::from_millis(50));
    }
    println!("ready");
    let mut got = Vec::new();
    let mut byte = [0];
    let mut input = std::io::stdin();
    while input.read(&mut byte).is_ok_and(|count| count == 1) && byte[0] != b'!' {
        got.push(byte[0]);
    }
    println!("got:{}:", hex(&got));
}
