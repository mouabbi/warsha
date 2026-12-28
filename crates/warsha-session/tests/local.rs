//! Real shells of Windows in the real console host.
#![cfg(windows)]

use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use warsha_session::local::{Event, Local, Size};
use warsha_session::program::Program;
use warsha_session::shells::{self, Places};

const SIZE: Size = Size {
    cols: 100,
    rows: 30,
};

struct Terminal {
    local: Option<Local>,
    events: Receiver<Result<Vec<u8>, Option<i32>>>,
    seen: String,
    ended: Option<Option<i32>>,
    /// The console host asks what the terminal is, and waits for the answer.
    answered: usize,
}

/// The console host has to stand beside the program, which here is this test. `just conpty` puts
/// it into `target/debug`, some folders above.
fn prepare() {
    let test = std::env::current_exe().expect("a path");
    for name in ["conpty.dll", "OpenConsole.exe"] {
        let beside = test.with_file_name(name);
        let above = test.ancestors().skip(2).map(|folder| folder.join(name));
        let source = above
            .into_iter()
            .find(|file| file.is_file())
            .expect("just conpty");
        // Other tests do the same at this moment.
        if let Err(error) = std::fs::hard_link(source, &beside) {
            assert!(beside.is_file(), "{error}");
        }
    }
}

impl Terminal {
    fn start(program: &Program) -> Self {
        prepare();
        let (sender, events) = channel();
        let local = Local::start(program, SIZE, move |event| {
            let _ = sender.send(match event {
                Event::Output(bytes) => Ok(bytes.to_vec()),
                Event::Ended(code) => Err(code),
            });
            Vec::new()
        });
        let local = Some(local.expect("the program starts"));
        Self {
            local,
            events,
            seen: String::new(),
            ended: None,
            answered: 0,
        }
    }

    fn cmd(arguments: &[&str]) -> Self {
        Self::start(&program("cmd.exe", &[&["/d"], arguments].concat()))
    }

    fn powershell(script: &str) -> Self {
        let mut arguments = vec!["-NoLogo", "-NoProfile"];
        if !script.is_empty() {
            arguments.extend(["-Command", script]);
        }
        Self::start(&program("powershell.exe", &arguments))
    }

    fn send(&self, text: &str) {
        self.local.as_ref().expect("it runs").input(text.into());
    }

    fn read_until(&mut self, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !done(self) {
            let left = end.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(Ok(bytes)) => self.seen += &String::from_utf8_lossy(&bytes),
                Ok(Err(code)) => self.ended = Some(code),
                Err(error) => panic!("{error}: {:?}", self.seen),
            }
            for (question, answer) in [("\x1b[c", "\x1b[?62;22c"), ("\x1b[6n", "\x1b[1;1R")] {
                if let Some(at) = self.seen[self.answered..].find(question) {
                    self.answered += at + question.len();
                    self.send(answer);
                }
            }
            // A question can still be cut at the end. All before it is not searched again.
            let cut = self.seen.rfind('\x1b').unwrap_or(self.seen.len());
            self.answered = self.answered.max(cut);
        }
    }

    fn wait_for(&mut self, text: &str) {
        self.read_until(|this| this.seen.contains(text));
    }

    fn wait_for_end(&mut self) -> Option<i32> {
        self.read_until(|this| this.ended.is_some());
        self.ended.expect("it ended")
    }
}

fn program(name: &str, arguments: &[&str]) -> Program {
    Program {
        program: name.into(),
        arguments: arguments.iter().map(|text| text.to_string()).collect(),
        ..Program::default()
    }
}

fn is_running(image: &str) -> bool {
    let filter = format!("IMAGENAME eq {image}");
    let output = Command::new("tasklist")
        .args(["/nh", "/fi", &filter])
        .output();
    String::from_utf8_lossy(&output.expect("tasklist runs").stdout).contains(image)
}

#[test]
fn programs_run_in_the_newer_console_host() {
    let mut terminal = Terminal::cmd(&[]);
    terminal.wait_for(">");
    assert!(is_running("OpenConsole.exe"), "not the one of Windows");
}

