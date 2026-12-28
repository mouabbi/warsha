//! Web addresses and names of files in the output (F05).
//!
//! The output can come from anybody, so what is found here is only a proposal. The app shows it
//! before it opens, and never starts a file.

use std::ops::{Range, RangeInclusive};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::SelectionRange;

use crate::engine::Engine;
use crate::find::Letter;
use crate::guard::LONGEST_LINK;
use crate::select::Selected;
use crate::status::folder_url;

/// A line that takes many rows is read this far above and below.
const ROWS_BESIDE: i32 = 100;
/// Names in the internet are not longer.
const LONGEST_HOST: usize = 253;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Starts with `http://` or `https://`.
    Web(String),
    /// A file or folder as it is written, without the line. It may not exist.
    File(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: Target,
    /// Its cells in the picture.
    pub cells: Vec<Selected>,
}

impl Engine {
    /// What the text at a cell of the picture can mean, the best first.
    pub fn links_at(&self, col: u16, row: u16) -> Vec<Link> {
        let size = self.size();
        if col >= size.cols || row >= size.rows {
            return Vec::new();
        }
        let offset = self.term.grid().display_offset() as i32;
        let line = Line(i32::from(row) - offset);
        let point = Point::new(line, Column(col.into()));
        let top = (line - ROWS_BESIDE).max(self.term.topmost_line());
        let below = (line + ROWS_BESIDE).min(self.term.bottommost_line());
        let mut last = line;
        while last < below && self.goes_on(last) {
            last += 1;
        }
        let first = self.first_row(line, top);
        let letters = self.letters(first, last);
        // What goes on where nothing was read would come out cut.
        let begins_before = first > self.term.topmost_line() && self.goes_on(first - 1);
        let ends_after = self.goes_on(last);
        // Also when signs that can end a sentence were taken away there.
        let can_go_on =
            |letter: &Letter| letter.c.is_ascii_digit() || ".,;:!?'*_~)]".contains(letter.c);
        let is_whole = |range: &Range<usize>| {
            !(begins_before && range.start == 0
                || ends_after && letters[range.end..].iter().all(can_go_on))
        };
        let is_here = |letter: &Letter| (letter.start..=letter.end).contains(&point);
        let Some(at) = letters.iter().position(is_here) else {
            return Vec::new();
        };
        let link = |target, range: Range<usize>| {
            let places: RangeInclusive<Point> =
                letters[range.start].start..=letters[range.end - 1].end;
            let range = SelectionRange::new(*places.start(), *places.end(), false);
            Link {
                target,
                cells: self.cells(&range),
            }
        };
        // The program itself says that this text is a link, and where it leads.
        let own = |letter: &Letter| self.term.grid()[letter.start].hyperlink();
        if let Some(own_link) = own(&letters[at]) {
            let is_same = |letter: &Letter| own(letter).as_ref() == Some(&own_link);
            let range = around(&letters, at, is_same);
            return target(own_link.uri())
                .map(|target| link(target, range))
                .into_iter()
                .collect();
        }
        let text: Vec<char> = letters.iter().map(|letter| letter.c).collect();
        if let Some(range) = web(&text, at).filter(is_whole) {
            let address = text[range.clone()].iter().collect();
            return vec![link(Target::Web(address), range)];
        }
        files(&text, at)
            .into_iter()
            .filter(is_whole)
            .map(|range| {
                let name = text[range.clone()].iter().collect();
                link(Target::File(name), range)
            })
            .collect()
    }
}

/// The items beside `at` that are like this too.
fn around<T>(items: &[T], at: usize, is_like: impl Fn(&T) -> bool) -> Range<usize> {
    let before = items[..at].iter().rev().take_while(|item| is_like(item));
    let after = items[at..].iter().take_while(|item| is_like(item));
    at - before.count()..at + after.count()
}

/// Other kinds of addresses can start programs, so they are left out.
fn target(address: &str) -> Option<Target> {
    let letters: Vec<char> = address.chars().collect();
    if scheme(&letters).is_some_and(|len| letters.len() > len) {
        let is_right = letters.iter().all(is_part) && has_clear_host(&letters);
        return is_right.then(|| Target::Web(address.to_owned()));
    }
    let folder = folder_url(address.as_bytes())?;
    let is_here = folder
        .host
        .is_none_or(|host| host.eq_ignore_ascii_case("localhost"));
    // As in `/C:/Users`.
    let path = folder.path.strip_prefix('/')?;
    (is_here && path.chars().nth(1) == Some(':')).then(|| Target::File(path.to_owned()))
}

