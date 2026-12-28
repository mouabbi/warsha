//! How to start shells so that they tell the terminal where they are, without a change to the
//! files of the user (F02), and which shells a PC has.

use std::path::{Path, PathBuf};

use crate::program::Program;

/// Runs after the profile, whose prompt stays: this one calls it, and adds the folder as OSC 9;9
/// and the start of the prompt as OSC 133;A.
/// It needs no quotes and only what PowerShell also allows on locked PCs.
const PROMPT: &str = concat!(
    "$global:WarshaPrompt = $function:prompt; ",
    "function global:prompt { ",
    // First, so that it still sees in `$?` whether the last command worked.
    "$text = @(& $global:WarshaPrompt); ",
    // What PowerShell shows for a prompt that says nothing.
    "if ($text.Count -and $text[0]) { $text = $text[0] } else { $text = 'PS>' } ",
    "$place = $ExecutionContext.SessionState.Path.CurrentLocation; ",
    "if ($place.Provider.Name -eq 'FileSystem') { ",
    "$text = [string][char]27 + ']9;9;' + $place.ProviderPath + [char]27 + '\\' + $text } ",
    // The start of a prompt says that the program before it ended.
    "[string][char]27 + ']133;A' + [char]27 + '\\' + $text }",
);

/// Arguments for PowerShell 5 and 7.
pub fn powershell() -> Vec<String> {
    with_script(PROMPT.to_owned())
}

/// The same, and it runs this program first. When the program ends, the shell is still there.
pub fn powershell_with(program: &str) -> Vec<String> {
    with_script(format!("{PROMPT}; & {}", quote(program)))
}

fn with_script(script: String) -> Vec<String> {
    let mut arguments = ["-NoLogo", "-NoExit", "-Command"]
        .map(String::from)
        .to_vec();
    arguments.push(script);
    arguments
}

/// A text that PowerShell takes as it is. Curly quotes end a text there too.
fn quote(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted + "'"
}

/// A shell that this PC has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    pub name: String,
    pub file: PathBuf,
    pub arguments: Vec<String>,
    /// More arguments when it does not start in a certain folder.
    pub at_home: Vec<String>,
    pub environment: Vec<(String, String)>,
}

impl Shell {
    fn new(name: &str, file: PathBuf, arguments: Vec<String>) -> Self {
        Self {
            name: name.into(),
            file,
            arguments,
            at_home: Vec::new(),
            environment: Vec::new(),
        }
    }

    /// This shell with the environment of the usual one. `None` for a path that is no Unicode.
    pub fn program(&self, usual: &Program, folder: Option<PathBuf>) -> Option<Program> {
        let mut program = Program {
            program: self.file.to_str()?.into(),
            arguments: self.arguments.clone(),
            ..usual.clone()
        };
        program.environment.extend(self.environment.iter().cloned());
        if folder.is_some() {
            program.folder = folder;
        } else {
            program.arguments.extend(self.at_home.iter().cloned());
        }
        Some(program)
    }
}

/// Where shells can be, and what else is known about this PC.
#[derive(Debug, Default)]
pub struct Places {
    /// The absolute folders of `PATH`.
    pub path: Vec<PathBuf>,
    /// `C:\Windows`.
    pub windows: Option<PathBuf>,
    /// `C:\Program Files`.
    pub programs: Option<PathBuf>,
    /// `AppData\Local` of the user.
    pub local: Option<PathBuf>,
    /// What `PROMPT` says for cmd.
    pub prompt: Option<String>,
    /// What `PROMPT_COMMAND` says for bash.
    pub prompt_command: Option<String>,
    /// The names of the WSL distributions.
    pub linux: Vec<String>,
}

impl Places {
    #[cfg(windows)]
    pub fn of_this_pc() -> Self {
        let folder = |name| {
            let folder = std::env::var_os(name).map(PathBuf::from);
            folder.filter(|folder| folder.is_absolute())
        };
        let path = std::env::var_os("PATH").unwrap_or_default();
        Self {
            path: std::env::split_paths(&path)
                .filter(|folder| folder.is_absolute())
                .collect(),
            windows: folder("SystemRoot"),
            programs: folder("ProgramFiles"),
            local: folder("LOCALAPPDATA"),
            prompt: std::env::var("PROMPT").ok(),
            prompt_command: std::env::var("PROMPT_COMMAND").ok(),
            linux: distributions().unwrap_or_default(),
        }
    }
}