#[test]
fn output_and_exit_codes_come_back() {
    let mut terminal = Terminal::cmd(&["/c", "echo first& exit 3"]);
    assert_eq!(terminal.wait_for_end(), Some(3));
    assert!(terminal.seen.contains("first"), "{:?}", terminal.seen);
    let mut terminal = Terminal::powershell("'é漢👍'; exit 4");
    assert_eq!(terminal.wait_for_end(), Some(4));
}

#[test]
fn typed_text_arrives() {
    for mut terminal in [
        Terminal::cmd(&["/k", "chcp 65001"]),
        Terminal::powershell(""),
    ] {
        terminal.wait_for(">");
        terminal.send("echo \"[$(1+1)é漢ع]\"\r");
        terminal.read_until(|this| {
            this.seen.contains("[2é漢ع]") || this.seen.matches("[$(1+1)é漢ع]").count() > 1
        });
        terminal.send("exit\r");
        assert_eq!(terminal.wait_for_end(), Some(0));
    }
}

#[test]
fn ctrl_c_stops_a_program() {
    let mut terminal = Terminal::cmd(&[]);
    terminal.wait_for(">");
    terminal.send("ping -n 60 127.0.0.1\r");
    terminal.wait_for("TTL=");
    terminal.send("\x03");
    terminal.read_until(|this| {
        this.seen
            .rsplit("TTL=")
            .next()
            .is_some_and(|rest| rest.contains('>'))
    });
    terminal.send("exit 5\r");
    assert_eq!(terminal.wait_for_end(), Some(5));
}

#[test]
fn the_size_is_told() {
    let mut terminal = Terminal::powershell("");
    terminal.wait_for(">");
    let question = "\"size $([Console]::WindowWidth)x$([Console]::WindowHeight)\"\r";
    terminal.send(question);
    terminal.wait_for("size 100x30");
    let local = terminal.local.as_ref().expect("it runs");
    for size in [
        Size { cols: 0, rows: 0 },
        Size {
            cols: u16::MAX,
            rows: u16::MAX,
        },
        Size { cols: 71, rows: 20 },
    ] {
        local.resize(size);
    }
    terminal.send(question);
    terminal.wait_for("size 71x20");
}

#[test]
fn folder_arguments_and_environment_are_used() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().join("two words é");
    std::fs::create_dir(&folder).unwrap();
    // A copy of a program, in a folder with a space.
    let windows = std::env::var("SystemRoot").unwrap();
    let copy = folder.join("my cmd.exe");
    std::fs::copy(format!(r"{windows}\System32\cmd.exe"), &copy).unwrap();
    let mut program = program(copy.to_str().unwrap(), &["/d", "/c", "cd & set WARSHA"]);
    program.folder = Some(folder);
    program
        .environment
        .insert("WARSHA_TEST".into(), "a b;c".into());
    let mut terminal = Terminal::start(&program);
    terminal.wait_for_end();
    assert!(
        terminal.seen.contains("WARSHA_TEST=a b;c"),
        "{:?}",
        terminal.seen
    );
    assert!(terminal.seen.contains("two words"), "{:?}", terminal.seen);
}

/// The status reader needs these. The older console of Windows drops what it does not know.
#[test]
fn status_codes_pass_through_in_both_directions() {
    let codes = [
        "]7501;s=working\u{7}",
        "]9;4;1;50\u{7}",
        "]133;A\u{7}",
        "]777;notify;a;b\u{7}",
        "]9;hello\u{7}",
    ];
    let script: String = codes
        .iter()
        .map(|code| format!("[Console]::Write([char]27+'{code}');"))
        .collect();
    let mut terminal = Terminal::powershell(&script);
    terminal.wait_for_end();
    for code in codes {
        assert!(
            terminal.seen.contains(&format!("\x1b{code}")),
            "{code:?} in {:?}",
            terminal.seen
        );
    }
}

#[test]
fn a_flood_arrives_completely() {
    let mut terminal = Terminal::powershell(
        "$x='x'*90; for ($i=0; $i -lt 20000; $i++) { [Console]::WriteLine($x) }; 'the end'",
    );
    assert_eq!(terminal.wait_for_end(), Some(0));
    assert!(terminal.seen.contains("the end"));
    assert!(
        terminal.seen.matches('x').count() >= 90 * 20000,
        "{}",
        terminal.seen.len()
    );
}