/// How long `http://` or `https://` is at the start of a text.
fn scheme(text: &[char]) -> Option<usize> {
    ["https://", "http://"]
        .into_iter()
        .find(|scheme| {
            let mut letters = text.iter();
            scheme
                .chars()
                .all(|c| letters.next().is_some_and(|l| l.eq_ignore_ascii_case(&c)))
        })
        .map(str::len)
}

/// What an address can have. No sign that turns the direction of the text is among them.
fn is_part(c: &char) -> bool {
    c.is_alphanumeric() || "-._~:/?#[]@!$&'()*+,;=%".contains(*c)
}

/// Whether everybody reads the host as browsers do. `https://bank.com@other.com` leads to
/// `other.com`, and so does `https:///bank.com@other.com`.
fn has_clear_host(address: &[char]) -> bool {
    let host = address.iter().skip(scheme(address).unwrap_or(0));
    let host: Vec<_> = host.take_while(|c| !"/?#".contains(**c)).collect();
    host.first()
        .is_some_and(|c| c.is_alphanumeric() || **c == '[')
        && host.len() <= LONGEST_HOST
        && !host.contains(&&'@')
}

/// The web address that has the letter `at`.
fn web(text: &[char], at: usize) -> Option<Range<usize>> {
    let mut start = 0;
    while start <= at {
        let Some(len) = scheme(&text[start..]) else {
            start += 1;
            continue;
        };
        let rest = &text[start + len..];
        let rest = &rest[..rest.iter().take_while(|c| is_part(c)).count()];
        let end = start + len + without_end(rest);
        if (start..end).contains(&at) {
            let is_short = text[start..end].iter().collect::<String>().len() <= LONGEST_LINK;
            let is_right = end > start + len && is_short && has_clear_host(&text[start..end]);
            return is_right.then_some(start..end);
        }
        start = end;
    }
    None
}

/// The length without what belongs to the sentence around it.
fn without_end(text: &[char]) -> usize {
    let count = |wanted: char| text.iter().filter(|c| **c == wanted).count();
    // Closing brackets that have no opening one.
    let mut round = count(')').saturating_sub(count('('));
    let mut square = count(']').saturating_sub(count('['));
    let is_beside = |c: &&char| {
        let open = match **c {
            ')' => &mut round,
            ']' => &mut square,
            c => return ".,;:!?'*_~".contains(c),
        };
        let is_open = *open > 0;
        *open = open.saturating_sub(1);
        is_open
    };
    text.len() - text.iter().rev().take_while(is_beside).count()
}

/// What can be the name of a file: the text in quotes, which can have spaces, and the word.
fn files(text: &[char], at: usize) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let quotes = |part: &[char]| part.iter().filter(|c| **c == '"').count();
    if text[at] != '"' && quotes(&text[..at]) % 2 == 1 && quotes(&text[at..]) > 0 {
        ranges.push(around(text, at, |c| *c != '"'));
    }
    let is_part =
        |c: &char| !c.is_whitespace() && !is_drawing(*c) && !"\"'`<>|*?()[]{},;=".contains(*c);
    if is_part(&text[at]) {
        ranges.push(around(text, at, is_part));
    }
    for range in &mut ranges {
        range.end = range.start + without_line(&text[range.clone()]);
    }
    ranges.retain(|range| range.contains(&at) && is_name(&text[range.clone()]));
    ranges.dedup();
    ranges
}

fn is_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{259f}').contains(&c)
}

/// The length without `:12`, `:12:5` and the end of a sentence.
fn without_line(name: &[char]) -> usize {
    let mut len = name.len();
    let trimmed = |len: usize| {
        let end = name[..len].iter().rev().take_while(|c| ".:".contains(**c));
        len - end.count()
    };
    len = trimmed(len);
    for _ in 0..2 {
        let digits = name[..len].iter().rev().take_while(|c| c.is_ascii_digit());
        let start = len - digits.count();
        if start < len && start > 1 && name[start - 1] == ':' {
            len = start - 1;
        }
    }
    trimmed(len)
}

/// Most words are no files. Looking for each of them on the disk would be a waste.
fn is_name(name: &[char]) -> bool {
    let has_scheme = name.windows(3).any(|part| part == [':', '/', '/']);
    let has_sign = !has_scheme && name.iter().any(|c| "/\\.".contains(*c));
    has_sign && name.iter().any(|c| c.is_alphabetic())
}