/// Asking `wsl.exe` would start WSL, or offer to install it.
#[cfg(windows)]
fn distributions() -> windows_registry::Result<Vec<String>> {
    let all = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let all = windows_registry::CURRENT_USER.open(all)?;
    let names = all.keys()?.filter_map(|key| {
        let key = all.open(key).ok()?;
        key.get_string("DistributionName").ok()
    });
    Ok(names.collect())
}

/// The shells in these places, the usual ones first.
pub fn find(places: &Places, is_file: impl Fn(&Path) -> bool) -> Vec<Shell> {
    let below = |folder: &Option<PathBuf>, parts: &[&str]| {
        let folder = folder.as_ref()?;
        Some(
            parts
                .iter()
                .fold(folder.clone(), |path, part| path.join(part)),
        )
    };
    let first =
        |files: Vec<Option<PathBuf>>| files.into_iter().flatten().find(|file| is_file(file));
    let system = |parts: &[&str]| first(vec![below(&places.windows, parts)]);

    let mut shells = Vec::new();
    let mut newer = vec![below(&places.programs, &["PowerShell", "7", "pwsh.exe"])];
    newer.extend(
        places
            .path
            .iter()
            .map(|folder| Some(folder.join("pwsh.exe"))),
    );
    if let Some(file) = first(newer) {
        shells.push(Shell::new("PowerShell 7", file, powershell()));
    }
    let older = ["System32", "WindowsPowerShell", "v1.0", "powershell.exe"];
    if let Some(file) = system(&older) {
        shells.push(Shell::new("Windows PowerShell", file, powershell()));
    }
    if let Some(file) = system(&["System32", "cmd.exe"]) {
        let mut cmd = Shell::new("Command Prompt", file, Vec::new());
        let prompt = places.prompt.as_deref().filter(|prompt| !prompt.is_empty());
        let prompt = prompt.unwrap_or("$P$G");
        let prompt = if prompt.contains("]9;9;") {
            prompt.to_owned()
        } else {
            format!(r"$E]9;9;$P$E\$E]133;A$E\{prompt}")
        };
        cmd.environment.push(("PROMPT".into(), prompt));
        shells.push(cmd);
    }
    let mut bash = vec![
        below(&places.programs, &["Git", "bin", "bash.exe"]),
        below(&places.local, &["Programs", "Git", "bin", "bash.exe"]),
    ];
    // Git can be anywhere, and its installer puts `Git\cmd` into `PATH`. Beside another folder can
    // be the bash of Cygwin or a program of a stranger, and a `bash.exe` in `PATH` can be of WSL.
    let git = places.path.iter().filter(|folder| {
        let name = folder.file_name();
        name.is_some_and(|name| name.eq_ignore_ascii_case("cmd"))
            && is_file(&folder.join("git.exe"))
    });
    bash.extend(git.map(|folder| Some(folder.parent()?.join("bin").join("bash.exe"))));
    if let Some(file) = first(bash) {
        let arguments = ["--login", "-i"].map(String::from).to_vec();
        let mut bash = Shell::new("Git Bash", file, arguments);
        // `pwd -W` gives the folder as Windows knows it.
        let report = r#"printf '\e]9;9;%s\e\\\e]133;A\e\\' "$(pwd -W)""#;
        let own = places.prompt_command.as_deref();
        let report = match own.filter(|own| !own.trim().is_empty()) {
            Some(own) if own.contains("]9;9;") => own.to_owned(),
            // First, so that it still sees in `$?` whether the last command worked.
            Some(own) => format!("{own}\n{report}"),
            None => report.to_owned(),
        };
        bash.environment.push(("PROMPT_COMMAND".into(), report));
        shells.push(bash);
    }
    if let Some(file) = system(&["System32", "wsl.exe"]) {
        // Docker keeps its own things in some.
        let linux = places
            .linux
            .iter()
            .filter(|name| !name.starts_with("docker-desktop"));
        shells.extend(linux.map(|name| {
            let arguments = vec!["--distribution".into(), name.clone()];
            let mut linux = Shell::new(name, file.clone(), arguments);
            linux.at_home = ["--cd", "~"].map(String::from).to_vec();
            linux
        }));
    }
    shells
}