#[test]
fn dropping_it_ends_the_program() {
    let folder = tempfile::tempdir().unwrap();
    let copy = folder.path().join("warsha-drop-test.exe");
    let windows = std::env::var("SystemRoot").unwrap();
    std::fs::copy(format!(r"{windows}\System32\cmd.exe"), &copy).unwrap();
    let mut terminal = Terminal::start(&program(copy.to_str().unwrap(), &["/d"]));
    terminal.wait_for(">");
    assert!(is_running("warsha-drop-test.exe"));
    let start = Instant::now();
    terminal.local = None;
    assert!(
        start.elapsed() < Duration::from_millis(100),
        "it does not wait"
    );
    while is_running("warsha-drop-test.exe") {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(200));
    }
    // The thread is gone too, without telling an end that nobody asked for.
    loop {
        match terminal.events.recv_timeout(Duration::from_secs(20)) {
            Ok(event) => assert!(event.is_ok(), "{event:?}"),
            Err(error) => break assert_eq!(error, RecvTimeoutError::Disconnected),
        }
    }
}

#[test]
fn what_cannot_start_is_an_error() {
    prepare();
    let start = |program: &Program| {
        Local::start(program, SIZE, |_| Vec::new())
            .err()
            .map(|error| error.kind())
    };
    use std::io::ErrorKind::{InvalidInput, NotFound};
    assert_eq!(
        start(&program("warsha-no-such-program", &[])),
        Some(NotFound)
    );
    assert_eq!(start(&program("", &[])), Some(InvalidInput));
    assert_eq!(start(&program("cmd", &["a\0b"])), Some(InvalidInput));
    let mut elsewhere = program("cmd", &[]);
    elsewhere.folder = Some(r"C:\no such folder".into());
    assert_eq!(start(&elsewhere), Some(NotFound));
    let mut odd = program("cmd", &[]);
    odd.environment.insert("A=B".into(), "c".into());
    assert_eq!(start(&odd), Some(InvalidInput));
}

#[test]
fn arguments_of_a_batch_file_cannot_become_commands() {
    let folder = tempfile::tempdir().expect("a folder");
    let batch = folder.path().join("my agent.CMD");
    std::fs::write(&batch, "@echo got %1 %2\r\n").expect("a file");
    // Also without its extension, and with the dots that Windows ignores.
    for name in ["my agent.CMD", "my agent", "my agent.CMD. ."] {
        let name = folder.path().join(name);
        let name = name.to_str().expect("a name");
        for evil in ["A&calc", "%PATH%", "a\"b", "a\nb", "a|b", "!a!"] {
            let error = Local::start(&program(name, &[evil]), SIZE, |_| Vec::new()).err();
            let kind = error.map(|error| error.kind());
            assert_eq!(
                kind,
                Some(std::io::ErrorKind::InvalidInput),
                "{name} {evil}"
            );
        }
        let mut terminal = Terminal::start(&program(name, &["one", "two words"]));
        assert_eq!(terminal.wait_for_end(), Some(0));
        assert!(
            terminal.seen.contains("got one \"two words\""),
            "{:?}",
            terminal.seen
        );
    }
}

#[test]
fn sizes_after_the_end_do_no_harm() {
    let mut terminal = Terminal::cmd(&["/c", "exit 3"]);
    let local = terminal.local.as_ref().expect("it runs");
    for cols in 20..200 {
        local.resize(Size { cols, rows: 9 });
    }
    assert_eq!(terminal.wait_for_end(), Some(3));
    terminal.local.as_ref().expect("still there").resize(SIZE);
}

fn prompt_after(terminal: &mut Terminal, text: &str) {
    terminal.read_until(|terminal| {
        let parts = terminal.seen.rsplit_once(text);
        parts.is_some_and(|(_, after)| after.contains("mine True> "))
    });
}

