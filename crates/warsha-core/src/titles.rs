//! The name of a terminal in its header and in the sidebar.

/// Longer names say nothing more in a header.
const LONGEST: usize = 120;

/// `reported` is the title that the program gave, and `program` what was started. Windows gives
/// the path of the program as its first title, which becomes a name here.
pub fn title(reported: Option<&str>, program: &str) -> String {
    let reported = clean(reported.unwrap_or_default());
    // Windows writes "Administrator: " in front for an elevated program. In French it is
    // "Administrateur : ".
    let shown = match reported.split_once(": ") {
        Some((who, path)) if who.starts_with("Admin") && is_program(path) => path,
        _ => reported
            .strip_prefix("Administrator: ")
            .unwrap_or(&reported),
    };
    if shown.is_empty() {
        name(&clean(program))
    } else if is_git_bash(shown) {
        "Git Bash".to_owned()
    } else if is_program(shown) {
        name(shown)
    } else {
        shown.to_owned()
    }
}

/// Without what could change the direction or the lines of the text around it.
fn clean(text: &str) -> String {
    let is_shown = |c: &char| {
        !c.is_control()
            && !matches!(c, '\u{61c}' | '\u{2028}' | '\u{2029}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let text: String = text.chars().filter(is_shown).take(LONGEST).collect();
    text.trim().to_owned()
}

/// Its usual title is the name of a part of it and the folder, which stands beside the title.
fn is_git_bash(title: &str) -> bool {
    const PARTS: [&str; 6] = [
        "MINGW64",
        "MINGW32",
        "UCRT64",
        "CLANG64",
        "CLANGARM64",
        "MSYS",
    ];
    title
        .split_once(':')
        .is_some_and(|(part, folder)| PARTS.contains(&part) && folder.starts_with(['/', '~']))
}

/// Whether this is only the path of a program, and no title that names one.
fn is_program(text: &str) -> bool {
    let bytes = text.as_bytes();
    let has_drive = bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\";
    has_drive && text.to_ascii_lowercase().ends_with(".exe")
}

fn name(program: &str) -> String {
    let file = program.rsplit(['\\', '/']).next().unwrap_or(program);
    let stem = match file.len().checked_sub(4) {
        Some(at) if file.is_char_boundary(at) && file[at..].eq_ignore_ascii_case(".exe") => {
            &file[..at]
        }
        _ => file,
    };
    let known = [
        ("powershell", "PowerShell"),
        ("pwsh", "PowerShell"),
        ("cmd", "Command Prompt"),
        ("bash", "Bash"),
        ("wsl", "WSL"),
        ("claude", "Claude Code"),
        ("codex", "Codex"),
    ];
    let found = known.iter().find(|(id, _)| stem.eq_ignore_ascii_case(id));
    match found {
        Some((_, name)) => (*name).to_owned(),
        None if stem.is_empty() => "Terminal".to_owned(),
        None => stem.to_owned(),
    }
}

/// A short name for the folder of a terminal, to tell several shells apart: the last part of its
/// path, `~` for the folder of the user, or the drive.
pub fn folder(path: &str, home: Option<&str>) -> String {
    let path = path.trim_end_matches('\\');
    let is_home =
        home.is_some_and(|home| home.trim_end_matches('\\').to_lowercase() == path.to_lowercase());
    if is_home {
        return "~".to_owned();
    }
    let last = path.rsplit('\\').next().unwrap_or(path);
    let is_drive = last.len() == path.len();
    clean(&if is_drive {
        format!("{last}\\")
    } else {
        last.to_owned()
    })
}
