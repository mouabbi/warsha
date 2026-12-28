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
        // fish also reads a backslash between quotes, so it goes outside of them too.
        Shell::Posix => {
            let mut text = String::from("'");
            for c in path.chars() {
                match c {
                    '\'' => text.push_str(r"'\''"),
                    '\\' => text.push_str(r"'\\'"),
                    _ => text.push(c),
                }
            }
            text.push('\'');
            Some(text)
        }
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
        // Between quotes, cmd still puts in the value of %NAME%, and with a setting of !NAME!.
        // Typed text has no way to stop that.
        Shell::Cmd
            if path.contains('"') || ['%', '!'].iter().any(|c| path.matches(*c).count() > 1) =>
        {
            None
        }
        // Programs read \" as a quote that belongs to the text.
        Shell::Cmd if path.ends_with('\\') => Some(format!("\"{path}\\\"")),
        Shell::Cmd => Some(format!("\"{path}\"")),
    }
}

/// A folder that a program reported, if a terminal of this PC can start in it: only with a drive,
/// as asking for a folder in the network can take long and tells the other side who asks.
pub fn local_folder(reported: &str) -> Option<String> {
    // As in `file:///C:/Users`.
    let path = reported.strip_prefix('/').unwrap_or(reported);
    let mut start = path.chars();
    let has_drive = start.next().is_some_and(|c| c.is_ascii_alphabetic())
        && start.next() == Some(':')
        && start.next().is_some_and(|c| c == '\\' || c == '/');
    let is_clean = !path.contains(char::is_control);
    (has_drive && is_clean).then(|| path.replace('/', "\\"))
}

/// Where the file of a name in the output is, if it is on a drive of this PC. `folder` is the one
/// of the program. Nothing in the network is looked for, as with [`local_folder`].
pub fn written_file(name: &str, folder: Option<&str>) -> Option<String> {
    if let Some(path) = local_folder(name) {
        // More colons name a hidden part of a file.
        return (!path[2..].contains(':')).then_some(path);
    }
    let name = name.replace('/', "\\");
    if name.starts_with(r"\\") || name.contains(|c: char| c == ':' || c.is_control()) {
        return None;
    }
    let folder = local_folder(folder?)?;
    Some(if name.starts_with('\\') {
        format!("{}{name}", &folder[..2])
    } else {
        format!("{}\\{name}", folder.trim_end_matches('\\'))
    })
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
    let (name, rest) = rest.split_once('\\').unwrap_or((rest, ""));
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
    let mut kept: String = name.chars().filter(|c| !is_unwanted(*c)).collect();
    // Many spaces can push the real extension out of view.
    let mut last = None;
    kept.retain(|c| {
        let before = last.replace(c);
        !(c.is_whitespace() && before.is_some_and(char::is_whitespace))
    });
    // Windows drops dots and spaces at the end.
    let kept = without_reserved(kept.trim_start().trim_end_matches([' ', '.']));
    if kept.len() <= LONGEST_NAME {
        return if kept.is_empty() {
            "file".to_owned()
        } else {
            kept
        };
    }
    let extension = kept.rfind('.').map_or("", |dot| &kept[dot..]);
    if extension.len() <= LONGEST_EXTENSION {
        let end = kept.floor_char_boundary(LONGEST_NAME - extension.len());
        without_reserved(&format!("{}{extension}", kept[..end].trim_end()))
    } else {
        // Without its end, another part could become the extension.
        let end = kept.floor_char_boundary(LONGEST_NAME);
        without_reserved(kept[..end].replace('.', "_").trim_end())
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
