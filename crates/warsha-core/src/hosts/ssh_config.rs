//! The hosts of `~/.ssh/config`, to choose from. `ssh.exe` reads the file itself when it
//! connects, so what is shown here is only a help.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use glob::{MatchOptions, Pattern, glob_with};

/// The same depth as OpenSSH.
const DEEPEST_INCLUDE: usize = 16;
/// For the file and all that it includes, so that files that include each other come to an end.
const LARGEST: u64 = 1024 * 1024;
/// What a file and a pattern count at least.
const FILE_COST: u64 = 2048;

/// More hosts are not listed.
const MOST_HOSTS: usize = 1000;
const LONGEST_VALUE: usize = 253;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

/// Reads `.ssh/config` in the home folder, with the files that it includes. No file is no error.
/// Not for the interface thread: a pattern can search many folders.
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
        let mut texts = Vec::new();
        left = left.saturating_sub(FILE_COST);
        for path in files {
            if left == 0 {
                break;
            }
            // A file that cannot be read does not hide the others.
            texts.extend(read(&path, &mut left));
        }
        texts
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

/// Finds the hosts in a configuration, with the values that `ssh.exe` would use. Patterns such as
/// `prod-*` are no hosts, and their options are not shown either. Names that
/// [`Host::checked`](super::Host::checked) refuses are left out. `include` gives the text of each
/// file that an `Include` pattern means.
pub fn parse(text: &str, include: &mut dyn FnMut(&str) -> Vec<String>) -> Vec<Entry> {
    let mut reader = Reader {
        entries: Vec::new(),
        places: HashMap::new(),
        all: Entry::default(),
        include,
    };
    reader.read(text, 0, Scope::All);
    reader.entries
}

/// The hosts that the options of a line are for.
#[derive(Clone)]
enum Scope {
    All,
    /// Places in `entries`. Also none, for patterns and conditions.
    Some(Vec<usize>),
}

struct Reader<'a> {
    entries: Vec<Entry>,
    places: HashMap<String, usize>,
    /// The options for all hosts so far.
    all: Entry,
    include: &'a mut dyn FnMut(&str) -> Vec<String>,
}

impl Reader<'_> {
    /// `outer` is where the file is included.
    fn read(&mut self, text: &str, depth: usize, outer: Scope) {
        let mut scope = outer.clone();
        for line in text.trim_start_matches('\u{feff}').split(['\n', '\r']) {
            let Some((keyword, values)) = split(line) else {
                continue;
            };
            match keyword.as_str() {
                "host" => scope = self.hosts(values, &outer),
                "match" => {
                    let is_all =
                        matches!(values.as_slice(), [all] if all.eq_ignore_ascii_case("all"));
                    scope = if is_all {
                        outer.clone()
                    } else {
                        Scope::Some(Vec::new())
                    };
                }
                "include" if depth < DEEPEST_INCLUDE => {
                    for pattern in values {
                        for text in (self.include)(&pattern) {
                            self.read(&text, depth + 1, scope.clone());
                        }
                    }
                }
                "hostname" | "user" | "port" => {
                    let value = values
                        .into_iter()
                        .next()
                        .filter(|value| value.len() <= LONGEST_VALUE);
                    let Some(value) = value else {
                        continue;
                    };
                    match &scope {
                        Scope::All => {
                            set(&mut self.all, &keyword, &value);
                            self.entries
                                .iter_mut()
                                .for_each(|entry| set(entry, &keyword, &value));
                        }
                        Scope::Some(places) => {
                            places
                                .iter()
                                .for_each(|at| set(&mut self.entries[*at], &keyword, &value));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The scope of a `Host` line. New hosts are added to the list.
    fn hosts(&mut self, names: Vec<String>, outer: &Scope) -> Scope {
        if names.iter().any(|name| name == "*") && !names.iter().any(|name| name.starts_with('!')) {
            return outer.clone();
        }
        let mut places = Vec::new();
        for alias in names.into_iter().filter(|alias| super::is_address(alias)) {
            let place = match (self.places.get(&alias), outer) {
                (Some(place), Scope::All) => *place,
                (Some(place), Scope::Some(outer)) if outer.contains(place) => *place,
                (None, Scope::All) if self.entries.len() < MOST_HOSTS => {
                    self.places.insert(alias.clone(), self.entries.len());
                    self.entries.push(Entry {
                        alias,
                        ..self.all.clone()
                    });
                    self.entries.len() - 1
                }
                // In a file that is included for one host, `ssh.exe` does not see other hosts.
                _ => continue,
            };
            if !places.contains(&place) {
                places.push(place);
            }
        }
        Scope::Some(places)
    }
}

/// OpenSSH uses the first value of each option.
fn set(entry: &mut Entry, keyword: &str, value: &str) {
    match keyword {
        "hostname" => _ = entry.host_name.get_or_insert_with(|| value.to_owned()),
        "user" => _ = entry.user.get_or_insert_with(|| value.to_owned()),
        _ => entry.port = entry.port.or(value.parse().ok().filter(|port| *port != 0)),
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