#[test]
fn powershell_reports_its_folder_and_keeps_the_prompt() {
    let mut arguments = shells::powershell();
    arguments.insert(0, "-NoProfile".into());
    // Stands for a profile: it runs before what we add.
    let script = arguments.last_mut().expect("a script");
    *script = format!(
        "Set-StrictMode -Version Latest; function prompt {{ 'mine ' + $? + '> ' }}; {script}"
    );
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let mut terminal = Terminal::start(&program("powershell.exe", &arguments));
    terminal.read_until(|terminal| terminal.seen.contains("mine True> "));
    terminal.send("cd C:\\Windows\r");
    terminal.read_until(|terminal| terminal.seen.contains("]9;9;C:\\Windows\x1b\\"));
    terminal.send("Get-Item C:\\not-there\r");
    terminal.read_until(|terminal| terminal.seen.contains("mine False> "));
    terminal.send("'it was ' + $?\r");
    // The next prompt is there too, with its folder.
    prompt_after(&mut terminal, "it was False");
    // Not a folder, so nothing new is reported.
    let before = terminal.seen.matches("]9;9;").count();
    terminal.send("cd HKCU:\\; echo ('do' + 'ne')\r");
    prompt_after(&mut terminal, "done");
    assert_eq!(terminal.seen.matches("]9;9;").count(), before);
    terminal.send("exit 3\r");
    terminal.read_until(|terminal| terminal.ended.is_some());
    assert_eq!(terminal.ended, Some(Some(3)));
}

#[test]
fn powershell_starts_a_program_and_stays() {
    // Quotes, spaces and signs of PowerShell in the path are only a path.
    let folder = std::env::temp_dir().join(format!("it's $a \u{2019} `b; {}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = folder.join("agent.cmd");
    std::fs::write(&file, "@echo agent %cd%\r\n").expect("a file");
    let mut arguments = shells::powershell_with(file.to_str().expect("a path"));
    arguments.insert(0, "-NoProfile".into());
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let mut start = program("powershell.exe", &arguments);
    start.folder = Some("C:\\Windows".into());
    let mut terminal = Terminal::start(&start);
    terminal.read_until(|terminal| terminal.seen.contains("agent C:\\Windows"));
    terminal.read_until(|terminal| terminal.seen.contains("PS C:\\Windows>"));
    terminal.send("exit 4\r");
    terminal.read_until(|terminal| terminal.ended.is_some());
    assert_eq!(terminal.ended, Some(Some(4)));
    std::fs::remove_dir_all(&folder).expect("removed");
}

/// Starts a shell of this PC in `C:\Windows`, as the app does.
fn open_shell(name: &str) -> Option<Terminal> {
    let shells = shells::find(&Places::of_this_pc(), Path::is_file);
    let shell = shells.into_iter().find(|shell| shell.name == name)?;
    Some(Terminal::start(&Program {
        program: shell.file.to_str().expect("a path").into(),
        arguments: shell.arguments,
        folder: Some("C:\\Windows".into()),
        environment: shell.environment.into_iter().collect(),
    }))
}

#[test]
fn cmd_reports_its_folder() {
    let mut terminal = open_shell("Command Prompt").expect("each Windows has it");
    terminal.read_until(|terminal| terminal.seen.contains("]9;9;C:\\Windows\x1b\\"));
    terminal.read_until(|terminal| terminal.seen.contains("C:\\Windows>"));
    terminal.send("cd System32\r");
    terminal.read_until(|terminal| terminal.seen.contains("]9;9;C:\\Windows\\System32\x1b\\"));
    terminal.send("exit 5\r");
    terminal.read_until(|terminal| terminal.ended.is_some());
    assert_eq!(terminal.ended, Some(Some(5)));
}

#[test]
fn git_bash_reports_its_folder() {
    let Some(mut terminal) = open_shell("Git Bash") else {
        // GitHub's machines have it.
        assert!(std::env::var_os("CI").is_none(), "no Git Bash");
        return;
    };
    let is_in = |terminal: &Terminal, folder: &str| {
        let seen = terminal.seen.to_lowercase();
        seen.contains(&format!("]9;9;{folder}\x1b\\"))
    };
    terminal.read_until(|terminal| is_in(terminal, "c:/windows"));
    terminal.send("cd System32\r");
    terminal.read_until(|terminal| is_in(terminal, "c:/windows/system32"));
    terminal.send("exit 6\r");
    terminal.read_until(|terminal| terminal.ended.is_some());
    assert_eq!(terminal.ended, Some(Some(6)));
}
