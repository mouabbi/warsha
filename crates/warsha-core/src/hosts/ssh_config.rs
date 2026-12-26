//! The hosts of `~/.ssh/config`, to choose from. `ssh.exe` reads the file itself when it
//! connects, so what is shown here is only a help.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use glob::{MatchOptions, Pattern, glob_with};

/// The same depth as OpenSSH.
const DEEPEST_INCLUDE: usize = 16;
/// For the file and all that it includes, so that files that include each other come to an end.
const LARGEST: u64 = 1024 * 1024;
/// What a file counts at least.
const FILE_COST: u64 = 4096;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

/// Reads `.ssh/config` in the home folder, with the files that it includes. No file is no error.
pub fn load(home: &Path) -> io::Result<Vec<Entry>> {
    let folder = home.join(".ssh");
    let mut left = LARGEST;
    let text = match read(&folder.join("config"), &mut left) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        text => text?,
    };
    // As in a POSIX shell, `*` does not find hidden files.
    let options = MatchOptions {
        case_sensitive: !cfg!(windows),
        require_literal_separator: true,
        require_literal_leading_dot: true,
    };
    Ok(parse(&text, &mut |pattern| {
        let (base, rest) = match pattern.strip_prefix("~/").or(pattern.strip_prefix("~\\")) {
            Some(rest) => (Some(home), rest),
            None if Path::new(pattern).has_root() => (None, pattern),
            None => (Some(folder.as_path()), pattern),
        };
        // `**` would search all folders below. For OpenSSH it is the same as `*`.
        let mut full = rest.to_owned();
        while full.contains("**") {
            full = full.replace("**", "*");
        }
        if let Some(base) = base {
            full = format!("{}/{full}", Pattern::escape(&base.to_string_lossy()));
        }
        let files = glob_with(&full, options).into_iter().flatten().flatten();
        // A file that cannot be read does not hide the others.
        files
            .map_while(|path| (left > 0).then(|| read(&path, &mut left).unwrap_or_default()))
            .collect()
    }))
}

fn read(path: &Path, left: &mut u64) -> io::Result<String> {
    // Opening something else than a file, such as a pipe, could wait forever.
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("this is not a file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(*left + 1).read_to_end(&mut bytes)?;
    let size = bytes.len() as u64;
    if size > *left {
        *left = 0;
        return Err(io::Error::new(
            io::ErrorKind::FileTooLarge,
            "the SSH configuration is too large",
        ));
    }
    *left = left.saturating_sub(size.max(FILE_COST));
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Finds the hosts in a configuration. Patterns such as `*` are no hosts, and names that
/// [`Host::checked`](super::Host::checked) refuses are left out. `include` gives the text of each
/// file that an `Include` pattern means.
pub fn parse(text: &str, include: &mut dyn FnMut(&str) -> Vec<String>) -> Vec<Entry> {
    let mut entries = Vec::new();
    collect(text, 0, Vec::new(), &mut entries, include);
    entries
}

/// `current` are the entries that the options belong to.
fn collect(
    text: &str,
    depth: usize,
    mut current: Vec<usize>,
    entries: &mut Vec<Entry>,
    include: &mut dyn FnMut(&str) -> Vec<String>,
) {
    for line in text.trim_start_matches('\u{feff}').split(['\n', '\r']) {
        let Some((keyword, values)) = split(line) else {
            continue;
        };
        match keyword.as_str() {
            "host" => {
                current.clear();
                for alias in values.into_iter().filter(|alias| super::is_address(alias)) {
                    let known = entries.iter().position(|entry| entry.alias == alias);
                    current.push(known.unwrap_or(entries.len()));
                    if known.is_none() {
                        entries.push(Entry {
                            alias,
                            ..Entry::default()
                        });
                    }
                }
            }
            "match" => current.clear(),
            "include" if depth < DEEPEST_INCLUDE => {
                for text in values
                    .iter()
                    .flat_map(|pattern| include(pattern))
                    .collect::<Vec<_>>()
                {
                    collect(&text, depth + 1, current.clone(), entries, include);
                }
            }
            "hostname" | "user" | "port" => {
                let Some(value) = values.into_iter().next() else {
                    continue;
                };
                // OpenSSH uses the first value of each option.
                for index in &current {
                    let entry = &mut entries[*index];
                    match keyword.as_str() {
                        "hostname" => _ = entry.host_name.get_or_insert_with(|| value.clone()),
                        "user" => _ = entry.user.get_or_insert_with(|| value.clone()),
                        _ => {
                            entry.port = entry.port.or(value.parse().ok().filter(|port| *port != 0))
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Splits `Keyword values` and `Keyword = values` as OpenSSH does.
fn split(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find([' ', '\t', '=']).unwrap_or(line.len());
    let (keyword, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest);
    Some((keyword.to_ascii_lowercase(), words(rest)))
}

fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' if quote.is_none() => words.extend(word.take()),
            '#' if quote.is_none() && word.is_none() => break,
            '"' | '\'' if quote.is_none() => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            _ if quote == Some(c) => quote = None,
            _ => {
                // Other backslashes stay, as in `C:\Users`.
                let escaped = |next: &char| {
                    matches!(next, '"' | '\'' | '\\') || (*next == ' ' && quote.is_none())
                };
                let next = if c == '\\' {
                    chars.next_if(escaped)
                } else {
                    None
                };
                word.get_or_insert_default().push(next.unwrap_or(c));
            }
        }
    }
    words.extend(word);
    words
}
