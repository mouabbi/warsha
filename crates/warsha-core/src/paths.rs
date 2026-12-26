//! Paths of pasted and dropped files: as text for a shell, and as names for copies.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    PowerShell,
    Cmd,
    /// bash, zsh and others, on a host, in WSL and as Git Bash.
    Posix,
}

/// The paths as one text to paste. The shell reads each of them as one word and nothing in them
/// as a command. `Err` has the first path that this shell cannot take.
pub fn paste_text<'a>(paths: &[&'a str], shell: Shell) -> Result<String, &'a str> {
    let quoted: Result<Vec<_>, _> = paths
        .iter()
        .map(|path| quote(path, shell).ok_or(*path))
        .collect();
    Ok(quoted?.join(" "))
}

/// `None` if there is no safe way to write the path.
pub fn quote(path: &str, shell: Shell) -> Option<String> {
    // A line break would press Enter, and an escape character could end the paste.
    if path.is_empty() || path.contains(char::is_control) {
        return None;
    }
    let plain = |c: char| {
        c.is_ascii_alphanumeric() || "_-.:/".contains(c) || (c == '\\' && shell != Shell::Posix)
    };
    if path.chars().all(plain) {
        return Some(path.to_owned());
    }
    match shell {
        Shell::Posix => Some(format!("'{}'", path.replace('\'', r"'\''"))),
        Shell::PowerShell => {
            let mut text = String::from("'");
            for c in path.chars() {
                // PowerShell takes the curly ones for the straight one.
                if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
                    text.push(c);
                }
                text.push(c);
            }
            text.push('\'');
            Some(text)
        }
        // Between quotes, cmd still puts in the value of %NAME%, and typed text has no way to
        // stop that.
        Shell::Cmd if path.contains('"') || path.matches('%').count() > 1 => None,
        Shell::Cmd => Some(format!("\"{path}\"")),
    }
}

/// Where a WSL distribution finds a file of Windows. `None` if it cannot: a network folder, or
/// the files of another distribution.
pub fn wsl_path(path: &str, distribution: &str) -> Option<String> {
    let path = path.replace('/', "\\");
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
    if let Some((drive, rest)) = path.split_once(":\\") {
        let is_drive = drive.len() == 1 && drive.chars().all(|c| c.is_ascii_alphabetic());
        return is_drive.then(|| {
            format!(
                "/mnt/{}/{}",
                drive.to_ascii_lowercase(),
                rest.replace('\\', "/")
            )
        });
    }
    let network = path.strip_prefix(r"\\").or(path.strip_prefix(r"UNC\"))?;
    let (server, rest) = network.split_once('\\')?;
    let (name, rest) = rest.split_once('\\')?;
    let is_wsl = ["wsl.localhost", "wsl$"]
        .iter()
        .any(|wsl| server.eq_ignore_ascii_case(wsl));
    (is_wsl && name.eq_ignore_ascii_case(distribution))
        .then(|| format!("/{}", rest.replace('\\', "/")))
}

/// Linux allows 255 bytes, and Windows 255 characters. This leaves room for a number.
const LONGEST_NAME: usize = 200;
const LONGEST_EXTENSION: usize = 20;

/// A name for a copy of a file that works on Windows and on Linux. It keeps its extension.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !is_unwanted(*c)).collect();
    // Windows drops dots and spaces at the end.
    let kept = kept.trim_start().trim_end_matches([' ', '.']);
    let kept = without_reserved(kept);
    let (stem, extension) = match kept.rfind('.') {
        Some(dot) if kept.len() - dot <= LONGEST_EXTENSION => kept.split_at(dot),
        _ => (kept.as_str(), ""),
    };
    let stem = &stem[..stem.floor_char_boundary(LONGEST_NAME - extension.len())];
    let stem = if extension.is_empty() {
        stem.trim_end_matches([' ', '.'])
    } else {
        stem
    };
    match (stem, extension) {
        ("", "") => "file".to_owned(),
        _ => format!("{stem}{extension}"),
    }
}

fn is_unwanted(c: char) -> bool {
    // The last two ranges turn the direction of text, and can make `gnp.exe` look like `exe.png`.
    c.is_control()
        || "/\\<>:\"|?*".contains(c)
        || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// Windows opens a device for names such as `CON`, also with an extension.
fn without_reserved(name: &str) -> String {
    let end = name.find('.').unwrap_or(name.len());
    let (first, rest) = name.split_at(end);
    let first = first.trim_end().to_uppercase();
    let numbered = |device: &str| {
        let mut number = first.strip_prefix(device).unwrap_or_default().chars();
        let digit = number
            .next()
            .is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c));
        digit && number.next().is_none()
    };
    let device = matches!(
        first.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    );
    if device || numbered("COM") || numbered("LPT") {
        format!("file{rest}")
    } else {
        name.to_owned()
    }
}
